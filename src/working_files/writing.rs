//! Writing the files that show designs, and following the index when it moves.
use super::*;

impl Project {
    /// Convert many designs at once: a clone or a switch may bring hundreds.
    fn convert(
        &self,
        ledger: &Ledger,
        designs: &[(String, String)],
        task: &Task,
        done: usize,
        total: usize,
    ) -> Result<Vec<Written>> {
        let masters = designs
            .iter()
            .map(|(_, blob)| self.master(blob))
            .collect::<Result<Vec<_>>>()?;
        let slots: Vec<Mutex<Written>> = designs.iter().map(|_| Mutex::default()).collect();
        let (next, ready) = (AtomicUsize::new(0), AtomicUsize::new(done));
        let work = || loop {
            let number = next.fetch_add(1, Ordering::Relaxed);
            let Some((master, _)) = designs.get(number) else {
                return;
            };
            // The library keeps a design that it cannot convert as it is and says why. It fails for no design's name.
            *slots[number].lock().unwrap() = library()
                .write(ledger.name(master), &masters[number], &ledger.choices)
                .unwrap_or_default();
            task.step(
                Stage::Writing,
                ready.fetch_add(1, Ordering::Relaxed) as u64 + 1,
                total as u64,
            );
        };
        let threads = std::thread::available_parallelism()
            .map_or(1, |n| n.get())
            .min(designs.len());
        std::thread::scope(|scope| {
            for _ in 1..threads {
                scope.spawn(work);
            }
            work();
        });
        Ok(slots
            .into_iter()
            .map(|slot| slot.into_inner().unwrap())
            .collect())
    }

    /// Write the files of these designs, each from the given master. Files of the version before give way when nobody
    /// edited them. `force` also replaces edited ones, when a person asked for that.
    pub(super) fn put(
        &self,
        ledger: &mut Ledger,
        index: &Index,
        designs: &[(String, String)],
        force: bool,
        task: &Task,
    ) -> Result<()> {
        if designs.is_empty() {
            return Ok(());
        }
        let mut owners = Owners::new();
        for (master, design) in &ledger.designs {
            owners.extend(
                design
                    .files
                    .iter()
                    .chain(&design.cloud)
                    .map(|f| (f.path.clone(), master.clone())),
            );
        }
        for (number, batch) in designs.chunks(BATCH).enumerate() {
            let written = self.convert(ledger, batch, task, number * BATCH, designs.len())?;
            for ((master, blob), written) in batch.iter().zip(written) {
                let old = ledger.designs.get(master).cloned().unwrap_or_default();
                let (name, written) =
                    self.free_name(ledger, index, &owners, master, blob, written, |n| {
                        format!(" {n}")
                    })?;
                let light = written.files.iter().all(|f| f.name == name);
                let bytes = self.master(blob)?;
                let mut design = Design {
                    index: old.index.clone(),
                    shows: blob.clone(),
                    cloud: old.cloud.clone(),
                    waits: ledger.waits(master, &bytes),
                    ..Design::default()
                };
                if light && !place::fits(Path::new(master)) {
                    let why = place::why_not(master.as_bytes());
                    task.note(format!(
                        "{} is not in this folder, {why}. It stays in the project.",
                        plain(master)
                    ));
                } else if light {
                    self.write_file(master, &bytes, false)?;
                } else {
                    for file in &written.files {
                        let path = join(master, &file.name);
                        if let Some(before) = old
                            .files
                            .iter()
                            .find(|f| f.path == path && f.copy && !force)
                        {
                            if self.look(ledger, before)? == Now::Edited {
                                self.keep_copy_aside(before, task)?;
                            }
                        }
                        design.files.push(self.write_file(
                            &path,
                            &file.bytes,
                            file.back == Back::Copy,
                        )?);
                        owners.insert(path, master.clone());
                    }
                    if name != own_name(master) {
                        ledger.names.insert(master.clone(), name);
                    }
                }
                if !design.waits {
                    written.notes.iter().for_each(|note| task.note(plain(note)));
                }
                for made in old.files.iter().filter(|f| {
                    design.files.iter().all(|new| new.path != f.path)
                        && !(light && f.path == *master)
                }) {
                    if made.copy && !force {
                        self.give_up(ledger, made, task)?;
                    } else {
                        remove_file(self.root(), Path::new(&made.path))?;
                    }
                }
                ledger.designs.insert(master.clone(), design);
                if ledger.leaves_out(master) {
                    self.clear_master(master, [&old.index, &old.shows, blob], force)?;
                }
            }
        }
        Ok(())
    }

    /// Remove a master that lies beside the files that show it, when it is a version Trunk knows.
    fn clear_master(&self, master: &str, known: [&str; 3], force: bool) -> Result<()> {
        match self.id_on_disk(master)? {
            Some(id) if force || known.contains(&id.as_str()) => {
                remove_file(self.root(), Path::new(master))
            }
            _ => Ok(()),
        }
    }

    /// The first name under which every file of the design is free. All of them change together, so that they still find
    /// each other.
    #[allow(clippy::too_many_arguments)]
    fn free_name(
        &self,
        ledger: &Ledger,
        index: &Index,
        owners: &Owners,
        master: &str,
        blob: &str,
        mut written: Written,
        mark: impl Fn(usize) -> String,
    ) -> Result<(String, Written)> {
        let mut name = ledger.name(master).to_owned();
        for number in 2.. {
            if !written
                .files
                .iter()
                .any(|file| self.is_taken(ledger, index, owners, master, file))
            {
                break;
            }
            name = renamed(own_name(master), &mark(number));
            written = library()
                .write(&name, &self.master(blob)?, &ledger.choices)
                .unwrap_or_default();
        }
        Ok((name, written))
    }

    /// Whether this name belongs to something else: another design, a tracked file, or a file that somebody put there.
    pub(super) fn is_taken(
        &self,
        ledger: &Ledger,
        index: &Index,
        owners: &Owners,
        master: &str,
        file: &WorkFile,
    ) -> bool {
        let path = join(master, &file.name);
        if path == master {
            return false;
        }
        if let Some(owner) = owners.get(&path) {
            return owner != master;
        }
        // `amp/top.v` also needs `amp` to be a folder, and not a file or a link to elsewhere.
        let folders = Path::new(&path)
            .ancestors()
            .skip(1)
            .filter(|f| f.as_os_str().len() > folder_of(master).len());
        let blocked = folders.into_iter().any(|f| {
            self.root()
                .join(f)
                .symlink_metadata()
                .is_ok_and(|m| !m.is_dir())
        });
        blocked
            || index.get_path(Path::new(&path), 0).is_some()
            || match self.root().join(&path).symlink_metadata() {
                // The same bytes: an earlier command was stopped before it could record what it wrote.
                Ok(meta) => {
                    !(meta.is_file()
                        && (ledger.kicad_projects.contains(&path)
                            || fs::read(self.root().join(&path))
                                .is_ok_and(|now| now == file.bytes)))
                }
                Err(_) => false,
            }
    }

    /// Bring the folder in step with the index: stock Git may have moved masters, a command may have been stopped, and
    /// the person may have chosen other types. Edited files stay as they are.
    pub(crate) fn catch_up(&self, task: &Task) -> Result<()> {
        self.follow_cards(task)?;
        if !self.converts() {
            return Ok(());
        }
        self.take_chosen_types(task)?;
        let mut index = self.repo.index()?;
        index.read(false)?;
        let mut ledger = Ledger::clone(&self.ledger());
        if self.follow_renames(&mut ledger, &mut index)? {
            self.save_ledger(&mut ledger)?;
            index.write()?;
        }
        let renew = ledger.converters != trunk_files::VERSION && !ledger.designs.is_empty();
        let (mut masters, mut open, mut mark) = (BTreeMap::new(), BTreeSet::new(), false);
        for entry in index.iter().filter(|e| is_regular(e.mode as i32)) {
            let Some(path) = String::from_utf8(entry.path).ok().filter(|p| is_master(p)) else {
                continue;
            };
            if self.is_shown_large(&path) {
                continue; // too large for the website, so it is a file like any other
            }
            if self.path_here(path.as_bytes()).is_none() {
                continue; // its folder cannot be on this computer
            }
            if entry.flags >> 12 & 3 == 0 {
                mark |= (entry.flags_extended & SKIP_WORKTREE != 0) != ledger.leaves_out(&path);
                masters.insert(path, entry.id.to_string());
            } else {
                open.insert(path); // both sides of a merge changed it, and a person decides
            }
        }
        let mut moved = Vec::new();
        for (master, blob) in &masters {
            let follows = match ledger.designs.get(master) {
                Some(design) if design.index == *blob && !renew => continue,
                // When the folder holds somebody's work, it is combined with the new version once they commit it.
                Some(design) => !self.holds_work(&ledger, master, design, blob)?,
                // Somebody changed the master by hand, or it was just added. It is recorded before it is replaced.
                None => self.id_on_disk(master)?.is_none_or(|id| id == *blob),
            };
            if follows {
                moved.push((master.clone(), blob.clone()));
            } else if ledger.leaves_out(master) {
                self.clear_master(master, [blob; 3], false)?;
            }
        }
        let left: Vec<String> = ledger
            .designs
            .iter()
            .filter(|(m, d)| !masters.contains_key(*m) && !open.contains(*m) && !d.index.is_empty())
            .map(|(m, _)| m.clone())
            .collect();
        if moved.is_empty() && left.is_empty() && !mark && !renew {
            return Ok(());
        }
        for master in left {
            let design = ledger.designs.remove(&master).expect("listed");
            let same =
                design.shows == design.index && self.changes(&ledger, &master, &design)?.is_empty();
            for made in &design.files {
                if same && !made.copy {
                    remove_file(self.root(), Path::new(&made.path))?;
                } else {
                    self.give_up(&ledger, made, task)?;
                }
            }
        }
        self.put(&mut ledger, &index, &moved, false, task)?;
        for (master, blob) in moved {
            ledger.designs.get_mut(&master).expect("just written").index = blob;
        }
        self.save_ledger(&mut ledger)?;
        self.mark(&ledger, &mut index)
    }

    /// The models that wait for the 3D converter and that nobody edited.
    pub(crate) fn waiting(&self) -> Result<Vec<(String, String)>> {
        let ledger = self.ledger();
        let mut waiting = Vec::new();
        for (master, design) in ledger.designs.iter().filter(|(_, d)| d.waits) {
            if design.shows == design.index
                && !self.holds_work(&ledger, master, design, &design.index)?
            {
                waiting.push((master.clone(), design.index.clone()));
            }
        }
        Ok(waiting)
    }

    /// Write these models again, now that the 3D converter is here, and tell which files came of it.
    pub(crate) fn write_waiting(&self, task: &Task) -> Result<Vec<String>> {
        let mut index = self.repo.index()?;
        let mut ledger = Ledger::clone(&self.ledger());
        let waiting = self.waiting()?;
        let mut files = Vec::new();
        for (number, few) in waiting.chunks(FEW).enumerate() {
            task.check()?;
            let part = task.part((number * FEW) as u64, waiting.len() as u64);
            self.put(&mut ledger, &index, few, false, &part)?;
            self.save_ledger(&mut ledger)?;
            let made = few
                .iter()
                .flat_map(|(master, _)| &ledger.designs[master].files);
            files.extend(made.map(|made| plain(&made.path)));
        }
        self.mark(&ledger, &mut index)?;
        Ok(files)
    }

    /// Tell Git which masters are left out of the folder.
    pub(super) fn mark(&self, ledger: &Ledger, index: &mut Index) -> Result<()> {
        let mut changed = Vec::new();
        for entry in index.iter().filter(|e| e.flags >> 12 & 3 == 0) {
            let Some(path) = std::str::from_utf8(&entry.path)
                .ok()
                .filter(|p| is_master(p) && !self.is_shown_large(p))
                .filter(|p| self.path_here(p.as_bytes()).is_some())
            else {
                continue;
            };
            let (flags, flags_extended) = match ledger.leaves_out(path) {
                true => (
                    entry.flags | ASSUME_VALID,
                    entry.flags_extended | SKIP_WORKTREE,
                ),
                false => (
                    entry.flags & !ASSUME_VALID,
                    entry.flags_extended & !SKIP_WORKTREE,
                ),
            };
            if flags_extended != entry.flags_extended {
                changed.push(IndexEntry {
                    flags,
                    flags_extended,
                    ..entry
                });
            }
        }
        if changed.is_empty() {
            return Ok(());
        }
        changed.iter().try_for_each(|entry| index.add(entry))?;
        Ok(index.write()?)
    }

    /// The masters among these files, with their entries in the index.
    fn masters_of(&self, paths: &[PathBuf], index: &Index) -> Vec<(PathBuf, IndexEntry)> {
        let is_ours = |path: &&PathBuf| {
            self.is_design(path) && !text_of(path).is_some_and(|name| self.is_shown_large(&name))
        };
        let entry = |path: &PathBuf| Some((path.clone(), index.get_path(path, 0)?));
        paths.iter().filter(is_ours).filter_map(entry).collect()
    }

    /// Git is about to combine files in the folder. It writes masters there too, but when it knows that one is left out,
    /// it takes what it wrote for somebody else's file and moves it aside. `catch_up` leaves them out again.
    pub(crate) fn let_masters_in(&self, paths: &[PathBuf]) -> Result<()> {
        let mut index = self.repo.index()?;
        index.read(false)?;
        for (_, entry) in self.masters_of(paths, &index) {
            index.add(&IndexEntry {
                flags: entry.flags & !ASSUME_VALID,
                flags_extended: entry.flags_extended & !SKIP_WORKTREE,
                ..entry
            })?;
        }
        Ok(index.write()?)
    }

    /// Git combined these files and staged none of them. The folder shows a design from its master in the index, so the
    /// masters go there, as they were when `from` was made.
    pub(crate) fn stage_masters(&self, paths: &[PathBuf], from: &Tree) -> Result<()> {
        let mut index = self.repo.index()?;
        index.read(false)?;
        for (path, _) in self.masters_of(paths, &index) {
            if from.get_path(&path).is_err() {
                index.remove_path(&path)?;
            } else if self.root().join(&path).is_file() {
                index.add_path(&path)?;
            }
        }
        Ok(index.write()?)
    }

    /// Called before a move writes anything. A master that no revision has is not overwritten, and files that Trunk
    /// made give way to ordinary ones of the same name. They come back under another name.
    pub(crate) fn make_room(
        &self,
        designs: &[PathBuf],
        ordinary: &[PathBuf],
        to: &Tree,
    ) -> Result<()> {
        if !self.converts() {
            return Ok(());
        }
        let (mut ledger, index) = (Ledger::clone(&self.ledger()), self.repo.index()?);
        let mut blocked = Vec::new();
        for path in designs.iter().filter(|p| index.get_path(p, 0).is_none()) {
            let (Some(master), Ok(coming)) = (text_of(path), to.get_path(path)) else {
                continue;
            };
            if !ledger.designs.contains_key(&master)
                && self
                    .id_on_disk(&master)?
                    .is_some_and(|id| id != coming.id().to_string())
            {
                blocked.push(plain(&master));
            }
        }
        if !blocked.is_empty() {
            return Err(in_the_way(blocked));
        }
        let coming: HashSet<&Path> = ordinary
            .iter()
            .filter(|p| to.get_path(p).is_ok())
            .map(PathBuf::as_path)
            .collect();
        let folders: HashSet<&Path> = coming.iter().flat_map(|p| p.ancestors().skip(1)).collect();
        let meets = |made: &Made| {
            folders.contains(Path::new(&made.path))
                || Path::new(&made.path)
                    .ancestors()
                    .any(|p| coming.contains(p))
        };
        let displaced: Vec<String> = ledger
            .designs
            .iter()
            .filter(|(_, d)| d.files.iter().any(meets))
            .map(|(m, _)| m.clone())
            .collect();
        if displaced.is_empty() {
            return Ok(());
        }
        for master in &displaced {
            let design = &ledger.designs[master];
            if design.shows != design.index || !self.changes(&ledger, master, design)?.is_empty() {
                let name = plain(&design.files[0].path);
                return Err(Error::conflict(format!("You changed {name}, and a file with the same name arrives. Save your changes with trunk commit -m TEXT, then try again."), vec![name]));
            }
        }
        for master in &displaced {
            let design = ledger.designs.remove(master).expect("listed");
            design
                .files
                .iter()
                .try_for_each(|made| remove_file(self.root(), Path::new(&made.path)))?;
        }
        self.save_ledger(&mut ledger)
    }

    /// Bring designs to the version of a revision, in the index and in the folder. None of them has local changes.
    pub(crate) fn move_designs(
        &self,
        masters: &[PathBuf],
        to: Option<&Commit>,
        task: &Task,
    ) -> Result<()> {
        if !masters.is_empty() {
            self.point_index(masters, to)?;
        }
        self.catch_up(task)
    }

    pub(crate) fn point_index(&self, masters: &[PathBuf], to: Option<&Commit>) -> Result<()> {
        let tree = to.map(|c| c.tree()).transpose()?;
        let mut index = self.repo.index()?;
        for master in masters {
            index.conflict_remove(master).ok();
            match tree.as_ref().and_then(|t| t.get_path(master).ok()) {
                Some(found) => index.add(&IndexEntry {
                    path: bytes_of(master),
                    mode: found.filemode() as u32,
                    ..entry("", found.id())
                })?,
                None => index.remove_path(master)?,
            }
        }
        index.write()?;
        Ok(())
    }
}
