//! Bringing packs from the project into this copy. Each is checked against its SHA-256 before anything reads it,
//! and libgit2 checks that no object it refers to is missing.
use crate::{
    api::{client_name, Api, Wait},
    error::{Error, Kind, Result},
    pack::hex,
    project::Project,
    task::{Stage, Task},
};
use base64::{engine::general_purpose::STANDARD, Engine};
use git2::{ErrorClass, Indexer};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, AtomicUsize, Ordering},
        Mutex,
    },
    time::Duration,
};
use trunk_large::times::timed;
use ureq::{http::Response, Body};

/// Connections for one clone. More do not help a home connection and are unkind to a shared one.
const AT_ONCE: usize = 4;
/// How long a download that does not move is tried again.
const PATIENCE: Duration = Duration::from_secs(120);

#[derive(Clone, Debug, Deserialize)]
pub(crate) struct Offer {
    pub seq: u64,
    pub size: u64,
    pub sha256: String,
    /// The pack itself, for small ones.
    #[serde(default)]
    pub data: Option<String>,
    /// An address on the storage service, or a path on this API that needs the session.
    #[serde(default)]
    pub url: Option<String>,
}

/// Why packs could not be used: a link that ended is fetched again, a gap in this copy is filled by starting over.
pub(crate) enum Trouble {
    LinkEnded,
    Incomplete,
    Other(Error),
}

impl<E: Into<Error>> From<E> for Trouble {
    fn from(error: E) -> Self {
        Self::Other(error.into())
    }
}

enum Source {
    Memory(Vec<u8>),
    File(PathBuf),
}

/// Download, check and store packs in order. Until the project's branches move, nobody can see their contents.
pub(crate) fn receive(project: &Project, api: &Api, offers: &[Offer]) -> Result<(), Trouble> {
    let folder = project.private("incoming");
    let sources = timed("receive packs", || download(&folder, api, offers))?;
    let total = offers.len() as u64;
    for (number, (offer, source)) in offers.iter().zip(sources).enumerate() {
        api.task.step(Stage::Checking, number as u64, total);
        timed("check and store packs", || {
            store(project, offer, &source, api.task)
        })?;
        if let Source::File(path) = source {
            fs::remove_file(path)?;
        }
    }
    if !offers.is_empty() {
        api.task.step(Stage::Checking, total, total);
    }
    fs::remove_dir(&folder).ok(); // only when nothing else is arriving
    Ok(())
}

fn download(folder: &PathBuf, api: &Api, offers: &[Offer]) -> Result<Vec<Source>, Trouble> {
    let total: u64 = offers.iter().map(|o| o.size).sum();
    let (received, next) = (AtomicU64::new(0), AtomicUsize::new(0));
    let found: Vec<Mutex<Option<Result<Source, Trouble>>>> =
        offers.iter().map(|_| Mutex::new(None)).collect();
    let failed = AtomicUsize::new(0);
    let far = offers.iter().filter(|o| o.data.is_none()).count();
    if far > 0 {
        fs::create_dir_all(folder)?;
    }
    let work = || loop {
        let number = next.fetch_add(1, Ordering::Relaxed);
        let Some(offer) = offers.get(number) else {
            return;
        };
        if failed.load(Ordering::Relaxed) > 0 {
            return;
        }
        let result = match &offer.data {
            Some(data) => inline(offer, data),
            None => {
                let progress = |bytes: u64| {
                    api.task.step(
                        Stage::Receiving,
                        received.fetch_add(bytes, Ordering::Relaxed) + bytes,
                        total,
                    )
                };
                file(folder, api, offer, &progress)
            }
        };
        if result.is_err() {
            failed.fetch_add(1, Ordering::Relaxed);
        }
        *found[number].lock().unwrap() = Some(result);
    };
    std::thread::scope(|scope| {
        for _ in 1..far.min(AT_ONCE) {
            scope.spawn(work);
        }
        work();
    });
    let mut sources = Vec::new();
    let mut trouble = None;
    for slot in found {
        match slot.into_inner().unwrap() {
            Some(Ok(source)) => sources.push(source),
            Some(Err(e)) => trouble = trouble.or(Some(e)),
            None => {}
        }
    }
    trouble.map_or(Ok(sources), Err)
}

fn damaged() -> Error {
    "A part of this project arrived damaged. Try again. If it happens again, tell Eng Academi."
        .into()
}

fn inline(offer: &Offer, data: &str) -> Result<Source, Trouble> {
    let bytes = STANDARD.decode(data).map_err(|_| damaged())?;
    if hex(&Sha256::digest(&bytes)) != offer.sha256 {
        return Err(damaged().into());
    }
    Ok(Source::Memory(bytes))
}

fn file(
    folder: &Path,
    api: &Api,
    offer: &Offer,
    progress: &dyn Fn(u64),
) -> Result<Source, Trouble> {
    let url = offer.url.as_deref().ok_or_else(damaged)?;
    let (address, ours) = api.address(url)?;
    let ask = |from: u64| {
        let mut request = api
            .session
            .connection()
            .get(address.as_str())
            .header("Range", format!("bytes={from}-"));
        if ours {
            let token = api.session.token(api.task, PATIENCE)?;
            request = request
                .header("Authorization", format!("Bearer {}", token.as_str()))
                .header("X-Trunk-Client", client_name());
        }
        match request.call() {
            Ok(answer) if !ours && matches!(answer.status().as_u16(), 403 | 404 | 410) => {
                Err(Trouble::LinkEnded)
            }
            Ok(answer) => Ok(Ok(answer)),
            Err(e) => Ok(Err(api.unreachable(e)?)),
        }
    };
    let wanted = Wanted {
        what: "A part of this project",
        size: offer.size,
        sha256: &offer.sha256,
        patience: PATIENCE,
    };
    fetch(folder, &wanted, api.task, &ask, progress).map(Source::File)
}

/// One download, and how long to wait for its first byte when there is no connection.
pub(crate) struct Wanted<'a> {
    pub what: &'a str,
    pub size: u64,
    pub sha256: &'a str,
    pub patience: Duration,
}

/// Asks for everything from one byte on. The inner error is a reason to try again.
type Ask<'a> = dyn Fn(u64) -> Result<Result<Response<Body>, Error>, Trouble> + 'a;

/// A file named by its checksum, so a download that was cut off continues where it stopped, even after a restart.
pub(crate) fn fetch(
    folder: &Path,
    wanted: &Wanted,
    task: &Task,
    ask: &Ask,
    progress: &dyn Fn(u64),
) -> Result<PathBuf, Trouble> {
    if wanted.sha256.len() != 64 || !wanted.sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(damaged().into());
    }
    let path = folder.join(wanted.sha256);
    let mut file = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)?;
    // The operating system lets go of the lock when a process ends, so an abandoned part can be taken over.
    file.try_lock().map_err(|_| {
        Error::new(
            Kind::Busy,
            format!(
                "{} is being downloaded by another Trunk command. Try again when it finishes.",
                wanted.what
            ),
        )
    })?;
    let mut sum = Sha256::new();
    let mut have = 0;
    let mut buffer = vec![0; 256 * 1024];
    if file.metadata()?.len() <= wanted.size {
        loop {
            let read = file.read(&mut buffer)?;
            if read == 0 {
                break;
            }
            sum.update(&buffer[..read]);
            have += read as u64;
        }
    }
    file.set_len(have)?;
    file.seek(SeekFrom::Start(have))?;
    progress(have);
    let mut wait = Wait::new(wanted.patience);
    while have < wanted.size {
        task.check()?;
        let before = have;
        let reason = match ask(have)? {
            Ok(mut response) => match response.status().as_u16() {
                status @ (200 | 206) => {
                    if status == 200 && have > 0 {
                        // This server sends everything again.
                        (have, sum) = (0, Sha256::new());
                        file.set_len(0)?;
                        file.seek(SeekFrom::Start(0))?;
                    }
                    let mut body = response.body_mut().as_reader().take(wanted.size - have);
                    loop {
                        task.check()?;
                        match body.read(&mut buffer) {
                            Ok(0) => break,
                            Ok(read) => {
                                file.write_all(&buffer[..read])?;
                                sum.update(&buffer[..read]);
                                have += read as u64;
                                progress(read as u64);
                            }
                            Err(_) => break, // the connection was lost, so ask for the rest
                        }
                    }
                    Error::new(
                        Kind::Offline,
                        "The connection was lost during the download.",
                    )
                }
                429 | 502..=504 => Error::new(Kind::Busy, "The download is busy for a moment."),
                status => {
                    return Err(Error::from(format!(
                        "{} could not be downloaded (HTTP {status}).",
                        wanted.what
                    ))
                    .into())
                }
            },
            Err(reason) => reason,
        };
        if have > before {
            wait = Wait::new(PATIENCE); // it moves, so patience starts again
        }
        if have < wanted.size {
            wait.pause(task, reason, None)?;
        }
    }
    if hex(&sum.finalize()) != wanted.sha256 {
        drop(file);
        fs::remove_file(&path)?;
        return Err(Error::from(format!(
            "{} arrived damaged. Try again. If it happens again, tell Eng Academi.",
            wanted.what
        ))
        .into());
    }
    Ok(path)
}

fn store(project: &Project, offer: &Offer, source: &Source, task: &Task) -> Result<(), Trouble> {
    let objects = project.repo.commondir().join("objects");
    let folder = objects.join("pack");
    fs::create_dir_all(&folder)?;
    let odb = project.repo.odb()?;
    odb.refresh()?;
    // Made beside the others, under a name that Git clears away if nobody finishes it.
    let room = tempfile::Builder::new()
        .prefix("tmp_objdir-trunk-")
        .tempdir_in(&objects)?;
    let mut indexer = Indexer::new(Some(&odb), room.path(), 0, true)?;
    let incomplete = |e: git2::Error| {
        let words = e.message().to_owned();
        // Objects this copy should have are gone, for example after `git gc` removed a branch it had deleted.
        if e.class() == ErrorClass::Indexer
            && (words.contains("missing") || words.contains("delta bases"))
            || e.code() == git2::ErrorCode::NotFound
        {
            Trouble::Incomplete
        } else {
            Trouble::Other(e.into())
        }
    };
    match source {
        Source::Memory(bytes) => indexer.write_all(bytes)?,
        Source::File(path) => {
            let mut file = File::open(path)?;
            let mut buffer = vec![0; 1 << 20];
            loop {
                task.check()?;
                let read = file.read(&mut buffer)?;
                if read == 0 {
                    break;
                }
                indexer.write_all(&buffer[..read])?;
            }
        }
    }
    let name = indexer.commit().map_err(incomplete)?;
    let _ = offer.seq;
    // Branches will point into this pack, so it must survive a power cut before they do. Git finds it by its index.
    for kind in ["pack", "idx"] {
        let file = format!("pack-{name}.{kind}");
        let (made, kept) = (room.path().join(&file), folder.join(&file));
        flush(&made)?;
        let size = made.metadata()?.len();
        match fs::rename(&made, &kept) {
            // A command that was stopped left it here, and Windows replaces no file that somebody reads. The name of a
            // pack is the sum of its contents.
            Err(_) if kept.metadata().is_ok_and(|there| there.len() == size) => {}
            moved => moved?,
        }
    }
    discard(room.path()).ok();
    odb.refresh()?;
    Ok(())
}

/// Remove a folder with files of Git's in it. They are read-only, and where Windows cannot look past that, as on many
/// network drives, they have to become ordinary files first.
pub(crate) fn discard(folder: &Path) -> std::io::Result<()> {
    if cfg!(windows) {
        make_writable(folder)?;
    }
    fs::remove_dir_all(folder)
}

#[allow(clippy::permissions_set_readonly_false)] // only called where this is an attribute and not a mode
fn make_writable(folder: &Path) -> std::io::Result<()> {
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        if kind.is_dir() {
            make_writable(&entry.path())?;
        } else if kind.is_file() {
            let mut rights = entry.metadata()?.permissions();
            if rights.readonly() {
                rights.set_readonly(false);
                fs::set_permissions(entry.path(), rights)?;
            }
        }
    }
    Ok(())
}

#[cfg(not(windows))]
fn flush(path: &Path) -> std::io::Result<()> {
    File::open(path)?.sync_all()
}

/// Windows only flushes a file that is open for writing, and Git's packs are read-only.
#[cfg(windows)]
#[allow(clippy::permissions_set_readonly_false)] // this is about the attribute of Windows
fn flush(path: &Path) -> std::io::Result<()> {
    let before = path.metadata()?.permissions();
    let mut writable = before.clone();
    writable.set_readonly(false);
    fs::set_permissions(path, writable)?;
    let flushed = File::options().write(true).open(path)?.sync_all();
    fs::set_permissions(path, before)?;
    flushed
}
