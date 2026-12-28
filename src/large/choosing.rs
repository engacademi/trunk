//! Large files that a person puts back, and large files that both sides of a merge changed. Nobody can combine two
//! versions of one, so somebody chooses, or keeps both.
use super::{
    folder::{key, path_from, Held, Shown},
    moving::Targets,
    *,
};
use crate::working_files::Take;
use git2::build::CheckoutBuilder;

/// The code of the error for contents that would have to come from the cloud first. `large::bring` gets them.
pub const ONLY_IN_CLOUD: &str = "only_in_cloud";

impl Project {
    /// The large files that `tree`, or the index without one, has at these paths. An empty path is the whole project.
    pub(super) fn held_at(
        &self,
        tree: Option<&Tree>,
        paths: &[PathBuf],
    ) -> Result<BTreeMap<PathBuf, Held>> {
        let within = |path: &Path| paths.iter().any(|p| path.starts_with(p));
        let Some(tree) = tree else {
            let held = self.held(&self.repo.index()?)?.into_iter();
            return Ok(held
                .map(|(path, held)| (path_from(&path), held))
                .filter(|(path, _)| within(path))
                .collect());
        };
        let everything = crate::cloud::paths(self, None, Some(tree))?;
        let some = everything.into_iter().filter(|path| within(path));
        Ok(some
            .filter_map(|path| Some((path.clone(), self.held_in(tree, &path)?)))
            .collect())
    }

    /// Put large files back as they were staged, or as they are in `tree`. This discards edits. When the contents of one
    /// are only in the cloud, nothing changes. Returns the paths that are done.
    pub(crate) fn restore_large(
        &self,
        tree: Option<&Tree>,
        paths: &[PathBuf],
        task: &Task,
    ) -> Result<Vec<PathBuf>> {
        let staged = self.held_at(None, paths)?;
        let coming = match tree {
            Some(_) => self.held_at(tree, paths)?,
            None => staged.clone(),
        };
        if staged.is_empty() && coming.is_empty() {
            return Ok(Vec::new());
        }
        let mut record = Record::clone(&self.large_record());
        let mut wanted = Vec::new();
        for (path, held) in &coming {
            place::may_write(self.root(), path)?;
            // Somebody who asks for a file does not take its time and size for an answer.
            let full = self.root().join(path);
            let same = full
                .symlink_metadata()
                .is_ok_and(|meta| meta.is_file() && meta.len() == held.card.size)
                && gather::hash(&full)? == held.card.id;
            if !same {
                wanted.push((path, held));
            }
        }
        let cards: Vec<Card> = wanted.iter().map(|(_, held)| held.card).collect();
        self.gather_here(&record, &cards, task)?;
        let mut files = HashMap::new();
        let mut away = Vec::new();
        for (path, held) in &wanted {
            match self.whole(&record, held.card)? {
                Some(file) => drop(files.insert(held.card.id, file)),
                None => away.push(plain(&path.to_string_lossy())),
            }
        }
        if !away.is_empty() {
            return Err(only_in_cloud(&away));
        }
        for (number, (path, held)) in wanted.iter().enumerate() {
            let full = self.root().join(path);
            if full.symlink_metadata().is_ok() {
                place::remove_only(self.root(), path)?;
            }
            let again = wanted[number + 1..]
                .iter()
                .any(|(_, other)| other.card == held.card);
            self.put_in_place(&files[&held.card.id], path, held, again)?;
            let shown = Shown {
                card: staged.get(*path).map(|held| held.card),
                here: Some(Seen::new(held.card.id, &full.symlink_metadata()?)),
                wanted: false,
            };
            record.show(&key(path), shown);
        }
        // What the revision does not have goes away, or gives way to an ordinary file that libgit2 writes.
        for path in staged.keys().filter(|path| !coming.contains_key(*path)) {
            remove_file(self.root(), path)?;
            let mut shown = record.shown(&key(path)).copied().unwrap_or_default();
            // It is missing because somebody wants that, and not because it is only in the cloud.
            shown.here = shown.here.or(shown.card.map(Seen::before));
            record.show(&key(path), shown);
        }
        self.save_record(&mut record)?;
        let ordinary = |path: &&PathBuf| {
            tree.is_some_and(|tree| !coming.contains_key(*path) && tree.get_path(path).is_ok())
        };
        let done = staged
            .keys()
            .chain(coming.keys())
            .filter(|path| !ordinary(path));
        Ok(done.cloned().collect())
    }

    /// Where the contents of a large file are on this computer, whole and checked.
    pub(crate) fn contents_of(&self, path: &Path, card: Card) -> Result<PathBuf> {
        let record = self.large_record();
        if let Some((file, _)) = record
            .known(self.root())
            .into_iter()
            .find(|(_, id)| *id == card.id)
        {
            return Ok(file);
        }
        self.gather_here(&record, &[card], &Task::quiet())?;
        let file = self.whole(&record, card)?;
        file.ok_or_else(|| only_in_cloud(&[plain(&path.to_string_lossy())]))
    }

    /// The large files of a revision, each contents once, with the first name it has there.
    pub(crate) fn large_at(&self, tree: &Tree) -> Result<Vec<(String, Card)>> {
        let mut seen = std::collections::HashSet::new();
        let held = self.held_at(Some(tree), &[PathBuf::new()])?.into_iter();
        let once = held.filter(|(_, held)| seen.insert(held.card.id));
        Ok(once
            .map(|(path, held)| (plain(&path.to_string_lossy()), held.card))
            .collect())
    }

    /// Where the contents of every large file of a revision are on this computer, by path.
    pub(crate) fn large_files_of(
        &self,
        tree: &Tree,
        task: &Task,
    ) -> Result<HashMap<Vec<u8>, PathBuf>> {
        let held = self.held_at(Some(tree), &[PathBuf::new()])?;
        if held.is_empty() {
            return Ok(HashMap::new());
        }
        let record = self.large_record();
        let here: HashMap<Id, PathBuf> = record
            .known(self.root())
            .into_iter()
            .map(|(path, id)| (id, path))
            .collect();
        let missing = held
            .values()
            .map(|held| held.card)
            .filter(|card| !here.contains_key(&card.id));
        self.gather_here(&record, &missing.collect::<Vec<_>>(), task)?;
        let (mut files, mut away) = (HashMap::new(), Vec::new());
        for (path, held) in held {
            let file = match here.get(&held.card.id) {
                Some(file) => Some(file.clone()),
                None => self.whole(&record, held.card)?,
            };
            match file {
                Some(file) => drop(files.insert(bytes_of(&path), file)),
                None => away.push(plain(&path.to_string_lossy())),
            }
        }
        match away.is_empty() {
            true => Ok(files),
            false => Err(only_in_cloud(&away)),
        }
    }

    /// The card that a file of the folder would get.
    pub(crate) fn card_here(&self, path: &Path) -> Result<Option<Vec<u8>>> {
        let seen = self.identify(path, &self.large_record())?;
        self.remember_hashed()?;
        Ok(seen.map(|seen| {
            Card {
                id: seen.id,
                size: seen.size,
            }
            .text()
            .into_bytes()
        }))
    }

    /// The files of an unfinished merge, or of one that is being tried, that a person has to choose because they are large.
    pub(crate) fn open_large(&self, index: &Index) -> Result<Vec<PathBuf>> {
        let mut open = Vec::new();
        if !index.has_conflicts() {
            return Ok(open);
        }
        for conflict in index.conflicts()? {
            let conflict = conflict?;
            let sides: Vec<IndexEntry> = [conflict.our, conflict.their, conflict.ancestor]
                .into_iter()
                .flatten()
                .collect();
            if sides.iter().any(|side| self.card(side.id).is_some()) {
                open.push(path_of(&sides[0].path));
            }
        }
        Ok(open)
    }

    /// Settle large files of an unfinished merge. Returns the paths that were not large.
    pub(crate) fn resolve_large(
        &self,
        paths: &[PathBuf],
        take: Take,
        task: &Task,
    ) -> Result<Vec<PathBuf>> {
        let mut index = self.repo.index()?;
        let open = self.open_large(&index)?;
        let mut rest = Vec::new();
        for path in paths {
            if !open.contains(path) {
                rest.push(path.clone());
                continue;
            }
            let name = plain(&path.to_string_lossy());
            let [mine, theirs] = [2, 3].map(|stage| {
                index
                    .get_path(path, stage)
                    .map(|entry| IndexEntry { flags: 0, ..entry })
            });
            if take == Take::Both && (mine.is_none() || theirs.is_none()) {
                return Err(Error::usage(format!(
                    "Only one side still has {name}. Choose it with --mine or --cloud."
                )));
            }
            index.conflict_remove(path)?;
            let chosen = if take == Take::Cloud { &theirs } else { &mine };
            match chosen {
                Some(entry) => index.add(entry)?,
                None => index.remove_path(path)?,
            }
            if take == Take::Cloud {
                self.take_theirs(&mut index, path, theirs.is_some())?;
            } else {
                self.take_mine(&mut index, path, mine.is_some(), take, task)?;
            }
            if let (Take::Both, Some(theirs)) = (take, theirs) {
                index.add(&IndexEntry {
                    path: bytes_of(&self.beside(&index, path)),
                    ..theirs
                })?;
            }
            index.write()?;
            self.catch_up(task)?;
            index.read(true)?;
        }
        Ok(rest)
    }

    /// The other side's version takes the place of what is in the folder.
    fn take_theirs(&self, index: &mut Index, path: &PathBuf, exists: bool) -> Result<()> {
        let held = self.held(index)?.get(&key(path)).copied();
        self.settle_large(&Targets::from([(path.clone(), held)]))?;
        index.write()?;
        if held.is_none() && exists {
            let mut options = CheckoutBuilder::new();
            crate::worktree::only(options.force(), [path])?;
            self.repo.checkout_index(None, Some(&mut options))?;
        }
        Ok(())
    }

    /// The file in the folder is mine, with whatever I changed in it since.
    fn take_mine(
        &self,
        index: &mut Index,
        path: &PathBuf,
        exists: bool,
        take: Take,
        task: &Task,
    ) -> Result<()> {
        index.write()?;
        let here = self.root().join(path).symlink_metadata().is_ok();
        if here && self.is_large_now(path) {
            let boxed = self.box_large(index, std::slice::from_ref(path), task)?;
            return self.stage_large(index, boxed, &[]);
        }
        if here {
            index.add_path(path)?;
            return Ok(index.write()?);
        }
        let left_in_cloud = self.away()?.iter().any(|away| away.path == *path);
        if exists && take == Take::AsItIs && !left_in_cloud {
            index.remove_path(path)?; // whoever deleted it wants it gone
            index.write()?;
        }
        Ok(())
    }
}

pub(super) fn only_in_cloud(names: &[String]) -> Error {
    let words = match names {
        [name] => format!("The contents of {name} in that version are only in the cloud."),
        names => format!(
            "The contents of {} in that version are only in the cloud.",
            name_a_few(names)
        ),
    };
    Error::new(
        Kind::NotFound,
        format!(
            "{words} Connect to the internet and sign in, then try again. Nothing was changed."
        ),
    )
    .with_code(ONLY_IN_CLOUD)
}
