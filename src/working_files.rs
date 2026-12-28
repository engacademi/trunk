//! Real files on the computer, one light file in the cloud.
//!
//! For a design, Git holds its master (`amp.easim.json`) and the folder holds the files that other programs open
//! (`amp.kicad_sch`). This module keeps the two in step. It is the only place that knows both. A ledger in
//! `.git/trunk/files.json` remembers, for each design, which version the folder shows and what was written, so an
//! edit is noticed and never overwritten.
//!
//! All of this applies to copies that are linked to the cloud. In a purely local project, a master is a file like any
//! other. So is a master that somebody wants in the folder as it is: only combining and describing know it as a design.
mod edits;
mod merging;
mod naming;
mod renames;
mod types;
mod writing;

use crate::{
    error::{Error, Result},
    history::find_renames,
    place::{self, is_behind_link},
    project::{plain, Project},
    state::TypesToSend,
    task::{Stage, Task},
    time,
    worktree::{bytes_of, name_a_few, path_of, remove_file, Clash, Edit, FileStatus},
};
use git2::{
    Commit, Delta, DiffOptions, Index, IndexEntry, IndexTime, ObjectType, Oid, Repository, Tree,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    fs, io,
    io::Write,
    path::{Component, Path, PathBuf},
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, Mutex, OnceLock,
    },
    time::UNIX_EPOCH,
};
use trunk_files::{belongs, is_master, Back, Choices, Files, WorkFile, Written};

const LEDGER: &str = "files.json";
/// Both tell that a master is not missing from the folder but left out on purpose. Git looks at the first, libgit2
/// also needs the second.
const SKIP_WORKTREE: u16 = 1 << 14;
const ASSUME_VALID: u16 = 1 << 15;
const REGULAR: u32 = 0o100644;
/// Designs converted at a time, so that a large project is never in memory as a whole.
const BATCH: usize = 32;
/// Models that the 3D converter writes between two moments at which the work can stop.
const FEW: usize = 8;
/// From this many written files on, looking for changes takes another way.
const CROWD: usize = 64;

/// What other programs and systems leave beside somebody's files. Nobody means to save these. Who does names the file:
/// trunk add board.kicad_prl. From then on it is a file like all others.
const SCRATCH: &[&str] = &[
    "*.kicad_prl",
    // KiCad's own backups. Another folder with such a name can hold somebody's work.
    "**/*-backups/*-????-??-??_??????.zip",
    "_autosave-*",
    "\\#auto_saved_files#",
    "~*.lck",
    "fp-info-cache",
    "*.kicad_sch-bak",
    "*.kicad_pcb-bak",
    "*.dwl",
    "*.dwl2",
    "*.sv$",
    "bsim3.out",
    "bsim4*.out",
    "b3v3*.out",
    "~$*",
    ".~lock.*#",
    ".*.trunk-part",
    ".DS_Store",
    "Thumbs.db",
    "desktop.ini",
];
const BLOCK: [&str; 2] = ["# Trunk writes the lines from here", "# to here."];

/// The beginning of Trunk's block in .git/info/exclude.
fn scratch() -> String {
    format!("{}\n{}\n", BLOCK[0], SCRATCH.join("\n"))
}

/// Whether a file is one of those.
pub(crate) fn is_scratch(path: &Path) -> bool {
    fn like(name: &[u8], pattern: &[u8]) -> bool {
        match pattern.split_first() {
            None => name.is_empty(),
            Some((b'*', rest)) => (0..=name.len()).any(|n| like(&name[n..], rest)),
            Some((sign, rest)) => name
                .split_first()
                .is_some_and(|(c, more)| (*sign == b'?' || sign == c) && like(more, rest)),
        }
    }
    let part = |p: Option<&std::ffi::OsStr>| p.unwrap_or_default().to_string_lossy().into_owned();
    let name = part(path.file_name());
    let inside = format!("{}/{name}", part(path.parent().and_then(Path::file_name)));
    SCRATCH
        .iter()
        .any(|pattern| match pattern.strip_prefix("**/") {
            Some(pattern) => like(inside.as_bytes(), pattern.as_bytes()),
            None => like(name.as_bytes(), pattern.trim_start_matches('\\').as_bytes()),
        })
}

pub(crate) fn library() -> &'static Files {
    static FILES: OnceLock<Files> = OnceLock::new();
    FILES.get_or_init(Files::new)
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Ledger {
    /// Of the converters. Another version may write other bytes for the same design.
    converters: u32,
    pub choices: Choices,
    designs: BTreeMap<String, Design>,
    /// Designs that had to be written under another name, such as `amp 2.easim.json`.
    names: BTreeMap<String, String>,
    /// The project files that KiCad makes beside schematics from Trunk. They are scratch files too, also on a branch
    /// that does not have the schematic.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    kicad_projects: BTreeSet<String>,
    /// When this was written. A file that is not older may have changed after it was recorded.
    #[serde(skip)]
    saved: (i64, u32),
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Design {
    /// The master in the index when the folder was last in step with it. Empty when it is not in the index.
    index: String,
    /// The master that the files show. It differs from `index` when the folder holds a change that is not staged.
    shows: String,
    /// Empty for a design that is in the folder as its master.
    files: Vec<Made>,
    /// The other side's version, written beside this one while a merge needs a person.
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    cloud: Vec<Made>,
    /// The last edit that was read back.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    edit: Option<Reading>,
    /// Its 3D model is a SolidCraft file until the 3D converter is on this computer.
    #[serde(skip_serializing_if = "std::ops::Not::not", default)]
    waits: bool,
}

/// Edited files, and the master they amount to. Reading them takes time, and people look at the status often.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Reading {
    files: Vec<Made>,
    sum: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Made {
    path: String,
    size: u64,
    time: (i64, u32),
    sum: String,
    /// Made for viewing. Its edits are not saved.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    copy: bool,
    /// Recorded by this process.
    #[serde(skip)]
    fresh: bool,
}

/// What became of a file since it was written.
#[derive(Clone, Copy, PartialEq)]
enum Now {
    AsWritten,
    Edited,
    Gone,
}

/// What each kind of design becomes on this computer.
#[derive(Clone, Debug, Serialize)]
pub struct FileTypes {
    /// Whether this copy is connected to the cloud. Without that, designs stay as they are.
    pub linked: bool,
    /// The type for each kind, as in `file_types.json`.
    pub effective: BTreeMap<&'static str, String>,
    /// A choice made here that the website does not know yet. The next sync sends it.
    pub not_sent: bool,
    /// The kinds that this project has, as far as the names of its files say.
    pub present: Vec<&'static str>,
}

/// How to settle a file that both sides of a merge changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Take {
    /// The file as it is in the folder now.
    AsItIs,
    Mine,
    Cloud,
    /// Keep mine, and save the cloud's version as a design of its own.
    Both,
}

/// What reading an edited design back gave, and the files as they were when they were read.
#[derive(Default)]
struct Read {
    master: Vec<u8>,
    notes: Vec<String>,
    absorbed: Vec<String>,
    seen: HashMap<String, Made>,
    /// The edited files had something that the design has no place for.
    loses: bool,
    /// The files do not show this version yet.
    rewrite: bool,
}

/// For each file that Trunk wrote, the design it shows.
type Owners = HashMap<String, String>;

impl Ledger {
    /// The name the library gets for a design, and the start of the name of each of its files.
    fn name<'a>(&'a self, master: &'a str) -> &'a str {
        self.names
            .get(master)
            .map_or(own_name(master), String::as_str)
    }

    fn owner(&self, path: &str) -> Option<&str> {
        let mut all = self.designs.iter();
        all.find(|(_, d)| d.files.iter().chain(&d.cloud).any(|f| f.path == path))
            .map(|(master, _)| master.as_str())
    }

    /// Whether the folder shows this design as other files and not as its master.
    pub(crate) fn converts(&self, master: &str) -> bool {
        self.designs
            .get(master)
            .is_some_and(|d| !d.files.is_empty())
    }

    fn waits(&self, master: &str, bytes: &[u8]) -> bool {
        library().needs_engine(self.name(master), bytes, &self.choices)
    }

    /// Whether the master is not in the folder: other files show the design, or this computer cannot have the master.
    fn leaves_out(&self, master: &str) -> bool {
        let shown = |d: &Design| !d.files.is_empty() && d.files.iter().all(|f| f.path != master);
        self.designs.get(master).is_some_and(shown) || !place::fits(Path::new(master))
    }
}

impl Design {
    /// The files that stand for the design: an edit in one is an edit of the design, and without them it is deleted.
    /// Files made for viewing only count when there are no others.
    fn own(&self) -> impl Iterator<Item = &Made> {
        let only_copies = self.files.iter().all(|f| f.copy);
        self.files.iter().filter(move |f| only_copies || !f.copy)
    }
}

fn id(text: &str) -> Result<Oid> {
    Ok(Oid::from_str(text)?)
}

/// A path as the ledger and the library write it. None when it is not Unicode.
fn text_of(path: &Path) -> Option<String> {
    String::from_utf8(bytes_of(path)).ok()
}

fn folder_of(master: &str) -> &str {
    master.rsplit_once('/').map_or("", |(folder, _)| folder)
}

fn own_name(master: &str) -> &str {
    master.rsplit('/').next().unwrap_or(master)
}

fn join(master: &str, name: &str) -> String {
    match folder_of(master) {
        "" => name.to_owned(),
        folder => format!("{folder}/{name}"),
    }
}

/// The part of `path` below the folder of `master`.
fn beside<'p>(master: &str, path: &'p str) -> Option<&'p str> {
    match folder_of(master) {
        "" => Some(path),
        folder => path.strip_prefix(folder)?.strip_prefix('/'),
    }
}

/// `amp` and `.easim.json`
fn parts(name: &str) -> (&str, &str) {
    let small = name.to_ascii_lowercase();
    let ending = small.rfind(".ea").or_else(|| small.rfind(".studies."));
    name.split_at(ending.unwrap_or(name.len()))
}

/// `amp.easim.json` under the name `amp 2` or `amp (cloud)`.
fn renamed(name: &str, mark: &str) -> String {
    let (stem, ending) = parts(name);
    format!("{stem}{mark}{ending}")
}

pub(crate) fn stamp(meta: &fs::Metadata) -> (i64, u32) {
    let time = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .unwrap_or_default();
    (time.as_secs() as i64, time.subsec_nanos())
}

fn sum(bytes: &[u8]) -> Result<String> {
    Ok(Oid::hash_object(ObjectType::Blob, bytes)?.to_string())
}

pub(crate) fn is_missing(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
    )
}

/// Links and folders can have any name. Only a regular file is a design.
fn is_regular(mode: i32) -> bool {
    mode & 0o170000 == 0o100000
}

fn entry(path: &str, blob: Oid) -> IndexEntry {
    IndexEntry {
        ctime: IndexTime::new(0, 0),
        mtime: IndexTime::new(0, 0),
        dev: 0,
        ino: 0,
        mode: REGULAR,
        uid: 0,
        gid: 0,
        file_size: 0,
        id: blob,
        flags: 0,
        flags_extended: 0,
        path: path.as_bytes().to_vec(),
    }
}

/// An entry for a file that is not in the folder on purpose, under its name in Git.
pub(crate) fn left_out(name: &[u8], id: Oid, mode: u32) -> IndexEntry {
    IndexEntry {
        mode,
        flags: ASSUME_VALID,
        flags_extended: SKIP_WORKTREE,
        path: name.to_owned(),
        ..entry("", id)
    }
}

/// One exact line for .git/info/exclude. A name can hold the end of a line, which stands for any character there.
fn pattern(path: &str) -> String {
    let mut line = String::from("/");
    for c in path.chars() {
        if matches!(c, '*' | '?' | '[' | ']' | '\\' | ' ') {
            line.push('\\');
        }
        line.push(if matches!(c, '\n' | '\r') { '?' } else { c });
    }
    line
}

/// The refusal that Git gives too, when a move would replace a file that no revision has.
pub(crate) fn in_the_way(names: Vec<String>) -> Error {
    Error::conflict(
        format!("{} would be overwritten. Trunk does not keep a version of it, so move or rename it, then try again.", name_a_few(&names)),
        names,
    )
}

impl Project {
    /// Whether designs take the form of other programs' files here.
    pub(crate) fn converts(&self) -> bool {
        self.linked.get().unwrap_or_else(|| {
            let linked = matches!(self.link(), Ok(Some(_)));
            self.linked.set(Some(linked));
            linked
        })
    }

    pub(crate) fn is_design(&self, path: &Path) -> bool {
        text_of(path).is_some_and(|p| is_master(&p)) && self.converts()
    }

    /// The designs among these paths that Trunk writes itself, and the files that it leaves to libgit2. A design that
    /// is in the folder as its master is one of those. `trees` are the revisions the paths come from.
    pub(crate) fn apart(&self, paths: &[PathBuf], trees: &[&Tree]) -> (Vec<PathBuf>, Vec<PathBuf>) {
        if !self.converts() {
            return (Vec::new(), paths.to_vec());
        }
        let ledger = self.ledger();
        paths.iter().cloned().partition(|path| {
            let by_name = text_of(path).is_some_and(|p| {
                let as_it_is = ledger.designs.contains_key(&p) && !ledger.converts(&p);
                is_master(&p) && (!as_it_is || !place::fits(path))
            });
            by_name
                && trees.iter().all(|tree| {
                    tree.get_path(path)
                        .map_or(true, |e| is_regular(e.filemode()))
                })
        })
    }

    /// Read once for each time it was saved. Whoever takes the lock of the project reads it again.
    pub(crate) fn ledger(&self) -> Arc<Ledger> {
        let path = self.here(LEDGER);
        let Some(saved) = path.metadata().ok().map(|meta| stamp(&meta)) else {
            return Arc::default();
        };
        if let Some(known) = self
            .known_ledger
            .borrow()
            .as_ref()
            .filter(|known| known.saved == saved)
        {
            return known.clone();
        }
        let read = fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Ledger>(&bytes).ok());
        let ledger = Arc::new(Ledger {
            saved,
            ..read.unwrap_or_default()
        });
        self.known_ledger.replace(Some(ledger.clone()));
        ledger
    }

    fn save_ledger(&self, ledger: &mut Ledger) -> Result<()> {
        ledger.converters = trunk_files::VERSION;
        let known = std::mem::take(&mut ledger.kicad_projects);
        let left = known.into_iter().filter(|p| self.root().join(p).exists());
        let sheets = ledger.designs.values().flat_map(|d| &d.files);
        let beside = sheets
            .filter_map(|f| Some(f.path.strip_suffix(".kicad_sch")?.to_owned() + ".kicad_pro"));
        ledger.kicad_projects = left.chain(beside).collect();
        // A file that changed in the very moment the ledger was last saved still has the time on record. Once the
        // ledger is newer, that time would vouch for it, so its contents are compared now.
        let saved = ledger.saved;
        for made in ledger
            .designs
            .values_mut()
            .flat_map(|d| &mut d.files)
            .filter(|f| !f.fresh && f.time >= saved)
        {
            if self.id_on_disk(&made.path)?.as_ref() != Some(&made.sum) {
                made.time = (0, 0);
            }
        }
        let (folder, path) = (self.here(""), self.here(LEDGER));
        fs::create_dir_all(&folder)?;
        let mut part = tempfile::NamedTempFile::new_in(&folder)?;
        part.write_all(&serde_json::to_vec(ledger).expect("plain data"))?;
        part.persist(&path).map_err(|e| e.error)?;
        ledger.saved = stamp(&path.metadata()?);
        ledger
            .designs
            .values_mut()
            .flat_map(|d| &mut d.files)
            .for_each(|f| f.fresh = false);
        self.known_ledger.replace(Some(Arc::new(ledger.clone())));
        self.exclude(ledger)
    }

    /// Whether what other programs leave is kept out of this project. Projects of Trunk 0.5 and older do not have it yet.
    pub(crate) fn leaves_out_scratch(&self) -> bool {
        let there = fs::read_to_string(self.repo.commondir().join("info/exclude"));
        there.is_ok_and(|text| text.contains(&scratch()))
    }

    pub(crate) fn leave_out_scratch(&self) -> Result<()> {
        self.exclude(&self.ledger())
    }

    /// Keep Trunk and stock Git from offering what other programs leave, and the written files as new ones.
    fn exclude(&self, ledger: &Ledger) -> Result<()> {
        let path = self.repo.commondir().join("info/exclude");
        let old = fs::read_to_string(&path).unwrap_or_default();
        let kept: Vec<&str> = match (old.find(BLOCK[0]), old.find(BLOCK[1])) {
            (Some(start), Some(end)) if start < end => old[..start]
                .lines()
                .chain(old[end + BLOCK[1].len()..].lines().skip(1))
                .collect(),
            _ => old.lines().collect(),
        };
        let files = ledger
            .designs
            .values()
            .flat_map(|d| d.files.iter().chain(&d.cloud));
        let paths = files.map(|f| &f.path).chain(&ledger.kicad_projects);
        let lines: BTreeSet<String> = paths.map(|path| pattern(path)).collect();
        let mut text: String = kept.iter().map(|line| format!("{line}\n")).collect();
        text.push_str(&scratch());
        lines
            .iter()
            .for_each(|line| text.push_str(&format!("{line}\n")));
        text.push_str(&format!("{}\n", BLOCK[1]));
        if text != old {
            let folder = path.parent().expect("inside .git");
            fs::create_dir_all(folder)?;
            // In one step: Git or another Trunk may read it at this moment.
            let mut part = tempfile::NamedTempFile::new_in(folder)?;
            part.write_all(text.as_bytes())?;
            part.persist(&path).map_err(|e| e.error)?;
        }
        Ok(())
    }

    fn master(&self, blob: &str) -> Result<Vec<u8>> {
        Ok(self.repo.find_blob(id(blob)?)?.content().to_vec())
    }

    fn look(&self, ledger: &Ledger, made: &Made) -> Result<Now> {
        let full = self.root().join(&made.path);
        let meta = match full.symlink_metadata() {
            Ok(meta) if meta.is_file() => meta,
            _ => return Ok(Now::Gone),
        };
        if meta.len() != made.size {
            return Ok(Now::Edited);
        }
        if stamp(&meta) == made.time && made.time < ledger.saved {
            return Ok(Now::AsWritten);
        }
        let same = Oid::hash_file(ObjectType::Blob, &full)?.to_string() == made.sum;
        Ok(if same { Now::AsWritten } else { Now::Edited })
    }

    /// The files that stand for a design, with what became of each. A change in one made for viewing counts as none.
    fn states<'d>(&self, ledger: &Ledger, design: &'d Design) -> Result<Vec<(&'d Made, Now)>> {
        let state = |made: &'d Made| match self.look(ledger, made)? {
            Now::Edited if made.copy => Ok((made, Now::AsWritten)),
            now => Ok((made, now)),
        };
        design.own().map(state).collect()
    }

    /// The files of a design in which somebody changed something. Saving a file again in another program is no change,
    /// whatever that program does to its bytes.
    fn changes<'d>(
        &self,
        ledger: &Ledger,
        master: &str,
        design: &'d Design,
    ) -> Result<Vec<(&'d Made, Now)>> {
        let states = self.states(ledger, design)?;
        let gone = states.iter().filter(|(_, now)| *now == Now::Gone).count();
        let changed: Vec<_> = states
            .into_iter()
            .filter(|(_, now)| *now != Now::AsWritten)
            .collect();
        if changed.is_empty() || gone == design.own().count() {
            return Ok(changed);
        }
        // One that cannot be read is certainly not the design that Trunk wrote.
        let same = self
            .amounts_to(ledger, master, design)
            .is_ok_and(|sum| sum == design.shows);
        Ok(if same { Vec::new() } else { changed })
    }

    /// The master that the edited files of a design amount to.
    fn amounts_to(&self, ledger: &Ledger, master: &str, design: &Design) -> Result<String> {
        let still = |reading: &Reading| {
            let present = |made: &&Made| {
                reading.files.iter().any(|f| f.path == made.path)
                    || self.root().join(&made.path).symlink_metadata().is_err()
            };
            design.own().collect::<Vec<_>>().iter().all(present)
                && reading.files.iter().all(|made| {
                    self.look(ledger, made)
                        .is_ok_and(|now| now == Now::AsWritten)
                })
        };
        if let Some(reading) = design.edit.as_ref().filter(|r| still(r)) {
            return Ok(reading.sum.clone());
        }
        if let Some(reading) = self.readings.borrow().get(master).filter(|r| still(r)) {
            return Ok(reading.sum.clone());
        }
        let read = self.read_back(ledger, master, design, &[], true)?;
        let reading = Reading {
            files: read.seen.into_values().collect(),
            sum: sum(&read.master)?,
        };
        let sum = reading.sum.clone();
        self.readings
            .borrow_mut()
            .insert(master.to_owned(), reading);
        Ok(sum)
    }

    /// Keep what reading edited files gave, unless another command works in the project now.
    fn remember_readings(&self) -> Result<()> {
        if self.readings.borrow().is_empty() {
            return Ok(());
        }
        let Ok(_lock) = self.lock_if_free() else {
            return Ok(());
        };
        let mut ledger = Ledger::clone(&self.ledger());
        for (master, reading) in self.readings.take() {
            if let Some(design) = ledger.designs.get_mut(&master) {
                design.edit = Some(reading);
            }
        }
        self.save_ledger(&mut ledger)
    }

    fn id_on_disk(&self, path: &str) -> Result<Option<String>> {
        if !place::fits(Path::new(path)) {
            return Ok(None); // Windows would open a device, and wait for it
        }
        match Oid::hash_file(ObjectType::Blob, self.root().join(path)) {
            Ok(id) => Ok(Some(id.to_string())),
            Err(_) if self.root().join(path).symlink_metadata().is_err() => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    /// A master that somebody put in the folder beside the files that show it, such as a download from the website.
    /// Stock Git leaves one too when it moves a branch. That one is a version we know, and no edit.
    fn dropped_in(&self, master: &str, design: &Design, staged: &str) -> Result<Option<Vec<u8>>> {
        let shown = design.files.is_empty() || design.files.iter().any(|f| f.path == master);
        if shown || !place::fits(Path::new(master)) {
            return Ok(None);
        }
        let bytes = match fs::read(self.root().join(master)) {
            Err(e) if is_missing(&e) => return Ok(None),
            read => read?,
        };
        let known = [design.index.as_str(), &design.shows, staged].contains(&sum(&bytes)?.as_str());
        Ok((!known).then_some(bytes))
    }

    /// Whether the folder holds a change of this design that neither Git nor the version `blob` has.
    fn holds_work(
        &self,
        ledger: &Ledger,
        master: &str,
        design: &Design,
        blob: &str,
    ) -> Result<bool> {
        if design.files.is_empty() {
            let same = self.id_on_disk(master)?.as_deref() == Some(blob);
            return Ok(!same && place::fits(Path::new(master)));
        }
        if self.dropped_in(master, design, blob)?.is_some()
            || (design.shows != design.index && design.shows != blob)
        {
            return Ok(true);
        }
        Ok(!self.changes(ledger, master, design)?.is_empty()
            && !self.is_half_moved(ledger, master, design, blob)?)
    }

    /// Whether every file is either as it was recorded or as the new version has it. Then a command was stopped while
    /// it wrote them, and nobody edited anything.
    fn is_half_moved(
        &self,
        ledger: &Ledger,
        master: &str,
        design: &Design,
        blob: &str,
    ) -> Result<bool> {
        let new = library()
            .write(ledger.name(master), &self.master(blob)?, &ledger.choices)
            .unwrap_or_default();
        for made in design.files.iter().filter(|f| !f.copy) {
            let written = new
                .files
                .iter()
                .find(|f| join(master, &f.name) == made.path);
            let now = fs::read(self.root().join(&made.path)).ok();
            if self.look(ledger, made)? != Now::AsWritten
                && now.as_ref() != written.map(|f| &f.bytes)
            {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// A file as it is now, and the record of what was read. The time is taken first, so a change that comes while the
    /// file is read is noticed later.
    fn read_file(&self, path: &str) -> Result<Option<(Vec<u8>, Made)>> {
        let full = self.root().join(path);
        let time = match full.symlink_metadata() {
            Ok(meta) if meta.is_file() => stamp(&meta),
            _ => return Ok(None),
        };
        match fs::read(&full) {
            Ok(bytes) => {
                let made = Made {
                    path: path.to_owned(),
                    size: bytes.len() as u64,
                    time,
                    sum: sum(&bytes)?,
                    copy: false,
                    fresh: true,
                };
                Ok(Some((bytes, made)))
            }
            Err(e) if is_missing(&e) => Ok(None),
            Err(e) => Err(format!(
                "{} cannot be read: {e}. Close it in other programs and try again.",
                plain(path)
            )
            .into()),
        }
    }

    /// Write one file and record it. Other programs never see half of it, and one that has it open is not disturbed
    /// when it stays the same.
    fn write_file(&self, path: &str, bytes: &[u8], copy: bool) -> Result<Made> {
        if let Some((now, made)) = self.read_file(path)? {
            if now == bytes {
                return Ok(Made { copy, ..made });
            }
        }
        let meta = place::write(self.root(), Path::new(path), bytes)?;
        Ok(Made {
            path: path.to_owned(),
            size: bytes.len() as u64,
            time: stamp(&meta),
            sum: sum(bytes)?,
            copy,
            fresh: true,
        })
    }

    /// Remove a file that Trunk wrote, unless somebody worked in it. Of a file made for viewing, the changed version is
    /// kept elsewhere, because the design goes on without it.
    fn give_up(&self, ledger: &Ledger, made: &Made, task: &Task) -> Result<()> {
        match self.look(ledger, made)? {
            Now::Edited if !made.copy => return Ok(()),
            Now::Edited => self.keep_copy_aside(made, task)?,
            Now::Gone | Now::AsWritten => {}
        }
        remove_file(self.root(), Path::new(&made.path))
    }

    /// Copy a changed file to a place of its own before Trunk writes over it.
    fn keep_aside(&self, made: &Made) -> Result<PathBuf> {
        let kept = self
            .private("kept")
            .join(time::now().to_string())
            .join(&made.path);
        fs::create_dir_all(kept.parent().expect("inside .git"))?;
        fs::copy(self.root().join(&made.path), &kept)?;
        Ok(kept)
    }

    fn keep_copy_aside(&self, made: &Made, task: &Task) -> Result<()> {
        let kept = self.keep_aside(made)?;
        task.note(format!("{} was made for viewing and gives way to a newer one. The version you changed is kept in {}.", plain(&made.path), kept.display()));
        Ok(())
    }

    /// Say which files made for viewing somebody changed. Those changes are not saved with the design.
    pub(crate) fn changed_copies(&self) -> Result<Vec<String>> {
        if !self.converts() {
            return Ok(Vec::new());
        }
        let ledger = self.ledger();
        let mut notes = Vec::new();
        for made in ledger
            .designs
            .values()
            .flat_map(|d| &d.files)
            .filter(|f| f.copy)
        {
            if self.look(&ledger, made)? == Now::Edited {
                notes.push(format!(
                    "{} was made for viewing. Your change in it is not saved with the design.",
                    plain(&made.path)
                ));
            }
        }
        Ok(notes)
    }
}
