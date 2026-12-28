//! Moving large files into the folder and out of it, whole and checked. A file that leaves is kept for a while: the next
//! version, or the same one after another switch, has most of its pieces.
use super::{
    folder::{entry, key, marks, path_from, Held, Shown},
    *,
};

/// What a path of the folder gets: a large file, or None when Git has none there.
pub(crate) type Targets = BTreeMap<PathBuf, Option<Held>>;

impl Project {
    /// The paths among these that have a card on one side, with what `to` has there. They are taken out of `paths`, because
    /// libgit2 would write the cards.
    pub(crate) fn large_among(
        &self,
        paths: &mut Vec<PathBuf>,
        from: Option<&Tree>,
        to: Option<&Tree>,
    ) -> Targets {
        let mut targets = Targets::new();
        paths.retain(|path| {
            let coming = to.and_then(|tree| self.held_in(tree, path));
            let large =
                coming.is_some() || from.is_some_and(|tree| self.held_in(tree, path).is_some());
            if large {
                targets.insert(path.clone(), coming);
            }
            // An ordinary file that takes the place of a large one is libgit2's again.
            !large || (coming.is_none() && to.is_some_and(|tree| tree.get_path(path).is_ok()))
        });
        targets
    }

    pub(crate) fn held_in(&self, tree: &Tree, path: &Path) -> Option<Held> {
        let entry = tree.get_path(path).ok()?;
        let mode = entry.filemode() as u32;
        let card = (mode & 0o170000 == 0o100000)
            .then(|| self.card(entry.id()))
            .flatten()?;
        Some(Held {
            card,
            mode,
            blob: entry.id(),
        })
    }

    /// Refuse a move that would write over a file that no revision has. Called before anything moves.
    pub(crate) fn large_in_the_way(&self, targets: &Targets) -> Result<()> {
        if targets.is_empty() {
            return Ok(());
        }
        let (record, index) = (self.large_record(), self.repo.index()?);
        let mut blocked = Vec::new();
        for (path, held) in targets {
            let Some(held) = held else { continue };
            place::may_write(self.root(), path)?;
            if index.get_path(path, 0).is_some() || index.get_path(path, 2).is_some() {
                continue; // whoever moves has made sure that no tracked file is changed
            }
            let full = self.root().join(path);
            let Ok(meta) = full.symlink_metadata() else {
                continue;
            };
            let same = meta.is_file()
                && meta.len() == held.card.size
                && self
                    .identify(path, &record)?
                    .is_some_and(|seen| seen.id == held.card.id);
            if !same {
                blocked.push(plain(&path.to_string_lossy()));
            }
        }
        match blocked.is_empty() {
            true => Ok(()),
            false => Err(in_the_way(blocked)),
        }
    }

    /// Take out of the folder what these replace, and what the new revision does not have. `from` is the revision that the
    /// folder shows. An edit of a large file stays where it is.
    pub(crate) fn clear_large(&self, targets: &Targets, from: Option<&Tree>) -> Result<()> {
        if targets.is_empty() {
            return Ok(());
        }
        let mut record = Record::clone(&self.large_record());
        for (path, held) in targets {
            let ordinary =
                |tree: &Tree| tree.get_path(path).is_ok() && self.held_in(tree, path).is_none();
            if from.is_some_and(ordinary) {
                remove_file(self.root(), path)?;
            } else {
                self.set_aside_large(&mut record, path, held.map(|held| held.card))?;
            }
        }
        self.save_record(&mut record)
    }

    /// The large files among the paths of a move that was interrupted, or of a merge that is taken back. The others stay in
    /// `paths`.
    pub(crate) fn large_to_settle(&self, paths: &mut Vec<PathBuf>, to: Option<&Tree>) -> Targets {
        let record = self.large_record();
        let shown: HashSet<PathBuf> = record.cards().map(|path| path_from(path)).collect();
        let mut targets = Targets::new();
        paths.retain(|path| {
            let coming = to.and_then(|tree| self.held_in(tree, path));
            if coming.is_some() || shown.contains(path) {
                targets.insert(path.clone(), coming);
            }
            coming.is_none()
        });
        targets
    }

    /// Clear the places of large files, whatever is there. An edit was kept elsewhere before.
    pub(crate) fn settle_large(&self, targets: &Targets) -> Result<()> {
        if targets.is_empty() {
            return Ok(());
        }
        let mut record = Record::clone(&self.large_record());
        for (path, held) in targets {
            if !self.set_aside_large(&mut record, path, held.map(|held| held.card))? {
                remove_file(self.root(), path)?;
            }
        }
        self.save_record(&mut record)
    }

    /// Whether a file at a path where one of these revisions has a card is one of their versions. None when none has one.
    pub(crate) fn is_known_large(&self, path: &Path, trees: &[Tree]) -> Result<Option<bool>> {
        let cards: Vec<Card> = trees
            .iter()
            .filter_map(|tree| self.card_in(tree, path))
            .collect();
        let full = self.root().join(path);
        let meta = full.symlink_metadata()?;
        if cards.is_empty() {
            return Ok(None);
        }
        if self.card_on_disk(path, &meta).is_some() {
            return Ok(Some(true));
        }
        let ordinary = |tree: &Tree| {
            let blob = tree.get_path(path).ok()?.id();
            self.repo
                .odb()
                .ok()?
                .read_header(blob)
                .ok()
                .map(|(size, _)| size as u64)
        };
        if meta.len() < LARGE || trees.iter().any(|tree| ordinary(tree) == Some(meta.len())) {
            return Ok(None); // on one side it is an ordinary file
        }
        if cards.iter().all(|card| card.size != meta.len()) {
            return Ok(Some(false));
        }
        let seen = self.identify(path, &self.large_record())?;
        Ok(Some(seen.is_some_and(|seen| {
            cards.iter().any(|card| card.id == seen.id)
        })))
    }

    /// Returns false when the folder has something at this path that Trunk may not take away.
    fn set_aside_large(
        &self,
        record: &mut Record,
        path: &Path,
        coming: Option<Card>,
    ) -> Result<bool> {
        let full = self.root().join(path);
        let meta = match full.symlink_metadata() {
            Ok(meta) if meta.is_file() => meta,
            Ok(_) => return Ok(false),
            Err(e) if is_missing(&e) => return Ok(true),
            Err(e) => return Err(e.into()),
        };
        if self.card_on_disk(path, &meta).is_some() {
            remove_file(self.root(), path)?; // stock Git wrote the card
            return Ok(true);
        }
        let shown = record.shown(&key(path)).copied().unwrap_or_default();
        // A size that no version has is an edit, and nobody has to read the file to know that.
        let sizes = [shown.card, coming].map(|card| card.map(|card| card.size));
        if !sizes.contains(&Some(meta.len())) {
            return Ok(false);
        }
        let Some(seen) = self.identify(path, record)? else {
            return Ok(true);
        };
        if Some(seen.id) == coming.map(|card| card.id) {
            return Ok(true); // it is there already
        }
        if Some(seen.id) != shown.card.map(|card| card.id) {
            return Ok(false);
        }
        let kept = self.store().file_to_be(seen.id)?;
        match place::take(self.root(), path, &kept)? {
            Ok(()) => record.set_aside(seen, &self.store()),
            // Another disk, as with a linked worktree. The contents are in boxes or in the cloud.
            Err(e) if e.kind() == std::io::ErrorKind::CrossesDevices => {}
            Err(e) => return Err(busy(path, e)),
        }
        remove_file(self.root(), path)?; // and the folders that it leaves empty
        Ok(true)
    }

    /// Point the index at these cards and put the files in their places, as far as their contents are on this computer.
    /// The others are missing until somebody brings them from the cloud.
    pub(crate) fn fill_large(&self, targets: &Targets, task: &Task) -> Result<()> {
        if targets.is_empty() {
            return Ok(());
        }
        let mut index = self.repo.index()?;
        index.read(false)?;
        let mut record = Record::clone(&self.large_record());
        self.fill(&mut index, &mut record, targets, task)?;
        index.write()?;
        record.saw_index(self);
        self.save_record(&mut record)
    }

    fn fill(
        &self,
        index: &mut Index,
        record: &mut Record,
        targets: &Targets,
        task: &Task,
    ) -> Result<()> {
        for (path, held) in targets {
            if index.get_path(path, 0).is_none() {
                index.conflict_remove(path).ok();
            }
            if held.is_none() {
                let ordinary = index
                    .get_path(path, 0)
                    .is_some_and(|entry| self.card(entry.id).is_none());
                if !ordinary {
                    index.remove_path(path)?;
                }
                record.forget(&key(path));
            }
        }
        let coming: Vec<(&PathBuf, Held)> = targets
            .iter()
            .filter_map(|(path, held)| Some((path, (*held)?)))
            .collect();
        let mut left: HashMap<Id, usize> = HashMap::new();
        let mut missing = Vec::new();
        for (path, held) in &coming {
            let there = self.set_aside_large(record, path, Some(held.card))?;
            let same = there && self.root().join(path).symlink_metadata().is_ok();
            if there && !same {
                *left.entry(held.card.id).or_default() += 1;
                missing.push(held.card);
            }
        }
        self.gather_here(record, &missing, task)?;
        if !coming.is_empty() {
            self.guard();
        }
        for (done, (path, held)) in coming.iter().enumerate() {
            let full = self.root().join(path);
            let (mut here, mut wanted) = (None, false);
            if let Ok(meta) = full.symlink_metadata() {
                // The right contents, or an edit that stays. One of another size does not have to be read.
                here = match meta.is_file() && meta.len() != held.card.size {
                    true => Some(Seen::unread(&meta)),
                    false => self.identify(path, record)?,
                };
            } else if let Some(file) = self.whole(record, held.card)? {
                let more = left.get_mut(&held.card.id).expect("counted");
                *more -= 1;
                self.put_in_place(&file, path, held, *more > 0)?;
                here = Some(Seen::new(held.card.id, &full.symlink_metadata()?));
            } else {
                // Somebody who left a file in the cloud wants its next version there too.
                wanted = match record.shown(&key(path)) {
                    Some(before) => before.here.is_some() || before.wanted,
                    None => !self.leaves_large_in_cloud(),
                };
            }
            let right = here.filter(|seen| seen.id == held.card.id);
            let meta = full.symlink_metadata().ok();
            let meta = meta.filter(|meta| right.is_some_and(|seen| seen.is(meta, record)));
            index.add(&entry(self.root(), path, held, meta.as_ref()))?;
            let shown = Shown {
                card: Some(held.card),
                here,
                wanted,
            };
            record.show(&key(path), shown);
            task.step(Stage::Writing, done as u64 + 1, coming.len() as u64);
        }
        Ok(())
    }

    /// Move a whole file to its place in the folder. Programs never see half of it.
    pub(super) fn put_in_place(
        &self,
        file: &Path,
        path: &Path,
        held: &Held,
        needed_again: bool,
    ) -> Result<()> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let before = file.metadata()?.permissions().mode() & 0o777;
            let mode = match held.mode & 0o111 {
                0 => before & !0o111,
                _ => before | (before & 0o444) >> 2, // whoever may read it may run it
            };
            if mode != before {
                fs::set_permissions(file, fs::Permissions::from_mode(mode))?;
            }
        }
        #[cfg(not(unix))]
        let _ = held; // only Unix knows which files are programs from their mode
        let moved = match needed_again {
            true => Err(std::io::ErrorKind::CrossesDevices.into()),
            false => place::bring(self.root(), path, file)?,
        };
        match moved {
            Err(e) if e.kind() == std::io::ErrorKind::CrossesDevices => {
                let whole = fs::File::open(file)?;
                let rights = whole.metadata()?.permissions();
                let mut whole = std::io::BufReader::with_capacity(1 << 20, whole);
                let copy = |new: &mut fs::File| {
                    std::io::copy(&mut whole, new)?;
                    new.set_permissions(rights)
                };
                place::write_with(self.root(), path, copy).map(|_| ())
            }
            moved => moved.map_err(|e| busy(path, e)),
        }
    }

    /// Bring the folder in step with the index when stock Git, or a command that was stopped, has moved cards.
    pub(crate) fn follow_cards(&self, task: &Task) -> Result<()> {
        if self.large_record().is_in_step(self) {
            return Ok(());
        }
        let mut index = self.repo.index()?;
        index.read(false)?;
        let held = self.held(&index)?;
        let record = self.large_record();
        let mut targets = Targets::new();
        for (path, held) in &held {
            if record
                .shown(path)
                .is_none_or(|shown| shown.card != Some(held.card))
            {
                targets.insert(path_from(path), Some(*held));
            }
        }
        // Without a card any more, unless both sides of a merge changed it and a person decides. Git removes a file from the
        // folder when it moves to a revision without it. One that is still there was only taken out of the index.
        let (mut ordinary, mut gone) = (Vec::new(), Vec::new());
        for name in record.cards().filter(|path| !held.contains_key(*path)) {
            let path = path_from(name);
            if index.get_path(&path, 0).is_some() {
                ordinary.push(path);
            } else if index.get_path(&path, 2).is_none() && index.get_path(&path, 3).is_none() {
                gone.push(name.clone());
            }
        }
        targets.extend(ordinary.iter().map(|path| (path.clone(), None)));
        let mut record = Record::clone(&record);
        for name in &gone {
            record.forget(name);
        }
        if self.mark_large(&mut index, &held, &targets, &record)? {
            index.write()?;
        }
        if targets.is_empty() {
            record.saw_index(self);
            return self.save_record(&mut record);
        }
        self.save_record(&mut record)?;
        self.clear_large(&targets, None)?;
        record = Record::clone(&self.large_record());
        // Stock Git leaves the marks where an ordinary file takes the place of a large one, and does not write it.
        for path in &ordinary {
            let entry = index.get_path(path, 0).expect("just seen");
            index.add(&IndexEntry {
                flags: 0,
                flags_extended: 0,
                file_size: 0,
                ..entry
            })?;
        }
        self.fill(&mut index, &mut record, &targets, task)?;
        index.write()?;
        if !ordinary.is_empty() {
            let mut options = git2::build::CheckoutBuilder::new();
            crate::worktree::only(options.safe().recreate_missing(true), &ordinary)?;
            self.repo.checkout_index(None, Some(&mut options))?;
        }
        record.saw_index(self);
        self.save_record(&mut record)
    }

    /// Write the cards of these large files in their places, where stock Git would have them. Some of its commands compare and
    /// combine files, and cannot do that with contents they do not know. Those wait in the store, and `follow_cards` brings
    /// them back. A file with edits stays, so Git does not write over it.
    pub(crate) fn show_cards(&self, paths: &[PathBuf]) -> Result<()> {
        let mut index = self.repo.index()?;
        let held = self.held(&index)?;
        let mut before = Record::clone(&self.large_record());
        let mut shown: BTreeMap<&PathBuf, Held> = BTreeMap::new();
        for path in paths {
            let Some(held) = held.get(&key(path)) else {
                continue;
            };
            let here = self.identify(path, &before)?;
            if here.is_none_or(|seen| seen.id == held.card.id) {
                place::may_write(self.root(), path)?;
                shown.insert(path, *held);
            }
        }
        if shown.is_empty() {
            return Ok(());
        }
        // From here on the next command puts the files back, also when this one is stopped.
        let mut record = before.clone();
        shown.keys().for_each(|path| record.forget(&key(path)));
        record.is_behind();
        self.save_record(&mut record)?;
        for (path, held) in shown {
            self.set_aside_large(&mut before, path, None)?;
            let written = place::write_with(self.root(), path, |file| {
                file.write_all(held.card.text().as_bytes())?;
                #[cfg(unix)]
                if held.mode & 0o111 != 0 {
                    use std::os::unix::fs::PermissionsExt;
                    file.set_permissions(fs::Permissions::from_mode(0o755))?;
                }
                Ok(())
            })?;
            index.add(&IndexEntry {
                flags: 0,
                flags_extended: 0,
                ..entry(self.root(), path, &held, Some(&written))
            })?;
        }
        index.write()?;
        record.keeps_aside(before);
        self.save_record(&mut record)
    }

    /// Some commands of stock Git make entries of the index anew, without the marks. And it sets the size of a file to zero
    /// that it does not trust to be unchanged. Returns whether anything had to be put right.
    fn mark_large(
        &self,
        index: &mut Index,
        held: &BTreeMap<String, Held>,
        moving: &Targets,
        record: &Record,
    ) -> Result<bool> {
        let mut marked = false;
        for (name, held) in held {
            let path = path_from(name);
            let Some(now) = index.get_path(&path, 0) else {
                continue;
            };
            let here = record.shown(name).and_then(|shown| shown.here);
            let here = here.filter(|seen| seen.id == held.card.id);
            // The entry must never tell the time of an edit, or Git would write over it.
            let meta = self.root().join(&path).symlink_metadata().ok();
            let meta = meta.filter(|meta| here.is_some_and(|seen| seen.is(meta, record)));
            let right = entry(self.root(), &path, held, meta.as_ref());
            let doubted = now.file_size == 0 && right.file_size != 0;
            if (doubted || marks(&now) != marks(&right)) && !moving.contains_key(&path) {
                index.add(&right)?;
                marked = true;
            }
        }
        Ok(marked)
    }

    /// Put large files that are missing from the folder into it, as far as their contents are on this computer.
    pub(super) fn put_back(&self, paths: &[PathBuf], task: &Task) -> Result<()> {
        let index = self.repo.index()?;
        let held = self.held(&index)?;
        let targets = paths
            .iter()
            .filter_map(|path| Some((path.clone(), Some(*held.get(&key(path))?))));
        self.fill_large(&targets.collect(), task)
    }

    /// Take these files out of the folder. Nobody changed them, and the project has them.
    pub(super) fn leave_in_cloud(&self, files: Vec<(PathBuf, Held)>) -> Result<Vec<Away>> {
        let mut index = self.repo.index()?;
        let mut record = Record::clone(&self.large_record());
        let mut gone = Vec::new();
        for (path, held) in files {
            let known = self.identify(&path, &record)?;
            if known.is_none_or(|seen| seen.id != held.card.id) {
                continue; // changed in this moment
            }
            place::remove_only(self.root(), &path)?;
            self.store().forget(held.card)?;
            index.add(&entry(self.root(), &path, &held, None))?;
            let shown = Shown {
                card: Some(held.card),
                here: None,
                wanted: false,
            };
            record.show(&key(&path), shown);
            gone.push(Away {
                path,
                size: held.card.size,
                wanted: false,
            });
        }
        index.write()?;
        record.saw_index(self);
        self.save_record(&mut record)?;
        Ok(gone)
    }
}
