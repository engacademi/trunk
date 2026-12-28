//! What happened to a large file, for people: how large it was and is, and how much of it is new.
use super::*;
use crate::{history::ChangedFile, worktree::lossy};
use git2::{Diff, DiffDelta};

/// A large file that a revision brings, changes or removes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Grown {
    #[serde(serialize_with = "lossy")]
    pub path: PathBuf,
    /// Its size on either side. None where it does not exist.
    pub before: Option<u64>,
    pub after: Option<u64>,
    /// How many bytes of it the version before did not have. None when that is not known on this computer.
    pub new: Option<u64>,
}

impl Grown {
    /// `3.2 GB before, 3.3 GB now, 45.1 MB of it new`
    pub fn words(&self) -> String {
        let new = self.new.map_or(String::new(), |new| match new {
            0 => ", nothing of it new".into(),
            new => format!(", {} of it new", size(new)),
        });
        match (self.before, self.after) {
            (Some(before), Some(after)) if size(before) == size(after) => {
                format!("{}{new}", size(after))
            }
            (Some(before), Some(after)) => {
                format!("{} before, {} now{new}", size(before), size(after))
            }
            (None, Some(after)) => size(after),
            (Some(before), None) => format!("{}, deleted", size(before)),
            (None, None) => String::new(),
        }
    }
}

impl Project {
    /// The large files of a comparison.
    pub(crate) fn grown(&self, diff: &Diff) -> Vec<Grown> {
        diff.deltas()
            .filter_map(|delta| self.grown_in(&delta))
            .collect()
    }

    /// None when neither side is large.
    pub(crate) fn grown_in(&self, delta: &DiffDelta) -> Option<Grown> {
        let (old, new) = (delta.old_file(), delta.new_file());
        let mut grown = self.grown_from(old.id(), new.id())?;
        grown.path = new.path_bytes().or(old.path_bytes()).map(path_of)?;
        Some(grown)
    }

    pub(crate) fn grown_from(&self, old: Oid, new: Oid) -> Option<Grown> {
        let cards = [old, new].map(|id| self.card(id).filter(|_| !id.is_zero()));
        if cards == [None, None] {
            return None;
        }
        let odb = self.repo.odb().ok()?;
        let length = |id: Oid, card: Option<Card>| match card {
            Some(card) => Some(card.size),
            None => odb.read_header(id).ok().map(|(size, _)| size as u64),
        };
        let store = self.store();
        let new_bytes = || {
            let [old, new] = [store.plan(cards[0]?)?.0, store.plan(cards[1]?)?.0];
            let known: HashSet<Id> = old.pieces.iter().map(|piece| piece.id).collect();
            let fresh = new.pieces.iter().filter(|piece| !known.contains(&piece.id));
            Some(fresh.map(|piece| u64::from(piece.length)).sum())
        };
        Some(Grown {
            path: PathBuf::new(),
            before: length(old, cards[0]),
            after: length(new, cards[1]),
            new: new_bytes(),
        })
    }

    /// The changes of large files that are staged, or not staged yet, a line for each file and one for its sizes.
    pub(crate) fn describe_large(&self, staged: bool) -> Result<String> {
        let mut text = String::new();
        let mut say = |grown: &Grown| {
            text.push_str(&format!(
                "{}\n  {}\n",
                plain(&grown.path.to_string_lossy()),
                grown.words()
            ));
        };
        if staged {
            let head = self.head()?.map(|commit| commit.tree()).transpose()?;
            let diff = self.repo.diff_tree_to_index(head.as_ref(), None, None)?;
            self.grown(&diff).iter().for_each(&mut say);
            return Ok(text);
        }
        let held = self.held(&self.repo.index()?)?;
        for file in self.with_large(Vec::new(), None)? {
            let after = self.root().join(&file.path).symlink_metadata();
            say(&Grown {
                before: held
                    .get(&folder::key(&file.path))
                    .map(|held| held.card.size),
                after: after.ok().map(|meta| meta.len()),
                path: file.path,
                new: None,
            });
        }
        Ok(text)
    }

    /// Lists show a large file as what it is, and not as the card that Git has.
    pub(crate) fn show_large(&self, files: &mut [ChangedFile]) {
        for file in files {
            let ids = [&file.old_oid, &file.new_oid]
                .map(|id| Oid::from_str(id).unwrap_or(Oid::ZERO_SHA1));
            let Some(grown) = self.grown_from(ids[0], ids[1]) else {
                continue;
            };
            file.old_size = grown.before.unwrap_or(0);
            file.new_size = grown.after.unwrap_or(0);
            (file.additions, file.deletions, file.binary, file.large) = (0, 0, true, true);
            file.changes = vec![grown.words()];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_said_as_people_say_them() {
        let words = |before, after, new| {
            let path = PathBuf::new();
            Grown {
                path,
                before,
                after,
                new,
            }
            .words()
        };
        assert_eq!(
            words(Some(3_200_000_000), Some(3_300_000_000), Some(45_100_000)),
            "3.2 GB before, 3.3 GB now, 45.1 MB of it new"
        );
        assert_eq!(
            words(Some(9_000_000), Some(9_000_100), Some(300_000)),
            "9.0 MB, 300 KB of it new"
        );
        assert_eq!(
            words(Some(9_000_000), Some(8_800_000), Some(0)),
            "9.0 MB before, 8.8 MB now, nothing of it new"
        );
        assert_eq!(words(None, Some(9_000_000), None), "9.0 MB");
        assert_eq!(words(Some(9_000_000), None, None), "9.0 MB, deleted");
        assert_eq!(size(999), "999 B");
        assert_eq!(size(12_345), "12 KB");
    }
}
