//! Large files in the folder: what changed, what the next revision gets, and what takes their place when the project
//! moves to another one.
use super::*;
use std::{
    cell::RefCell,
    fs::File,
    io::Read,
    sync::atomic::{AtomicU64, Ordering},
};
use trunk_large::{
    fill::{fill, Known, Place},
    Hasher,
};

const RECORD: &str = "large.json";
/// Tells Git and libgit2 that a file is none of their business: `git add` does not take its contents into the history, and
/// `git rm` does not delete it, edited or not.
const SKIP_WORKTREE: u16 = 1 << 14;
/// Tells them that a file did not change. That is enough for one that is only in the cloud. They do not call it deleted, and
/// `git rm` takes it out of the project as usual.
const ASSUME_VALID: u16 = 1 << 15;
/// Systems take the time of a file from a clock that is behind by up to a tick.
const TICK: Duration = Duration::from_millis(25);
/// A plan that names more boxes than this makes a file slow to bring. It is stored whole again.
const SCATTERED: usize = 2000;

/// What this folder shows of large files.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Record {
    files: BTreeMap<String, Shown>,
    /// The index when its cards were last looked for. In a large project looking for them takes a while.
    index: Option<(i64, u32, u64)>,
    /// Whole files that left the folder, and when they were last changed.
    aside: BTreeMap<String, (i64, u32)>,
    /// When this was written. A file that is not older may have changed after it was recorded.
    #[serde(skip)]
    saved: (i64, u32),
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub(super) struct Shown {
    /// The card in the index when the folder was last in step with it. None when Git has no card for this file, and
    /// only its contents are remembered.
    pub card: Option<Card>,
    /// The file as it was last read. None when it is only in the cloud.
    pub here: Option<Seen>,
    /// Missing only because its contents could not be had at that moment. Nobody decided to leave it in the cloud.
    pub wanted: bool,
}

/// The contents of a file, and the time and size by which it is known without reading it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Seen {
    pub id: Id,
    pub size: u64,
    time: (i64, u32),
    /// Read by this process.
    #[serde(skip)]
    fresh: bool,
}

/// What Git has at a path: a card, and whether the file can be run.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Held {
    pub card: Card,
    pub mode: u32,
    pub blob: Oid,
}

/// Files that are in boxes and not in the index yet.
#[derive(Default)]
pub(crate) struct Boxed(Vec<(PathBuf, fs::Metadata, Card)>);

impl Boxed {
    /// These became a part of a design, which is what Git gets.
    pub fn leave_out(&mut self, paths: &[PathBuf]) {
        self.0.retain(|(path, ..)| !paths.contains(path));
    }
}

/// How a file in the folder compares with its card.
#[derive(Clone, Copy, Debug, PartialEq)]
enum State {
    Same,
    /// Only in the cloud, or not brought yet.
    Away,
    /// Still the version before, because something else than Trunk moved the index. The next command follows.
    Behind,
    Gone,
    Edited,
    /// There is a folder or a link in its place.
    Other,
}

/// Paths are bytes on Linux and JSON is text. No path has a zero in it, so the odd ones begin with one.
pub(super) fn key(path: &Path) -> String {
    String::from_utf8(bytes_of(path)).unwrap_or_else(|odd| {
        let digits: String = odd
            .as_bytes()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        format!("\0{digits}")
    })
}

pub(super) fn path_from(key: &str) -> PathBuf {
    let Some(digits) = key.strip_prefix('\0') else {
        return path_of(key.as_bytes());
    };
    let byte = |at| u8::from_str_radix(digits.get(at..at + 2)?, 16).ok();
    let bytes: Vec<u8> = (0..digits.len()).step_by(2).filter_map(byte).collect();
    path_of(&bytes)
}

impl Seen {
    pub(super) fn new(id: Id, meta: &fs::Metadata) -> Self {
        Self {
            id,
            size: meta.len(),
            time: stamp(meta),
            fresh: true,
        }
    }

    /// A file that is there and that nobody has read.
    pub(super) fn unread(meta: &fs::Metadata) -> Self {
        Self {
            id: Id::default(),
            size: meta.len(),
            time: (0, 0),
            fresh: false,
        }
    }

    /// A file that is not there any more.
    pub(super) fn before(card: Card) -> Self {
        Self {
            id: card.id,
            size: card.size,
            time: (0, 0),
            fresh: false,
        }
    }

    /// Whether the file is still the one that was read, going by its size and time.
    pub(super) fn is(&self, meta: &fs::Metadata, record: &Record) -> bool {
        self.size == meta.len()
            && self.time == stamp(meta)
            && (self.fresh || self.time < record.saved)
    }
}

/// The marks that an entry has for Git.
pub(super) fn marks(entry: &IndexEntry) -> (u16, u16) {
    (
        entry.flags & ASSUME_VALID,
        entry.flags_extended & SKIP_WORKTREE,
    )
}

/// The index entry of a large file. `meta` is what the system says of the file when it has the contents of the card. Git
/// compares all of it before it moves such a file away.
pub(super) fn entry(
    root: &Path,
    path: &Path,
    held: &Held,
    meta: Option<&fs::Metadata>,
) -> IndexEntry {
    let exists = meta.is_some() || root.join(path).symlink_metadata().is_ok();
    let time = |(seconds, nanoseconds)| IndexTime::new(seconds as i32, nanoseconds);
    let mut entry = IndexEntry {
        ctime: IndexTime::new(0, 0),
        mtime: time(meta.map(stamp).unwrap_or_default()),
        dev: 0,
        ino: 0,
        mode: held.mode,
        uid: 0,
        gid: 0,
        file_size: meta.map_or(0, |meta| meta.len() as u32),
        id: held.blob,
        flags: if exists { 0 } else { ASSUME_VALID },
        flags_extended: if exists { SKIP_WORKTREE } else { 0 },
        path: bytes_of(path),
    };
    #[cfg(unix)]
    if let Some(meta) = meta {
        use std::os::unix::fs::MetadataExt;
        entry.ctime = time((meta.ctime(), meta.ctime_nsec() as u32));
        (entry.dev, entry.ino) = (meta.dev() as u32, meta.ino() as u32);
        (entry.uid, entry.gid) = (meta.uid(), meta.gid());
    }
    #[cfg(not(unix))]
    if let Some(made) = meta.and_then(|meta| meta.created().ok()) {
        let since = made
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default();
        entry.ctime = time((since.as_secs() as i64, since.subsec_nanos()));
    }
    entry
}

/// Git goes by whole seconds. It does not trust an entry of a file that was saved in the second in which the index was
/// written, reads the file, and does not find the card. Such a file is rare, and the second is over soon.
pub(super) fn wait_out_second<'m>(files: impl IntoIterator<Item = &'m fs::Metadata>) {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    let now = since.unwrap_or_default();
    let over = |meta: &fs::Metadata| Duration::from_secs(stamp(meta).0.max(0) as u64 + 1) + TICK;
    // Nobody waits for a file with a time in the future.
    let soon = |over: &Duration| *over <= now + Duration::from_secs(1) + TICK;
    let latest = files.into_iter().map(over).filter(soon).max();
    if let Some(wait) = latest.and_then(|over| over.checked_sub(now)) {
        std::thread::sleep(wait);
    }
}

impl Record {
    pub(super) fn shown(&self, path: &str) -> Option<&Shown> {
        self.files.get(path)
    }

    pub(super) fn show(&mut self, path: &str, shown: Shown) {
        self.files.insert(path.to_owned(), shown);
    }

    pub(super) fn forget(&mut self, path: &str) {
        self.files.remove(path);
    }

    /// The paths at which the index had a card when the folder was last in step with it.
    pub(super) fn cards(&self) -> impl Iterator<Item = &String> {
        self.files
            .iter()
            .filter(|(_, shown)| shown.card.is_some())
            .map(|(path, _)| path)
    }

    /// Nothing changed the index since its cards were last looked for.
    pub(crate) fn is_in_step(&self, project: &Project) -> bool {
        self.index == project.index_stamp()
    }

    pub(super) fn saw_index(&mut self, project: &Project) {
        self.index = project.index_stamp();
    }

    /// The next command has to look at the index again.
    pub(super) fn is_behind(&mut self) {
        self.index = None;
    }

    /// The files that left the folder according to another record.
    pub(super) fn keeps_aside(&mut self, other: Self) {
        self.aside = other.aside;
    }

    /// This file left the folder and lies in the store now.
    pub(super) fn set_aside(&mut self, seen: Seen, store: &Store) {
        self.aside
            .retain(|id, _| Id::read(id).is_some_and(|id| store.file(id).exists()));
        self.aside.insert(seen.id.to_string(), seen.time);
    }

    /// Whether a file in the store is still the one that was put there.
    pub(super) fn vouches_for(&self, id: Id, meta: &fs::Metadata) -> bool {
        self.aside.get(&id.to_string()) == Some(&stamp(meta))
    }

    /// The files of the folder that are as they were when they were last read.
    pub(super) fn known(&self, root: &Path) -> Vec<(PathBuf, Id)> {
        let here = |(path, shown): (&String, &Shown)| {
            let (path, seen) = (root.join(path_from(path)), shown.here?);
            let meta = path.symlink_metadata().ok()?;
            (meta.is_file() && seen.is(&meta, self)).then_some((path, seen.id))
        };
        self.files.iter().filter_map(here).collect()
    }
}

impl Project {
    /// Read once for each time it was saved. Whoever takes the lock of the project reads it again.
    pub(crate) fn large_record(&self) -> Arc<Record> {
        let path = self.here(RECORD);
        let Some(saved) = path.metadata().ok().map(|meta| stamp(&meta)) else {
            return Arc::default();
        };
        if let Some(known) = self
            .known_record
            .borrow()
            .as_ref()
            .filter(|known| known.saved == saved)
        {
            return known.clone();
        }
        let read = fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Record>(&bytes).ok());
        let record = Arc::new(Record {
            saved,
            ..read.unwrap_or_default()
        });
        self.known_record.replace(Some(record.clone()));
        record
    }

    pub(super) fn save_record(&self, record: &mut Record) -> Result<()> {
        // Once the record is newer, it would vouch for a file that changed in the very moment it was last saved. Such a file is
        // read again when somebody asks for it.
        let saved = record.saved;
        for seen in record
            .files
            .values_mut()
            .filter_map(|shown| shown.here.as_mut())
        {
            if !seen.fresh && seen.time >= saved {
                seen.time = (0, 0);
            }
        }
        let folder = self.here("");
        fs::create_dir_all(&folder)?;
        let mut part = tempfile::NamedTempFile::new_in(&folder)?;
        part.write_all(&serde_json::to_vec(record).expect("plain data"))?;
        part.persist(self.here(RECORD)).map_err(|e| e.error)?;
        record.saved = stamp(&self.here(RECORD).metadata()?);
        self.known_record.replace(Some(Arc::new(record.clone())));
        Ok(())
    }

    pub(super) fn index_stamp(&self) -> Option<(i64, u32, u64)> {
        let meta = self.repo.path().join("index").metadata().ok()?;
        let (seconds, nanoseconds) = stamp(&meta);
        Some((seconds, nanoseconds, meta.len()))
    }

    /// The large files of the index. Those of an unfinished merge that need a person are not among them.
    pub(super) fn held(&self, index: &Index) -> Result<BTreeMap<String, Held>> {
        let record = self.large_record();
        let held = |entry: &IndexEntry| {
            let regular = entry.mode & 0o170000 == 0o100000 && entry.flags >> 12 & 3 == 0;
            // One that this computer cannot have is only an entry of the index.
            let regular = regular && self.path_here(&entry.path).is_some();
            let card = regular.then(|| self.card(entry.id)).flatten()?;
            Some(Held {
                card,
                mode: entry.mode,
                blob: entry.id,
            })
        };
        if record.index.is_some() && record.index == self.index_stamp() {
            let known = record
                .files
                .iter()
                .filter(|(_, shown)| shown.card.is_some());
            let known = known.filter_map(|(path, _)| {
                let entry = index.get_path(&path_from(path), 0)?;
                Some((path.clone(), held(&entry)?))
            });
            return Ok(known.collect());
        }
        // The size of the file rules out nearly every other one. It is not known for one that Git did not write.
        let may_be = |entry: &IndexEntry| {
            entry.file_size == 0
                || Card::may_be(entry.file_size.into())
                || entry.flags_extended & SKIP_WORKTREE != 0
        };
        let found = index.iter().filter(may_be).filter_map(|entry| {
            let held = held(&entry)?;
            Some((key(&path_of(&entry.path)), held))
        });
        Ok(found.collect())
    }

    /// Read a file to its end and tell what it holds. It is remembered with the time that the file had before.
    pub(super) fn identify(&self, path: &Path, record: &Record) -> Result<Option<Seen>> {
        let full = self.root().join(path);
        let meta = match full.symlink_metadata() {
            Ok(meta) if meta.is_file() => meta,
            Ok(_) => return Ok(None),
            Err(e) if is_missing(&e) => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        let path = key(path);
        let hashed = self.hashed.borrow().get(&path).copied();
        let known = record.files.get(&path).and_then(|shown| shown.here);
        if let Some(seen) = known
            .into_iter()
            .chain(hashed)
            .find(|seen| seen.is(&meta, record))
        {
            return Ok(Some(seen));
        }
        let read = || -> std::io::Result<Id> {
            let mut file = File::open(&full)?;
            let (mut sum, mut buffer) = (Hasher::new(), vec![0; 1 << 20]);
            loop {
                match file.read(&mut buffer) {
                    Ok(0) => return Ok(sum.end()),
                    Ok(some) => sum.add(&buffer[..some]),
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                    Err(e) => return Err(e),
                }
            }
        };
        let id = read().map_err(|e| problem(e.into(), Some(&path_from(&path))))?;
        let seen = Seen::new(id, &meta);
        self.hashed.borrow_mut().insert(path, seen);
        Ok(Some(seen))
    }

    /// Keep what reading files gave, unless another command works in the project now.
    pub(super) fn remember_hashed(&self) -> Result<()> {
        if self.hashed.borrow().is_empty() {
            return Ok(());
        }
        let Ok(_lock) = self.lock_if_free() else {
            return Ok(());
        };
        let mut record = Record::clone(&self.large_record());
        for (path, seen) in self.hashed.take() {
            record.files.entry(path).or_default().here = Some(seen);
        }
        self.save_record(&mut record)
    }

    fn state_of(&self, record: &Record, path: &str, card: Card) -> Result<State> {
        let shown = record.files.get(path).copied().unwrap_or_default();
        let file = path_from(path);
        let full = self.root().join(&file);
        let meta = match full.symlink_metadata() {
            Ok(meta) if meta.is_file() => meta,
            Ok(_) => return Ok(State::Other),
            Err(e) if is_missing(&e) => {
                return Ok(match shown.here {
                    Some(_) => State::Gone,
                    None => State::Away,
                })
            }
            Err(e) => return Err(e.into()),
        };
        if let (Some(before), Some(seen)) = (shown.card.filter(|c| *c != card), shown.here) {
            if seen.id == before.id && seen.is(&meta, record) {
                return Ok(State::Behind);
            }
        }
        if meta.len() != card.size {
            // Stock Git writes the card itself when it brings a branch.
            return Ok(match self.card_on_disk(&file, &meta) == Some(card) {
                true => State::Away,
                false => State::Edited,
            });
        }
        let now = self.identify(&file, record)?;
        Ok(match now.is_some_and(|seen| seen.id == card.id) {
            true => State::Same,
            false => State::Edited,
        })
    }

    pub(super) fn card_on_disk(&self, path: &Path, meta: &fs::Metadata) -> Option<Card> {
        if !Card::may_be(meta.len()) {
            return None;
        }
        Card::read(&fs::read(self.root().join(path)).ok()?)
    }

    /// Add what happened to large files since they were staged. Git is told to leave them alone and says nothing of it.
    pub(crate) fn with_large(
        &self,
        files: Vec<FileStatus>,
        only: Option<&[PathBuf]>,
    ) -> Result<Vec<FileStatus>> {
        let record = self.large_record();
        let held = self.held(&self.repo.index()?)?;
        if held.is_empty() {
            return Ok(files);
        }
        let mut edits = BTreeMap::new();
        for (path, held) in &held {
            let file = path_from(path);
            if only.is_some_and(|only| !only.iter().any(|folder| file.starts_with(folder))) {
                continue;
            }
            let edit = match self.state_of(&record, path, held.card)? {
                State::Same | State::Away | State::Behind => continue,
                State::Gone => Edit::Deleted,
                State::Edited => Edit::Modified,
                State::Other => Edit::TypeChanged,
            };
            edits.insert(file, edit);
        }
        self.remember_hashed()?;
        if edits.is_empty() {
            return Ok(files);
        }
        let (new, mut changed): (Vec<_>, Vec<_>) = files
            .into_iter()
            .partition(|file| file.unstaged == Some(Edit::Untracked));
        for file in &mut changed {
            file.unstaged = edits.remove(&file.path).or(file.unstaged);
        }
        changed.extend(edits.into_iter().map(|(path, edit)| FileStatus {
            path,
            old_path: None,
            staged: None,
            unstaged: Some(edit),
            conflict: None,
            design: None,
        }));
        changed.sort_by(|a, b| a.path.cmp(&b.path));
        changed.extend(new);
        Ok(changed)
    }

    /// Whether this folder has any large files.
    pub(crate) fn shows_cards(&self) -> bool {
        self.large_record().cards().next().is_some()
    }

    /// Whether Git has a card at this path, as of the last time the folder was in step with the index.
    pub(crate) fn is_shown_large(&self, path: &str) -> bool {
        let record = self.large_record();
        record
            .files
            .get(path)
            .is_some_and(|shown| shown.card.is_some())
    }

    /// Whether the next revision gets a card for this file as it is now.
    pub(crate) fn is_large_now(&self, path: &Path) -> bool {
        let meta = self.root().join(path).symlink_metadata();
        meta.is_ok_and(|meta| meta.is_file() && is_large(path, meta.len()))
    }

    /// Put these files into boxes. Pieces that earlier versions have are not stored again.
    pub(crate) fn box_large(&self, index: &Index, files: &[PathBuf], task: &Task) -> Result<Boxed> {
        if files.is_empty() {
            return Ok(Boxed::default());
        }
        let store = self.store();
        let mut known = Known::new();
        for held in self.held(index)?.values() {
            let plan = store.plan(held.card);
            let Some((plan, _)) = plan.filter(|(plan, _)| plan.boxes.len() <= SCATTERED) else {
                continue;
            };
            known.extend(plan.pieces.iter().map(|piece| {
                let place = Place {
                    in_box: plan.boxes[piece.in_box as usize],
                    offset: piece.offset,
                    stored: piece.stored,
                };
                (piece.id, place)
            }));
        }
        let full: Vec<PathBuf> = files.iter().map(|file| self.root().join(file)).collect();
        let look = || {
            full.iter()
                .map(fs::metadata)
                .collect::<std::io::Result<Vec<_>>>()
        };
        let before = look()?;
        let total: u64 = before.iter().map(fs::Metadata::len).sum();
        let room = trunk_large::room(self.repo.commondir());
        if let Some(room) = room.filter(|room| *room < total) {
            store.make_room(total - room, &HashSet::new())?; // all of it may be new
        }
        let making = store.making()?;
        let paths: Vec<&Path> = full.iter().map(PathBuf::as_path).collect();
        let done = AtomicU64::new(0);
        let report = |bytes| {
            let done = done.fetch_add(bytes, Ordering::Relaxed) + bytes;
            task.step(Stage::Saving, done, total);
            !task.is_cancelled()
        };
        let (filled, made) = fill(&paths, making.path(), &known, &report)
            .map_err(|(file, error)| problem(error, file.map(|n| files[n].as_path())))?;
        for ((file, meta), now) in files.iter().zip(&before).zip(look()?) {
            if (now.len(), stamp(&now)) != (meta.len(), stamp(meta)) {
                return Err(format!("{} changed while it was being saved. Wait until the other program has finished with it, then try again.", plain(&file.to_string_lossy())).into());
            }
        }
        store.keep(&made, making.path())?;
        let mut boxed = Boxed::default();
        for ((file, meta), filled) in files.iter().zip(before).zip(filled) {
            store.keep_plan(&filled.plan, filled.at)?;
            boxed.0.push((file.clone(), meta, filled.plan.card));
        }
        Ok(boxed)
    }

    /// Put the cards of these files into the index. `others` were staged too and may have been large before.
    pub(crate) fn stage_large(
        &self,
        index: &mut Index,
        boxed: Boxed,
        others: &[PathBuf],
    ) -> Result<()> {
        let mut record = Record::clone(&self.large_record());
        if boxed.0.is_empty() && record.files.is_empty() {
            return Ok(());
        }
        for path in others {
            record.files.remove(&key(path));
        }
        for (file, meta, card) in &boxed.0 {
            let card = *card;
            let held = Held {
                card,
                mode: self.mode_of(index, file, meta),
                blob: self.repo.blob(card.text().as_bytes())?,
            };
            index.add(&entry(self.root(), file, &held, Some(meta)))?;
            let shown = Shown {
                card: Some(card),
                here: Some(Seen::new(card.id, meta)),
                wanted: false,
            };
            record.files.insert(key(file), shown);
        }
        if !boxed.0.is_empty() {
            wait_out_second(boxed.0.iter().map(|(_, meta, _)| meta));
            index.write()?;
            self.guard();
        }
        record.saw_index(self);
        self.save_record(&mut record)
    }

    /// Like Git: whether a file can be run is taken from the disk where that means something, and otherwise from the
    /// revision before.
    fn mode_of(&self, index: &Index, path: &Path, meta: &fs::Metadata) -> u32 {
        #[cfg(unix)]
        if self
            .repo
            .config()
            .and_then(|c| c.get_bool("core.fileMode"))
            .unwrap_or(true)
        {
            use std::os::unix::fs::PermissionsExt;
            return if meta.permissions().mode() & 0o100 != 0 {
                0o100755
            } else {
                0o100644
            };
        }
        let _ = meta;
        let before = index.get_path(path, 0).map(|entry| entry.mode);
        before
            .filter(|mode| mode & 0o170000 == 0o100000)
            .unwrap_or(0o100644)
    }

    /// The index has other cards at these paths than before, or none. The files stay as they are, so they show as
    /// changed.
    pub(crate) fn note_cards(&self, index: &mut Index, paths: &[PathBuf]) -> Result<()> {
        let mut record = Record::clone(&self.large_record());
        let mut marked = false;
        for path in paths {
            let name = key(path);
            let entry = index.get_path(path, 0);
            let held = entry.as_ref().and_then(|entry| {
                let (mode, blob) = (entry.mode, entry.id);
                self.card(blob).map(|card| Held { card, mode, blob })
            });
            if let Some(held) = &held {
                index.add(&self::entry(self.root(), path, held, None))?;
                marked = true;
            } else if !record.files.contains_key(&name) {
                continue;
            }
            record.files.entry(name).or_default().card = held.map(|held| held.card);
        }
        if marked {
            index.write()?;
        }
        record
            .files
            .retain(|_, shown| shown.card.is_some() || shown.here.is_some());
        record.saw_index(self);
        self.save_record(&mut record)
    }
}

/// Files that were read since the project was opened, by path.
pub(crate) type Hashed = RefCell<HashMap<String, Seen>>;
