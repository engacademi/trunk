//! The 3D converter: a program of its own that Trunk gets once for a computer, when a 3D model waits for it. Until then
//! the model is in the folder as its SolidCraft file, so nothing here ever stops other work.
use crate::{
    api,
    error::{Error, Kind, Result},
    project::Project,
    session::data_folder,
    task::{Stage, Task},
    transfer::{self, Trouble, Wanted},
    working_files::library,
    worktree::name_a_few,
};
use git2::Config;
use serde::Serialize;
use std::{
    env,
    fs::{self, File},
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, SystemTime},
};
use trunk_files::{Choices, Download};
use url::Url;

/// `never` in Git's configuration keeps the converter off this computer.
const SETTING: &str = "trunk.engine";
/// A download that did not finish is not started again by itself on the same day, and after a lost connection not within
/// the hour.
const DAY: Duration = Duration::from_secs(24 * 3600);
const HOUR: Duration = Duration::from_secs(3600);
/// A 3D design of no shape. It only serves to ask whether the converter is here.
const PROBE: &[u8] = br#"{"format":"engacademi.design/1","model":{"text":""}}"#;

/// 3D models that are SolidCraft files until their converter is on this computer.
#[derive(Clone, Debug, Serialize)]
pub struct Waiting {
    pub models: usize,
    /// The bytes to get, once for this computer. Zero when only the models have to be written again.
    pub size: u64,
}

/// What this computer has to get before it can convert 3D models, from the first of these places that has it.
fn missing() -> Vec<Download> {
    let choices = Choices::default();
    if !library().needs_engine("probe.eacad.json", PROBE, &choices) {
        return Vec::new();
    }
    let mut places = library().engine_downloads();
    let other = env::var("TRUNK_ENGINE_URL")
        .ok()
        .filter(|_| cfg!(feature = "development-api"));
    if let Some(urls) = other {
        let urls: Vec<&str> = urls.split_whitespace().collect();
        places.truncate(urls.len());
        for (place, url) in places.iter_mut().zip(urls) {
            place.url = url.to_owned();
        }
    }
    places
}

/// Where Trunk keeps what it can get again.
pub(crate) fn cache_folder() -> PathBuf {
    let home = || env::home_dir().unwrap_or_default();
    let base = if cfg!(windows) {
        return data_folder();
    } else if cfg!(target_os = "macos") {
        home().join("Library/Caches")
    } else {
        env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .unwrap_or_else(|| home().join(".cache"))
    };
    base.join("Eng Academi/Trunk")
}

/// Its time says when a download was last begun.
fn mark() -> PathBuf {
    cache_folder().join("3d-converter-tried")
}

/// `172 MB`
pub(crate) fn megabytes(size: u64) -> String {
    format!("{} MB", (size + 500_000) / 1_000_000)
}

impl Project {
    /// The 3D models here that wait for their converter. None as well when this computer does not want it.
    pub fn waiting_models(&self) -> Result<Option<Waiting>> {
        let models = self.waiting()?.len();
        if models == 0 || self.wants_no_engine()? {
            return Ok(None);
        }
        let size = missing().first().map_or(0, |download| download.size);
        Ok(Some(Waiting { models, size }))
    }

    fn wants_no_engine(&self) -> Result<bool> {
        let setting = self.repo.config()?.get_string(SETTING);
        Ok(setting.is_ok_and(|value| value.trim().eq_ignore_ascii_case("never")))
    }

    /// Get the 3D converter if it is not on this computer, and write the models that waited for it. Returns their files.
    pub fn fetch_engine(&self, task: &Task) -> Result<Vec<String>> {
        get(&missing(), task)?;
        let _lock = self.lock()?;
        self.write_waiting(task)
    }
}

fn get(places: &[Download], task: &Task) -> Result<()> {
    for (place, wanted) in places.iter().enumerate() {
        let archive = match fetch(wanted, task) {
            Ok(archive) => archive,
            // Not there, or not what it should be. The next place has it as well.
            Err(e) if e.kind() == Kind::Failed && place + 1 < places.len() => continue,
            Err(e) => return Err(e),
        };
        library()
            .install_engine(&mut File::open(&archive)?)
            .map_err(|problem| Error::from(problem.message))?;
        fs::remove_file(archive)?;
        fs::remove_file(mark()).ok();
        break;
    }
    Ok(())
}

fn fetch(wanted: &Download, task: &Task) -> Result<PathBuf> {
    let folder = cache_folder().join("incoming");
    fs::create_dir_all(&folder)?;
    File::create(mark())?;
    task.note(format!(
        "Getting the 3D converter, {}, once.",
        megabytes(wanted.size)
    ));
    let address = Url::parse(&wanted.url).map_err(|e| e.to_string())?;
    let received = AtomicU64::new(0);
    let progress = |bytes: u64| {
        let before = received.fetch_add(bytes, Ordering::Relaxed);
        task.step(Stage::Receiving, before + bytes, wanted.size);
    };
    let whole = Wanted {
        what: "The 3D converter",
        size: wanted.size,
        sha256: wanted.sha256,
        patience: Duration::ZERO,
    };
    let done = transfer::fetch(
        &folder,
        &whole,
        task,
        &|from| ask(&address, from, task),
        &progress,
    );
    let archive = done.map_err(|trouble| match trouble {
        Trouble::Other(e) => e,
        Trouble::LinkEnded | Trouble::Incomplete => {
            "The 3D converter could not be downloaded.".into()
        }
    });
    archive.inspect_err(|e| {
        if e.kind() == Kind::Offline {
            let soon = SystemTime::now() - DAY + HOUR;
            File::open(mark())
                .and_then(|file| file.set_modified(soon))
                .ok();
        }
    })
}

/// One request, followed to where the release really lies. Nothing of this account goes with it.
fn ask(
    from: &Url,
    first: u64,
    task: &Task,
) -> Result<Result<ureq::http::Response<ureq::Body>, Error>, Trouble> {
    let mut address = from.clone();
    for _ in 0..5 {
        if address.scheme() != "https" && !cfg!(feature = "development-api") {
            break;
        }
        let connection = task.connect(&address);
        let who = address.host_str().unwrap_or("The server").to_owned();
        let request = connection
            .get(address.as_str())
            .header("Range", format!("bytes={first}-"));
        let answer = match request.call() {
            Ok(answer) => answer,
            Err(e) => {
                task.check()?;
                return Ok(Err(api::unanswered(&who, e)?));
            }
        };
        if !answer.status().is_redirection() {
            return Ok(Ok(answer));
        }
        let next = answer.headers().get("location");
        let next = next.and_then(|link| address.join(link.to_str().ok()?).ok());
        let Some(next) = next else { break };
        address = next;
    }
    Err(Error::from("The 3D converter is not where it should be.").into())
}

/// After a command that may have brought 3D models: get their converter, unless that was tried just now. Whatever comes
/// of it, the command has done its work.
pub(crate) fn offer(project: &Project, task: &Task) {
    let Ok(Some(waiting)) = project.waiting_models() else {
        return;
    };
    let tried = mark().metadata().and_then(|meta| meta.modified()).ok();
    let since = tried.and_then(|time| time.elapsed().ok());
    if waiting.size > 0 && since.is_some_and(|since| since < DAY) {
        return;
    }
    if waiting.size > 0 {
        task.note("3D models are SolidCraft files (.sc) here until the 3D converter is on this computer. Ctrl+C goes on without it.");
    }
    match project.fetch_engine(task) {
        Ok(files) if files.is_empty() => {}
        Ok(files) => task.note(format!("Converted: {}.", name_a_few(&files))),
        Err(e) => task.note(format!(
            "{e} 3D models stay SolidCraft files for now. trunk formats engine gets the converter later."
        )),
    }
}

/// Say for all projects on this computer whether it gets the 3D converter.
pub(crate) fn set_wanted(wanted: bool) -> Result<()> {
    let file = Config::find_global()
        .unwrap_or_else(|_| env::home_dir().unwrap_or_default().join(".gitconfig"));
    let mut config = Config::open(&file)?;
    if wanted {
        config.remove(SETTING).ok(); // it may not have been there
    } else {
        config.set_str(SETTING, "never")?;
    }
    Ok(())
}
