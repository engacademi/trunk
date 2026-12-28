//! Large files that were saved whole, by an older Trunk or by stock Git. They stay valid. One of more than 100 MB does not
//! travel inside a pack, and revisions that nobody else has yet can be made anew with its card.
use super::{
    folder::{entry, wait_out_second, Held, Shown},
    *,
};
use crate::project::{HEADS, SHARED};
use git2::{Commit, Diff, Repository, Sort};
use std::{collections::BTreeSet, fs::File, io};
use trunk_large::fill::{fill, Known, Place};

/// The most that a file may have to travel in the history, and the code of the error when one has more.
pub(crate) const WHOLE: usize = 100_000_000;
pub(crate) const IN_HISTORY: &str = "file_in_history";

/// What came of making revisions anew.
#[derive(Clone, Debug, Serialize)]
pub struct Converted {
    /// The revisions that were made anew, and the branches that lead to them.
    pub commits: usize,
    pub branches: Vec<String>,
    /// The files that have a card now, each named once, and their bytes in all versions.
    pub files: Vec<String>,
    pub bytes: u64,
}

impl Project {
    /// Say which file of a push is too large for the history, and what to do.
    pub(crate) fn too_large_for_history(&self, tips: &[Oid], known: &[Oid]) -> Result<Error> {
        let mut names = BTreeSet::new();
        for commit in self.not_shared(tips, known)? {
            for (path, _, size) in self.whole_files(&commit)? {
                if size > WHOLE as u64 {
                    names.insert(format!(
                        "{} ({})",
                        plain(&path.to_string_lossy()),
                        super::size(size)
                    ));
                }
            }
        }
        let names: Vec<String> = names.into_iter().collect();
        let was = if names.len() == 1 { "was" } else { "were" };
        Ok(Error::new(Kind::Failed, format!("{} {was} saved as a part of the history, and nothing of more than 100 MB travels there. trunk convert makes the revisions that you have not pushed anew, with every large file beside the history. Then push again.", name_a_few(&names))).with_code(IN_HISTORY))
    }

    /// The revisions that lead to these and that none of `known` has, oldest first.
    fn not_shared(&self, tips: &[Oid], known: &[Oid]) -> Result<Vec<Commit<'_>>> {
        let mut walk = self.repo.revwalk()?;
        walk.set_sorting(Sort::TOPOLOGICAL | Sort::REVERSE)?;
        let commit = |id: &Oid| {
            self.repo
                .find_object(*id, None)
                .and_then(|object| object.peel_to_commit())
        };
        for id in known {
            if let Ok(commit) = commit(id) {
                walk.hide(commit.id())?;
            }
        }
        for id in tips {
            walk.push(commit(id)?.id())?;
        }
        walk.map(|id| Ok(self.repo.find_commit(id?)?)).collect()
    }

    /// The files that a revision changed and that are whole although they are large: path, blob and size.
    fn whole_files(&self, commit: &Commit) -> Result<Vec<(PathBuf, Oid, u64)>> {
        let before = commit
            .parent(0)
            .ok()
            .map(|parent| parent.tree())
            .transpose()?;
        let after = commit.tree()?;
        self.whole_in(
            &self
                .repo
                .diff_tree_to_tree(before.as_ref(), Some(&after), None)?,
        )
    }

    fn whole_in(&self, diff: &Diff) -> Result<Vec<(PathBuf, Oid, u64)>> {
        let odb = self.repo.odb()?;
        let mut found = Vec::new();
        for delta in diff.deltas() {
            let file = delta.new_file();
            let regular = u32::from(file.mode()) & 0o170000 == 0o100000 && !file.id().is_zero();
            let Some(path) = file.path_bytes().map(path_of).filter(|_| regular) else {
                continue;
            };
            let (size, _) = odb.read_header(file.id())?;
            if is_large(&path, size as u64) {
                found.push((path, file.id(), size as u64));
            }
        }
        Ok(found)
    }

    /// Stock Git stages a new large file whole. The next revision gets its card all the same.
    pub(crate) fn card_staged(&self, task: &Task) -> Result<()> {
        let index = self.repo.index()?;
        let head = self.head()?.map(|commit| commit.tree()).transpose()?;
        let diff = self
            .repo
            .diff_tree_to_index(head.as_ref(), Some(&index), None)?;
        let whole = self.whole_in(&diff)?;
        if whole.is_empty() {
            return Ok(());
        }
        self.put_cards(&self.box_blobs(&whole, task)?)
    }

    /// Make every revision anew that the shared project does not have and that holds a large file whole. Git keeps a card for
    /// it instead, as in every new revision. The files in the folder stay as they are.
    pub fn convert_history(&self, task: &Task) -> Result<Converted> {
        let _lock = self.lock()?;
        self.not_merging()?;
        let shared: Vec<Oid> = self.names(SHARED)?.into_iter().map(|(_, id)| id).collect();
        let branches = self.names(HEADS)?;
        let tips: Vec<Oid> = branches.iter().map(|(_, id)| *id).collect();
        let commits = self.not_shared(&tips, &shared)?;
        let mut files: Vec<(PathBuf, Oid, u64)> = Vec::new();
        for commit in &commits {
            task.check()?;
            for file in self.whole_files(commit)? {
                if files.iter().all(|(_, blob, _)| *blob != file.1) {
                    files.push(file);
                }
            }
        }
        if files.is_empty() {
            return Err("There is nothing to convert. No revision that you have not pushed holds a large file whole.".into());
        }
        let cards = self.box_blobs(&files, task)?;
        let (mut made, mut trees) = (HashMap::new(), HashMap::new());
        for commit in &commits {
            let tree = self.with_cards(commit.tree_id(), &cards, &mut trees)?;
            let parents = commit.parent_ids().map(|id| *made.get(&id).unwrap_or(&id));
            let parents: Vec<Commit> = parents
                .map(|id| self.repo.find_commit(id))
                .collect::<Result<_, _>>()?;
            if tree == commit.tree_id() && parents.iter().map(Commit::id).eq(commit.parent_ids()) {
                continue;
            }
            let message = String::from_utf8_lossy(commit.message_raw_bytes());
            let new = self.repo.commit(
                None,
                &commit.author(),
                &commit.committer(),
                &message,
                &self.repo.find_tree(tree)?,
                &parents.iter().collect::<Vec<_>>(),
            )?;
            made.insert(commit.id(), new);
        }
        let mut converted = Converted {
            commits: made.len(),
            branches: Vec::new(),
            files: files
                .iter()
                .map(|(path, ..)| plain(&path.to_string_lossy()))
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect(),
            bytes: files.iter().map(|(_, _, size)| size).sum(),
        };
        // The index first: until the branches move, the old revisions are still there.
        self.put_cards(&cards)?;
        for (name, tip) in branches {
            if let Some(new) = made.get(&tip) {
                self.repo.reference(&name, *new, true, "trunk convert")?;
                converted.branches.push(name[HEADS.len()..].to_owned());
            }
        }
        Ok(converted)
    }

    /// Put these contents into boxes, one file at a time, and make a card for each.
    fn box_blobs(&self, files: &[(PathBuf, Oid, u64)], task: &Task) -> Result<HashMap<Oid, Card>> {
        let store = self.store();
        let index = self.repo.index()?;
        let total = files.iter().map(|(_, _, size)| size).sum();
        let (mut done, mut known, mut cards) = (0, Known::new(), HashMap::new());
        for (path, blob, size) in files {
            let making = store.making()?;
            let copy = making.path().join("contents");
            let full = self.root().join(path);
            // The file in the folder is the same one more often than not, and then nothing has to be unpacked.
            let staged = index.get_path(path, 0).filter(|entry| entry.id == *blob);
            let clean = |entry: &IndexEntry| {
                full.symlink_metadata().is_ok_and(|meta| {
                    let (seconds, nanoseconds) = stamp(&meta);
                    meta.is_file()
                        && meta.len() == *size
                        && (seconds as i32, nanoseconds)
                            == (entry.mtime.seconds(), entry.mtime.nanoseconds())
                })
            };
            let source = match staged.filter(clean).is_some() && !self.is_converted(path)? {
                true => full,
                false => {
                    unpack(&self.repo, *blob, &copy)?;
                    copy
                }
            };
            let report = |bytes: u64| {
                task.step(Stage::Saving, done + bytes, total);
                !task.is_cancelled()
            };
            let (filled, made) = fill(&[&source], making.path(), &known, &report)
                .map_err(|(_, e)| problem(e, Some(path)))?;
            store.keep(&made, making.path())?;
            let filled = filled.into_iter().next().expect("one file");
            store.keep_plan(&filled.plan, filled.at)?;
            for piece in &filled.plan.pieces {
                let place = Place {
                    in_box: filled.plan.boxes[piece.in_box as usize],
                    offset: piece.offset,
                    stored: piece.stored,
                };
                known.insert(piece.id, place);
            }
            cards.insert(*blob, filled.plan.card);
            done += size;
        }
        Ok(cards)
    }

    /// The same folder with cards in the place of these files.
    fn with_cards(
        &self,
        tree: Oid,
        cards: &HashMap<Oid, Card>,
        known: &mut HashMap<Oid, Oid>,
    ) -> Result<Oid> {
        if let Some(known) = known.get(&tree) {
            return Ok(*known);
        }
        let old = self.repo.find_tree(tree)?;
        let mut new = self.repo.treebuilder(Some(&old))?;
        for item in old.iter() {
            let changed = match item.kind() {
                Some(ObjectType::Tree) => self.with_cards(item.id(), cards, known)?,
                Some(ObjectType::Blob) if item.filemode() & 0o170000 == 0o100000 => {
                    match cards.get(&item.id()) {
                        // The same bytes under the name of a light design stay as they are.
                        Some(card) if is_large(&path_of(item.name_bytes()), card.size) => {
                            self.repo.blob(card.text().as_bytes())?
                        }
                        _ => continue,
                    }
                }
                _ => continue,
            };
            if changed != item.id() {
                new.insert(item.name_bytes(), changed, item.filemode())?;
            }
        }
        let new = new.write()?;
        known.insert(tree, new);
        Ok(new)
    }

    /// The index gets the cards too. Files that show as unchanged go on to do so.
    fn put_cards(&self, cards: &HashMap<Oid, Card>) -> Result<()> {
        let mut index = self.repo.index()?;
        let mut record = Record::clone(&self.large_record());
        let mut unchanged = Vec::new();
        let whole: Vec<IndexEntry> = index
            .iter()
            .filter(|entry| cards.contains_key(&entry.id) && entry.flags >> 12 & 3 == 0)
            .collect();
        for old in whole {
            let (path, card) = (path_of(&old.path), cards[&old.id]);
            if !is_large(&path, card.size) {
                continue;
            }
            let held = Held {
                card,
                mode: old.mode,
                blob: self.repo.blob(card.text().as_bytes())?,
            };
            let meta = self.root().join(&path).symlink_metadata().ok();
            let same = meta.as_ref().filter(|meta| {
                let (seconds, nanoseconds) = stamp(meta);
                (seconds as i32, nanoseconds, meta.len())
                    == (old.mtime.seconds(), old.mtime.nanoseconds(), card.size)
            });
            index.add(&entry(self.root(), &path, &held, same))?;
            let here = match (same, &meta) {
                (Some(meta), _) => Some(Seen::new(card.id, meta)),
                (None, meta) => meta.as_ref().map(Seen::unread),
            };
            unchanged.extend(same.cloned());
            record.show(
                &folder::key(&path),
                Shown {
                    card: Some(card),
                    here,
                    wanted: false,
                },
            );
        }
        wait_out_second(&unchanged);
        index.write()?;
        record.saw_index(self);
        self.save_record(&mut record)
    }
}

/// Write the contents of an object to a file. libgit2 reads one in parts only when it is not in a pack yet, and otherwise
/// needs the memory for all of it. The installed Git does better, when there is one.
fn unpack(repo: &Repository, blob: Oid, to: &Path) -> Result<()> {
    let odb = repo.odb()?;
    let mut file = File::create(to)?;
    if let Ok((mut reader, _, _)) = odb.reader(blob) {
        io::copy(&mut reader, &mut file)?;
        return Ok(());
    }
    let git = crate::git::git_command(repo.path())
        .args(["cat-file", "blob", &blob.to_string()])
        .stdout(file.try_clone()?)
        .status();
    if git.is_ok_and(|status| status.success()) {
        return Ok(());
    }
    file.set_len(0)?;
    io::Seek::rewind(&mut file)?;
    Ok(file.write_all(repo.find_blob(blob)?.content())?)
}
