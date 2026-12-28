//! Files of several gigabytes. Git keeps a card of 130 bytes for each, and the contents travel as pieces in boxes,
//! straight between this computer and the storage of the project. `docs/trunk/LARGE_FILES.md` in the website's
//! repository is the contract, and the crate `trunk-large` the format.
//!
//! The index holds the card, marked as left out of the folder on purpose, so that neither Git nor libgit2 looks at the
//! file. A record in `.git/trunk/large.json` remembers which contents the folder shows and since when, so a file that
//! did not change is never read again. Contents that are not on this computer are only in the cloud: the file is then
//! missing from the folder, and that is no change.
mod choosing;
mod cloud;
mod folder;
mod gather;
mod guard;
mod lanes;
mod moving;
mod older;
mod sharing;
mod store;
mod words;
mod zip;

use crate::{
    error::{Error, Kind, Result},
    place::{self, busy},
    project::{plain, Project},
    task::{Stage, Task},
    working_files::{in_the_way, is_missing, stamp},
    worktree::{bytes_of, name_a_few, path_of, remove_file, Edit, FileStatus},
};
pub use choosing::ONLY_IN_CLOUD;
use git2::{Index, IndexEntry, IndexTime, ObjectType, Oid, Tree};
use serde::{Deserialize, Serialize};
pub use sharing::{bring, get, offload, Away};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
pub use trunk_large::{Card, Id};
use trunk_large::{Plan, Press, LARGE};
pub use words::Grown;

pub(crate) use cloud::Cloud;
use folder::Seen;
pub(crate) use folder::{Hashed, Record};
pub(crate) use guard::is_ours;
pub use older::Converted;
pub(crate) use older::{IN_HISTORY, WHOLE};
pub(crate) use store::Store;
pub(crate) use zip::with_files;

/// The website reads and merges the light files of designs, so they stay in Git up to this size.
const LIGHT: u64 = 48 * 1024 * 1024;

/// Whether Git keeps a card for this file. Everybody has to decide in the same way, so there is no setting for it.
pub(crate) fn is_large(path: &Path, size: u64) -> bool {
    let light = || path.to_str().is_some_and(trunk_files::is_master) && size <= LIGHT;
    size >= LARGE && !light()
}

/// `812 B`, `14 KB`, `1.2 MB`, `3.2 GB`
pub fn size(bytes: u64) -> String {
    match bytes {
        0..1000 => format!("{bytes} B"),
        1000..1_000_000 => format!("{} KB", bytes / 1000),
        1_000_000..1_000_000_000 => format!("{:.1} MB", bytes as f64 / 1e6),
        _ => format!("{:.1} GB", bytes as f64 / 1e9),
    }
}

/// What a person reads when a large file cannot be handled.
fn problem(error: trunk_large::Error, path: Option<&Path>) -> Error {
    let name = path.map(|path| plain(&path.to_string_lossy()));
    match error {
        trunk_large::Error::Io(e) => match name {
            Some(name) if matches!(e.kind(), std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::ResourceBusy) => {
                format!("{name} cannot be read. It may be open in another program, or belong to another account. Close it and try again.").into()
            }
            Some(name) if is_missing(&e) => format!("{name} went away while it was read. Try again.").into(),
            _ => e.into(),
        },
        trunk_large::Error::Stopped => Error::new(Kind::Cancelled, "Stopped. Nothing was changed."),
        trunk_large::Error::Newer => format!("{} was saved by a newer Trunk. Update Trunk to open this file.", name.as_deref().unwrap_or("A large file")).into(),
        trunk_large::Error::Encrypted => format!("{} is encrypted, and this copy of Trunk does not have the key of the project.", name.as_deref().unwrap_or("A large file")).into(),
        trunk_large::Error::Damaged => format!("{} is damaged. Try again. If it happens again, tell Eng Academi.", name.as_deref().unwrap_or("A part of a large file")).into(),
    }
}

impl Project {
    /// The card that this object is. None for an ordinary file, and for every other object.
    pub(crate) fn card(&self, blob: Oid) -> Option<Card> {
        let odb = self.repo.odb().ok()?;
        let (size, kind) = odb.read_header(blob).ok()?;
        if kind != ObjectType::Blob || !Card::may_be(size as u64) {
            return None;
        }
        let object = odb.read(blob).ok()?;
        Card::read(object.data())
    }

    /// The card that a revision has at this path.
    pub(crate) fn card_in(&self, tree: &Tree, path: &Path) -> Option<Card> {
        let entry = tree.get_path(path).ok()?;
        let regular = entry.filemode() & 0o170000 == 0o100000;
        regular.then(|| self.card(entry.id())).flatten()
    }
}
