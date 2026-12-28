//! `.git/trunk/large`: the boxes, plans and whole files that this computer keeps beside the ones in the folder.
//!
//! `new` has the boxes that the project does not have yet, and a commit is only as safe as these. Everything else is
//! there to save time: it can be fetched or made again.
use super::*;
use std::fs::File;
use tempfile::TempDir;
use trunk_large::{boxes::Made, fill::Place};

const NEW: &str = "new";
/// Boxes that the project has. They go when there are too many.
const SENT: &str = "sent";
const PLANS: &str = "plans";
/// Files that left the folder, or wait to take their place there. Each is called by its contents.
const FILES: &str = "files";
/// Files that are still being put together.
const PARTS: &str = "parts";
const MAKING: &str = "making-";
/// What the boxes and files that the project has may take here, unless `trunk.largeCache` says something else.
const LIMIT: u64 = 2_000_000_000;
/// A download that nobody took up again for so long does not wait for more.
const FORGOTTEN: Duration = Duration::from_secs(14 * 24 * 60 * 60);

/// The folder of the store, and the one of Git that it is in.
pub(crate) struct Store(PathBuf, PathBuf);

impl Project {
    pub(crate) fn store(&self) -> Store {
        Store(self.private("large"), self.repo.commondir().to_owned())
    }

    /// How much this computer keeps of what is in the cloud too.
    fn cache_limit(&self) -> u64 {
        let set = self
            .repo
            .config()
            .and_then(|c| c.get_i64("trunk.largeCache"));
        set.map_or(LIMIT, |limit| limit.max(0) as u64)
    }

    /// Make room: forget the oldest boxes and files that the project has. Called with the lock held.
    pub(crate) fn tidy_store(&self) -> Result<()> {
        self.store().tidy(self.cache_limit())
    }
}

impl Store {
    pub fn exists(&self) -> bool {
        self.0.is_dir()
    }

    fn folder(&self, name: &str) -> Result<PathBuf> {
        let folder = self.0.join(name);
        fs::create_dir_all(&folder)?;
        Ok(folder)
    }

    /// Where a command puts boxes while it fills them. The folder goes with the command, or with a later one.
    pub fn making(&self) -> Result<TempDir> {
        fs::create_dir_all(&self.0)?;
        Ok(tempfile::Builder::new()
            .prefix(MAKING)
            .tempdir_in(&self.0)?)
    }

    /// Keep finished boxes until the project has them.
    pub fn keep(&self, made: &[Made], from: &Path) -> Result<()> {
        let folder = self.folder(NEW)?;
        for made in made {
            let name = made.id.to_string();
            fs::rename(from.join(&name), folder.join(&name))?;
        }
        Ok(())
    }

    /// A box that the project does not have yet, as far as this computer knows.
    pub fn new_box(&self, id: Id) -> Option<PathBuf> {
        Some(self.0.join(NEW).join(id.to_string())).filter(|path| path.is_file())
    }

    /// The project has these boxes now.
    pub fn sent(&self, boxes: impl IntoIterator<Item = Id>) -> Result<()> {
        let folder = self.folder(SENT)?;
        for id in boxes {
            if let Some(path) = self.new_box(id) {
                fs::rename(path, folder.join(id.to_string()))?;
            }
        }
        Ok(())
    }

    /// The project lost these boxes. The ones that are still here can be sent again.
    pub fn is_new_again(&self, boxes: &HashSet<Id>) -> Result<()> {
        let folder = self.folder(NEW)?;
        for name in boxes.iter().map(Id::to_string) {
            match fs::rename(self.0.join(SENT).join(&name), folder.join(&name)) {
                Err(e) if !is_missing(&e) => return Err(e.into()),
                _ => {}
            }
        }
        Ok(())
    }

    /// Where a box is that the project has too, or would be.
    pub fn sent_box(&self, id: Id) -> PathBuf {
        self.0.join(SENT).join(id.to_string())
    }

    pub fn has_box(&self, id: Id) -> bool {
        let name = id.to_string();
        [NEW, SENT]
            .iter()
            .any(|folder| self.0.join(folder).join(&name).is_file())
    }

    pub fn open_box(&self, id: Id) -> Option<File> {
        let name = id.to_string();
        [NEW, SENT]
            .iter()
            .find_map(|folder| File::open(self.0.join(folder).join(&name)).ok())
    }

    pub fn keep_plan(&self, plan: &Plan, at: Place) -> Result<()> {
        let folder = self.folder(PLANS)?;
        let mut bytes = at.in_box.0.to_vec();
        bytes.extend(at.offset.to_le_bytes());
        bytes.extend(at.stored.to_le_bytes());
        let plain = plan.bytes();
        bytes.extend(Press::new()?.pack(&plain)?.unwrap_or(plain));
        let mut part = tempfile::NamedTempFile::new_in(&folder)?;
        part.write_all(&bytes)?;
        part.persist(folder.join(plan.card.id.to_string()))
            .map_err(|e| e.error)?;
        Ok(())
    }

    /// How a file is put together, and where the project keeps the plan. A plan that cannot be read is no plan.
    pub fn plan(&self, card: Card) -> Option<(Plan, Place)> {
        let bytes = fs::read(self.0.join(PLANS).join(card.id.to_string())).ok()?;
        let (id, rest) = bytes.split_at_checked(32)?;
        let (numbers, stored) = rest.split_at_checked(8)?;
        let number =
            |at: usize| u32::from_le_bytes(numbers[at..at + 4].try_into().expect("4 bytes"));
        let place = Place {
            in_box: Id(id.try_into().expect("32 bytes")),
            offset: number(0),
            stored: number(4),
        };
        let plan = Plan::unpack(stored).ok().filter(|plan| plan.card == card)?;
        Some((plan, place))
    }

    /// Free the room that the contents of a file take here besides the folder. The project has them.
    pub fn forget(&self, card: Card) -> Result<()> {
        let plan = self.plan(card);
        let boxes = plan.iter().flat_map(|(plan, _)| &plan.boxes);
        let boxes = boxes.map(|id| self.sent_box(*id));
        for path in boxes.chain([self.file(card.id)]) {
            match fs::remove_file(path) {
                Err(e) if !is_missing(&e) => return Err(e.into()),
                _ => {}
            }
        }
        Ok(())
    }

    /// Git LFS makes the same cards and keeps its files by the same names. A project that used it can be shared with all its
    /// versions.
    pub fn of_git_lfs(&self, card: Card) -> Option<PathBuf> {
        let name = card.id.to_string();
        let path = self
            .lfs()
            .join("objects")
            .join(&name[..2])
            .join(&name[2..4]);
        let path = path.join(name);
        let whole = path.metadata().is_ok_and(|meta| meta.len() == card.size);
        whole.then_some(path)
    }

    fn lfs(&self) -> PathBuf {
        self.1.join("lfs")
    }

    /// Whether any large file was ever saved here.
    pub fn is_used(&self) -> bool {
        self.exists() || self.lfs().is_dir()
    }

    /// Where a whole file is, or would be.
    pub fn file(&self, id: Id) -> PathBuf {
        self.0.join(FILES).join(id.to_string())
    }

    /// The same, for somebody who is about to put it there.
    pub fn file_to_be(&self, id: Id) -> Result<PathBuf> {
        Ok(self.folder(FILES)?.join(id.to_string()))
    }

    pub fn part(&self, id: Id) -> Result<PathBuf> {
        Ok(self.folder(PARTS)?.join(id.to_string()))
    }

    /// Every whole file that is here.
    pub fn files(&self) -> Vec<Id> {
        list(&self.0.join(FILES))
            .into_iter()
            .map(|(id, _)| id)
            .collect()
    }

    fn tidy(&self, limit: u64) -> Result<()> {
        if !self.exists() {
            return Ok(());
        }
        for entry in fs::read_dir(&self.0)?.flatten() {
            if entry.file_name().to_string_lossy().starts_with(MAKING) {
                fs::remove_dir_all(entry.path())?; // left by a command that was stopped
            }
        }
        let old = |meta: &fs::Metadata| {
            let since = meta.modified().ok().and_then(|time| time.elapsed().ok());
            since.is_some_and(|since| since > FORGOTTEN)
        };
        for (id, meta) in list(&self.0.join(PARTS)) {
            if old(&meta) {
                fs::remove_file(self.0.join(PARTS).join(id.to_string()))?;
            }
        }
        let mut total = 0;
        for (meta, path) in self.spare().into_iter().rev() {
            total += meta.len();
            if total > limit {
                fs::remove_file(path)?;
            }
        }
        Ok(())
    }

    /// What is only here to save time, the oldest first.
    fn spare(&self) -> Vec<(fs::Metadata, PathBuf)> {
        let mut spare: Vec<_> = [SENT, FILES]
            .iter()
            .flat_map(|folder| {
                let folder = self.0.join(folder);
                list(&folder)
                    .into_iter()
                    .map(move |(id, meta)| (meta, folder.join(id.to_string())))
            })
            .collect();
        spare.sort_by_key(|(meta, _)| meta.modified().ok());
        spare
    }

    /// How many bytes can go without anything in `keep`.
    pub fn could_free(&self, keep: &HashSet<PathBuf>) -> u64 {
        let spare = self.spare().into_iter();
        let spare = spare.filter(|(_, path)| !keep.contains(path));
        spare.map(|(meta, _)| meta.len()).sum()
    }

    /// Free this many bytes as far as that is possible without anything in `keep`. Returns how many it were.
    pub fn make_room(&self, bytes: u64, keep: &HashSet<PathBuf>) -> Result<u64> {
        let mut freed = 0;
        for (meta, path) in self.spare() {
            if freed >= bytes {
                break;
            }
            if !keep.contains(&path) {
                fs::remove_file(path)?;
                freed += meta.len();
            }
        }
        Ok(freed)
    }
}

/// The files of a folder that are called by their contents.
fn list(folder: &Path) -> Vec<(Id, fs::Metadata)> {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    entries
        .filter_map(|entry| {
            Some((
                Id::read(entry.file_name().to_str()?)?,
                entry.metadata().ok()?,
            ))
        })
        .collect()
}
