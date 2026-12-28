//! Building the pack for a push: the objects the project lacks, each described as a change of its last version
//! where that is shorter, compressed on every core.
use crate::{
    delta,
    error::{Error, Kind, Result},
    large::{Card, IN_HISTORY, WHOLE},
    project::{Lock, Project},
    task::{Stage, Task},
};
use flate2::{write::ZlibEncoder, Compression};
use git2::{Commit, ObjectType, Oid, Repository, Sort, Tree};
use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};
use sha2::Sha256;
use std::{
    collections::{HashMap, HashSet},
    fs::{self, File},
    io::{BufWriter, Write},
    path::PathBuf,
    rc::Rc,
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc, Mutex,
    },
};
use trunk_large::times::timed;

/// Packs up to this size travel in one request.
pub(crate) const ONE_REQUEST: usize = 24 * 1024 * 1024;
/// Reading a chain of changes gets slower with its length.
const CHAIN: u8 = 30;
/// Larger files are sent whole. A comparison needs both versions in memory.
const COMPARABLE: usize = 256 * 1024 * 1024;

struct Item {
    id: Oid,
    base: Option<Oid>,
}

pub(crate) struct Pack {
    pub size: u64,
    pub sha256: String,
    pub data: Data,
}

pub(crate) enum Data {
    Memory(Vec<u8>),
    /// Kept inside `.git/trunk` so that an interrupted upload can go on after a restart. No other command may write a
    /// pack of its own meanwhile.
    File(PathBuf, #[allow(dead_code)] Lock),
}

/// What the kept file holds. Packing the same revisions again would take time and give other bytes.
#[derive(Serialize, Deserialize)]
struct Kept {
    tips: Vec<String>,
    thin: bool,
    size: u64,
    sha256: String,
}

const KEPT: &str = "outgoing.pack";
const NOTE: &str = "outgoing.json";

impl Project {
    /// Everything reachable from `tips` that a reader who has `known` lacks. A thin pack may describe a file as a
    /// change of a version that is only in `known`.
    pub(crate) fn pack(
        &self,
        tips: &[Oid],
        known: &[Oid],
        thin: bool,
        task: &Task,
    ) -> Result<Option<Pack>> {
        let tips_kept: Vec<String> = tips.iter().map(Oid::to_string).collect();
        let kept = fs::read(self.private(NOTE))
            .ok()
            .and_then(|note| serde_json::from_slice::<Kept>(&note).ok());
        if let Some(kept) = kept.filter(|kept| kept.tips == tips_kept && kept.thin == thin) {
            let lock = self.outgoing_lock()?;
            let path = self.private(KEPT);
            if path.metadata().is_ok_and(|meta| meta.len() == kept.size) {
                return Ok(Some(Pack {
                    size: kept.size,
                    sha256: kept.sha256,
                    data: Data::File(path, lock),
                }));
            }
        }
        let find = || Finder::new(&self.repo, thin).find(tips, known);
        let items = timed("find what is new", find)?;
        if items.is_empty() {
            return Ok(None);
        }
        let pack = timed("pack", || write(self, items, task))?;
        if let Data::File(..) = pack.data {
            let note = Kept {
                tips: tips_kept,
                thin,
                size: pack.size,
                sha256: pack.sha256.clone(),
            };
            fs::write(
                self.private(NOTE),
                serde_json::to_vec(&note).expect("plain data"),
            )?;
        }
        Ok(Some(pack))
    }

    /// The cards of large files that these revisions bring to a project that has `known`.
    pub(crate) fn new_cards(&self, tips: &[Oid], known: &[Oid]) -> Result<Vec<Card>> {
        if !self.store().is_used() {
            return Ok(Vec::new());
        }
        let items = Finder::new(&self.repo, true).find(tips, known)?;
        let mut seen = HashSet::new();
        let cards = items.iter().filter_map(|item| self.card(item.id));
        Ok(cards.filter(|card| seen.insert(card.id)).collect())
    }

    /// The kept pack has arrived, or is of no use any more.
    pub(crate) fn forget_pack(&self) -> Result<()> {
        for name in [NOTE, KEPT] {
            match fs::remove_file(self.private(name)) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
                _ => {}
            }
        }
        Ok(())
    }

    fn outgoing_lock(&self) -> Result<Lock> {
        fs::create_dir_all(self.private(""))?;
        let busy = |_| {
            Error::new(
                Kind::Busy,
                "Another Trunk command is sending this project. Try again when it finishes.",
            )
        };
        self.acquire(&self.private("outgoing.lock"), std::time::Duration::ZERO)
            .map_err(busy)
    }
}

struct Finder<'r> {
    repo: &'r Repository,
    thin: bool,
    items: Vec<Item>,
    seen: HashSet<Oid>,
    depth: HashMap<Oid, u8>,
    /// The first parent's tree and this revision's, and what is gone between them once somebody asked.
    step: Option<(Tree<'r>, Tree<'r>)>,
    gone: Option<Rc<Gone>>,
}

/// What the previous revision had and this one no longer has in the same place: the other half of a rename.
#[derive(Default)]
struct Gone {
    ids: HashSet<Oid>,
    files: Vec<(Vec<u8>, Oid)>,
}

impl Gone {
    /// The file a renamed and edited one most likely came from: the same name elsewhere, or the same type.
    fn like(&self, name: &[u8]) -> Option<Oid> {
        let kind = |name: &[u8]| {
            name.iter()
                .rposition(|&b| b == b'.')
                .map(|dot| name[dot..].to_vec())
        };
        let same_name = self.files.iter().find(|(old, _)| old == name);
        same_name
            .or_else(|| {
                self.files
                    .iter()
                    .find(|(old, _)| kind(old).is_some() && kind(old) == kind(name))
            })
            .map(|(_, id)| *id)
    }
}

impl<'r> Finder<'r> {
    fn new(repo: &'r Repository, thin: bool) -> Self {
        Self {
            repo,
            thin,
            items: Vec::new(),
            seen: HashSet::new(),
            depth: HashMap::new(),
            step: None,
            gone: None,
        }
    }

    fn find(mut self, tips: &[Oid], known: &[Oid]) -> Result<Vec<Item>> {
        let mut walk = self.repo.revwalk()?;
        // Oldest first: every file then follows the version it changed.
        walk.set_sorting(Sort::TOPOLOGICAL | Sort::REVERSE)?;
        for id in known {
            if let Ok(commit) = self
                .repo
                .find_object(*id, None)
                .and_then(|o| o.peel_to_commit())
            {
                walk.hide(commit.id())?;
            }
        }
        for id in tips {
            let mut object = self.repo.find_object(*id, None)?;
            while let Some(tag) = object.as_tag() {
                if !known.contains(&tag.id()) && self.seen.insert(tag.id()) {
                    self.items.push(Item {
                        id: tag.id(),
                        base: None,
                    });
                }
                object = tag.target()?;
            }
            walk.push(object.peel_to_commit()?.id())?;
        }
        for id in walk {
            self.commit(&self.repo.find_commit(id?)?)?;
        }
        Ok(self.items)
    }

    fn commit(&mut self, commit: &Commit<'r>) -> Result<()> {
        let before = commit
            .parents()
            .map(|p| p.tree())
            .collect::<Result<Vec<_>, _>>()?;
        let tree = commit.tree()?;
        if before.iter().all(|t| t.id() != tree.id()) {
            self.gone = None;
            self.step = before.first().map(|old| (old.clone(), tree.clone()));
            self.tree(&tree, &before)?;
        }
        if self.seen.insert(commit.id()) {
            self.items.push(Item {
                id: commit.id(),
                base: None,
            });
        }
        Ok(())
    }

    fn tree(&mut self, tree: &Tree, before: &[Tree]) -> Result<()> {
        if !self.seen.insert(tree.id()) {
            return Ok(());
        }
        self.add(tree.id(), before.first().map(Tree::id));
        for entry in tree.iter() {
            let (id, name) = (entry.id(), entry.name_bytes());
            let old: Vec<_> = before
                .iter()
                .filter_map(|t| t.get_name_bytes(name))
                .collect();
            if old.iter().any(|o| o.id() == id) || self.seen.contains(&id) {
                continue;
            }
            match entry.kind() {
                Some(ObjectType::Tree) => {
                    let below = old
                        .iter()
                        .filter(|o| o.kind() == Some(ObjectType::Tree))
                        .map(|o| self.repo.find_tree(o.id()))
                        .collect::<Result<Vec<_>, _>>()?;
                    if below.is_empty() && self.gone()?.ids.contains(&id) {
                        continue; // the folder only moved
                    }
                    self.tree(&self.repo.find_tree(id)?, &below)?;
                }
                Some(ObjectType::Blob) => {
                    let mut base = old
                        .iter()
                        .find(|o| o.kind() == Some(ObjectType::Blob))
                        .map(|o| o.id());
                    if base.is_none() {
                        let gone = self.gone()?;
                        if gone.ids.contains(&id) {
                            continue; // the file only moved
                        }
                        base = gone.like(name);
                    }
                    self.seen.insert(id);
                    self.add(id, base);
                }
                // A repository inside the project is only named by its revision.
                _ => {}
            }
        }
        Ok(())
    }

    fn add(&mut self, id: Oid, base: Option<Oid>) {
        let base = base
            .filter(|b| self.thin || self.depth.contains_key(b))
            .filter(|b| self.depth.get(b).is_none_or(|&d| d < CHAIN));
        self.depth.insert(
            id,
            base.map_or(0, |b| self.depth.get(&b).copied().unwrap_or(0) + 1),
        );
        self.items.push(Item { id, base });
    }

    fn gone(&mut self) -> Result<Rc<Gone>> {
        if self.gone.is_none() {
            let mut gone = Gone::default();
            if let Some((old, new)) = &self.step {
                self.compare(old, Some(new), &mut gone)?;
            }
            self.gone = Some(Rc::new(gone));
        }
        Ok(self.gone.clone().expect("just set"))
    }

    fn compare(&self, old: &Tree, new: Option<&Tree>, gone: &mut Gone) -> Result<()> {
        for entry in old.iter() {
            let now = new.and_then(|t| t.get_name_bytes(entry.name_bytes()));
            if now.as_ref().is_some_and(|n| n.id() == entry.id()) {
                continue;
            }
            gone.ids.insert(entry.id());
            match entry.kind() {
                Some(ObjectType::Tree) => {
                    let below = now
                        .filter(|n| n.kind() == Some(ObjectType::Tree))
                        .map(|n| self.repo.find_tree(n.id()))
                        .transpose()?;
                    self.compare(&self.repo.find_tree(entry.id())?, below.as_ref(), gone)?;
                }
                Some(ObjectType::Blob) if now.is_none() => {
                    gone.files.push((entry.name_bytes().to_vec(), entry.id()))
                }
                _ => {}
            }
        }
        Ok(())
    }
}

fn write(project: &Project, items: Vec<Item>, task: &Task) -> Result<Pack> {
    let folder = project.repo.path().to_owned();
    let (next, large) = (AtomicUsize::new(0), Mutex::new(()));
    let threads = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(items.len())
        .min(8);
    let mut sink = Sink::new(project);
    sink.write(&[&b"PACK\0\0\0\x02"[..], &(items.len() as u32).to_be_bytes()].concat())?;
    let (sender, receiver) = mpsc::sync_channel::<Result<Encoded>>(threads * 2);
    std::thread::scope(|scope| {
        // It goes with the first failure, and then nobody waits to hand over what is not wanted any more.
        let receiver = receiver;
        let work = || {
            let repo = Repository::open(&folder);
            loop {
                let Some(item) = items.get(next.fetch_add(1, Ordering::Relaxed)) else {
                    return;
                };
                let done = task.check().and_then(|()| match &repo {
                    Ok(repo) => encode(repo, item, &large),
                    Err(e) => Err(Error::from(e.message())),
                });
                if sender.send(done).is_err() {
                    return;
                }
            }
        };
        for _ in 1..threads {
            scope.spawn(work);
        }
        if threads == 1 {
            // One object, or one core: a second thread would only cost time.
            let repo = Repository::open(&folder)?;
            for (n, item) in items.iter().enumerate() {
                task.check()?;
                sink.write(&encode(&repo, item, &large)?.bytes)?;
                task.step(Stage::Packing, n as u64 + 1, items.len() as u64);
            }
            return Ok(());
        }
        scope.spawn(work);
        // Each object is written as soon as it is ready, so that nothing piles up in memory. Only a change waits until
        // its base is written, as in the packs of Git itself: libgit2 cannot complete a thin pack in another order.
        let mut open: HashSet<Oid> = items.iter().map(|item| item.id).collect();
        let mut waiting: HashMap<Oid, Vec<Encoded>> = HashMap::new();
        for n in 0..items.len() {
            let mut ready = vec![receiver.recv().expect("one answer for each object")?];
            while let Some(object) = ready.pop() {
                match object.base.filter(|base| open.contains(base)) {
                    Some(base) => waiting.entry(base).or_default().push(object),
                    None => {
                        sink.write(&object.bytes)?;
                        open.remove(&object.id);
                        ready.extend(waiting.remove(&object.id).unwrap_or_default());
                    }
                }
            }
            task.step(Stage::Packing, n as u64 + 1, items.len() as u64);
        }
        Ok::<_, Error>(())
    })?;
    sink.finish()
}

/// One object as it stands in a pack: a header, the base when it is a change, and the compressed bytes.
struct Encoded {
    id: Oid,
    base: Option<Oid>,
    bytes: Vec<u8>,
}

fn encode(repo: &Repository, item: &Item, large: &Mutex<()>) -> Result<Encoded> {
    let odb = repo.odb()?;
    let (size, _) = odb.read_header(item.id)?;
    if size > WHOLE {
        // Whoever asked for the pack knows how to say which file this is.
        return Err(Error::from("A file is too large for the history.").with_code(IN_HISTORY));
    }
    // One very large file at a time, or a push of several would need the memory of all of them.
    let _one = (size > COMPARABLE / 4).then(|| large.lock().unwrap());
    let object = odb.read(item.id)?;
    let content = object.data();
    if let Some(base) = item.base.filter(|_| (64..=COMPARABLE).contains(&size)) {
        if odb
            .read_header(base)
            .is_ok_and(|(size, _)| size <= COMPARABLE)
        {
            if let Some(change) = delta::encode(odb.read(base)?.data(), content, size / 2) {
                return Ok(Encoded {
                    id: item.id,
                    base: Some(base),
                    bytes: deflate(7, &change, base.as_bytes())?,
                });
            }
        }
    }
    let kind = match object.kind() {
        ObjectType::Commit => 1,
        ObjectType::Tree => 2,
        ObjectType::Tag => 4,
        _ => 3,
    };
    Ok(Encoded {
        id: item.id,
        base: None,
        bytes: deflate(kind, content, &[])?,
    })
}

fn deflate(kind: u8, content: &[u8], base: &[u8]) -> Result<Vec<u8>> {
    let mut size = content.len();
    let mut head = vec![kind << 4 | (size & 15) as u8];
    size >>= 4;
    while size > 0 {
        *head.last_mut().expect("has one") |= 128;
        head.push((size & 127) as u8);
        size >>= 7;
    }
    head.extend_from_slice(base);
    let mut encoder = ZlibEncoder::new(head, level(content));
    encoder.write_all(content)?;
    Ok(encoder.finish()?)
}

/// Results of solvers and files that are archives inside do not get smaller. Trying costs a second for each 50 MB.
fn level(content: &[u8]) -> Compression {
    const SAMPLE: usize = 64 * 1024;
    if content.len() < 16 * SAMPLE {
        return Compression::default();
    }
    let shrinks = [content.len() / 4, content.len() / 2, content.len() / 4 * 3]
        .iter()
        .any(|&at| {
            let mut trial = ZlibEncoder::new(Vec::new(), Compression::fast());
            trial
                .write_all(&content[at..at + SAMPLE])
                .and_then(|()| trial.finish())
                .is_ok_and(|out| out.len() < SAMPLE / 100 * 97)
        });
    if shrinks {
        Compression::default()
    } else {
        Compression::none()
    }
}

/// Memory while the pack fits one request, then a file.
struct Sink<'p> {
    project: &'p Project,
    memory: Vec<u8>,
    file: Option<(BufWriter<File>, Lock)>,
    size: u64,
    git: Sha1,
    whole: Sha256,
}

impl<'p> Sink<'p> {
    fn new(project: &'p Project) -> Self {
        Self {
            project,
            memory: Vec::new(),
            file: None,
            size: 0,
            git: Sha1::new(),
            whole: Sha256::new(),
        }
    }

    fn write(&mut self, bytes: &[u8]) -> Result<()> {
        self.git.update(bytes);
        self.append(bytes)
    }

    fn append(&mut self, bytes: &[u8]) -> Result<()> {
        self.whole.update(bytes);
        self.size += bytes.len() as u64;
        if self.file.is_none() && self.size > ONE_REQUEST as u64 {
            let lock = self.project.outgoing_lock()?;
            self.project.forget_pack()?;
            let mut file =
                BufWriter::with_capacity(1 << 20, File::create(self.project.private(KEPT))?);
            file.write_all(&std::mem::take(&mut self.memory))?;
            self.file = Some((file, lock));
        }
        match &mut self.file {
            Some((file, _)) => file.write_all(bytes)?,
            None => self.memory.extend_from_slice(bytes),
        }
        Ok(())
    }

    fn finish(mut self) -> Result<Pack> {
        let sum = self.git.finalize_reset();
        self.append(&sum)?;
        let data = match self.file {
            Some((file, lock)) => {
                file.into_inner().map_err(|e| e.into_error())?.sync_all()?;
                Data::File(self.project.private(KEPT), lock)
            }
            None => Data::Memory(self.memory),
        };
        Ok(Pack {
            size: self.size,
            sha256: hex(&self.whole.finalize()),
            data,
        })
    }
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{path::Path, process::Command};

    fn git(dir: &Path, args: &[&str], input: &[u8]) -> Vec<u8> {
        let mut command = crate::git::git_command(dir);
        command
            .args([
                "-c",
                "user.name=a",
                "-c",
                "user.email=a@b.c",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args);
        crate::git::feed(&mut command, "test", input).unwrap()
    }

    fn commit(project: &Project, message: &str) -> Oid {
        project.commit(message).unwrap();
        project.head().unwrap().unwrap().id()
    }

    /// A second copy that has `known`, and then the pack: Git must be able to complete and check it.
    fn received(project: &Project, tips: &[Oid], known: &[Oid], thin: bool) -> (usize, u64) {
        let copy = tempfile::tempdir().unwrap();
        git(copy.path(), &["init", "-q", "--bare", "."], b"");
        for id in known {
            let everything = git(
                project.root(),
                &["pack-objects", "--revs", "--stdout", "-q"],
                format!("{id}\n").as_bytes(),
            );
            git(copy.path(), &["index-pack", "--stdin"], &everything);
        }
        let pack = project
            .pack(tips, known, thin, &Task::quiet())
            .unwrap()
            .unwrap();
        let bytes = match &pack.data {
            Data::Memory(bytes) => bytes.clone(),
            Data::File(path, _) => fs::read(path).unwrap(),
        };
        assert_eq!(
            (bytes.len() as u64, hex(&Sha256::digest(&bytes))),
            (pack.size, pack.sha256)
        );
        let name = git(
            copy.path(),
            &["index-pack", "--stdin", "--fix-thin", "--strict"],
            &bytes,
        );
        let name = String::from_utf8(name)
            .unwrap()
            .trim()
            .replace("pack\t", "");
        let listed = git(
            copy.path(),
            &[
                "verify-pack",
                "-v",
                &format!("objects/pack/pack-{name}.idx"),
            ],
            b"",
        );
        // id, type, size, size in the pack, offset, and for a change its depth and its base
        let listed = String::from_utf8(listed).unwrap();
        let rows: Vec<Vec<&str>> = listed
            .lines()
            .map(|line| line.split_whitespace().collect())
            .filter(|row: &Vec<_>| row[0].len() == 40)
            .collect();
        let offset: HashMap<&str, u64> = rows
            .iter()
            .map(|row| (row[0], row[4].parse().unwrap()))
            .filter(|(_, at)| *at < pack.size - 20)
            .collect();
        for row in rows.iter().filter(|row| row.len() == 7) {
            assert!(
                offset.get(row[6]).is_none_or(|base| *base < offset[row[0]]),
                "a change comes before its base"
            );
        }
        for id in tips {
            let listed = Command::new("git")
                .current_dir(copy.path())
                .args(["rev-list", "--objects", &id.to_string()])
                .output()
                .unwrap();
            assert!(
                listed.status.success(),
                "{}",
                String::from_utf8_lossy(&listed.stderr)
            );
        }
        (offset.len(), pack.size)
    }

    #[test]
    fn git_accepts_every_pack_and_small_edits_stay_small() {
        let folder = tempfile::tempdir().unwrap();
        let project = Project::init(folder.path()).unwrap();
        project.set_identity("Ada", "ada@example.org").unwrap();
        let write = |name: &str, data: &[u8]| {
            fs::create_dir_all(folder.path().join(name).parent().unwrap()).unwrap();
            fs::write(folder.path().join(name), data).unwrap();
        };
        let mut seed = 1u32;
        let mut noise = |n: usize| -> Vec<u8> {
            (0..n)
                .map(|_| {
                    seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                    (seed >> 24) as u8
                })
                .collect()
        };
        let step: Vec<u8> = (0..30_000)
            .flat_map(|n| {
                format!("#{n}=CARTESIAN_POINT('',({},{},0.));\n", n % 97, n % 89).into_bytes()
            })
            .collect();
        write("part.step", &step);
        write("deep/er/results.raw", &noise(300_000));
        write("a.txt", b"small\n");
        let first = commit(&project, "first");
        assert_eq!(received(&project, &[first], &[], false).0, 7);

        let mut edited = step.clone();
        edited.splice(500_000..500_010, *b"(1,2,3.5)!");
        write("part.step", &edited);
        let second = commit(&project, "edit");
        let (objects, size) = received(&project, &[second], &[first], true);
        assert_eq!(objects, 3);
        assert!(size < 700, "{size} bytes for a small edit");
        // Without the project's version to refer to, the file travels whole.
        assert!(received(&project, &[second], &[first], false).1 > 10_000);

        // A moved folder and a moved, edited file cost their trees, not their contents.
        fs::rename(folder.path().join("deep"), folder.path().join("moved")).unwrap();
        fs::rename(
            folder.path().join("part.step"),
            folder.path().join("bracket.step"),
        )
        .unwrap();
        edited.truncate(900_000);
        write("bracket.step", &edited);
        let third = commit(&project, "move");
        let (_, size) = received(&project, &[third], &[second], true);
        assert!(size < 1_000, "{size} bytes for a move");

        // A longer history in one push, with a tag and a merge.
        for n in 0..70 {
            write("a.txt", format!("version {n}\n").repeat(100).as_bytes());
            commit(&project, "again");
        }
        project
            .create_branch("side", Some(&third.to_string()))
            .unwrap();
        project.switch("side", &Task::quiet()).unwrap();
        write("side.csv", &noise(5_000));
        commit(&project, "side");
        project.switch("main", &Task::quiet()).unwrap();
        project.merge("side", &Task::quiet()).unwrap();
        project.create_tag("v1", "tested", "HEAD").unwrap();
        let tag = project.repo.refname_to_id("refs/tags/v1").unwrap();
        received(&project, &[tag], &[third], true);
        received(&project, &[tag], &[first], true);
        received(&project, &[tag], &[], false);
        assert!(project
            .pack(&[third], &[tag, second], true, &Task::quiet())
            .unwrap()
            .is_none());
    }

    #[test]
    fn a_pack_that_is_stopped_ends_at_once() {
        let folder = tempfile::tempdir().unwrap();
        let project = Project::init(folder.path()).unwrap();
        project.set_identity("Ada", "ada@example.org").unwrap();
        for n in 0..300 {
            fs::write(folder.path().join(format!("{n}.csv")), format!("{n}\n")).unwrap();
        }
        let tip = commit(&project, "Many");
        let stop = std::sync::Arc::new(std::sync::OnceLock::<crate::Cancel>::new());
        let handle = stop.clone();
        let task = Task::new(move |_| handle.get().unwrap().cancel());
        stop.set(task.cancel_handle()).ok();
        let (done, ended) = mpsc::channel();
        std::thread::spawn(move || {
            let result = project.pack(&[tip], &[], true, &task);
            done.send(result.err().map(|e| e.kind())).ok();
        });
        let ended = ended.recv_timeout(std::time::Duration::from_secs(60));
        assert_eq!(ended, Ok(Some(Kind::Cancelled)));
    }
}
