//! Taking over what people did in other programs.
use super::*;

impl Project {
    pub(super) fn read_back(
        &self,
        ledger: &Ledger,
        master: &str,
        design: &Design,
        new: &[PathBuf],
        accept: bool,
    ) -> Result<Read> {
        let name = ledger.name(master);
        let mut read = Read::default();
        let mut edited = Vec::new();
        for made in design.files.iter().filter(|f| !f.copy) {
            let file = beside(master, &made.path)
                .expect("lies beside its master")
                .to_owned();
            let now = self.read_file(&made.path)?;
            edited.push((
                file,
                now.map(|(bytes, made)| {
                    read.seen.insert(made.path.clone(), made);
                    bytes
                }),
            ));
        }
        for path in new.iter().filter_map(|p| text_of(p)) {
            if let Some(file) = beside(master, &path).filter(|file| belongs(name, file)) {
                if let Some((bytes, made)) = self.read_file(&path)? {
                    edited.push((file.to_owned(), Some(bytes)));
                    read.seen.insert(path.clone(), made);
                }
            }
        }
        let base = self.master(&design.shows)?;
        loop {
            let problem = match library().read_back(name, &base, &ledger.choices, &edited) {
                Ok(back) if !back.loses.is_empty() && !accept => {
                    let file = plain(&design.files[0].path);
                    return Err(Error::conflict(
                        format!("Saving {file} gives up something it had: {}. The version before stays in history. To go on, run the command again with --accept.", back.loses.join(", ")),
                        vec![file],
                    )
                    .with_code("gives_up"));
                }
                Ok(back) => {
                    read.master = back.master;
                    read.absorbed = back.absorbed.iter().map(|f| join(master, f)).collect();
                    (read.notes, read.loses) = (back.notes, !back.loses.is_empty());
                    return Ok(read);
                }
                Err(problem) => problem,
            };
            let asked = edited.len();
            for file in &problem.missing {
                // The name comes from the contents of a file, so it may only lead to a file beside the design.
                let inside = Path::new(file).components().all(
                    |c| matches!(c, Component::Normal(part) if !part.eq_ignore_ascii_case(".git")),
                );
                let path = join(master, file);
                if inside
                    && !is_behind_link(self.root(), Path::new(&path))
                    && !edited.iter().any(|(have, _)| have == file)
                {
                    if let Some((bytes, made)) = self.read_file(&path)? {
                        edited.push((file.clone(), Some(bytes)));
                        read.seen.insert(path, made);
                    }
                }
            }
            if edited.len() == asked {
                let file = plain(
                    &problem
                        .file
                        .as_ref()
                        .map_or(design.files[0].path.clone(), |f| join(master, f)),
                );
                let way_out = if library().needs_engine(name, &base, &ledger.choices) {
                    "Get it with trunk formats engine, then try again.".to_owned()
                } else {
                    format!("To keep {file} as an ordinary file and not as a part of the design, run trunk add --plain {file}.")
                };
                return Err(Error::conflict(
                    format!("{} Nothing was saved. {way_out}", problem.message),
                    vec![file],
                ));
            }
        }
    }

    /// Read edited files back into their designs and stage the results. When one cannot be read, nothing changes.
    /// Returns the new files that are part of a design now.
    pub(crate) fn stage_designs(
        &self,
        index: &mut Index,
        masters: &BTreeSet<String>,
        new: &[PathBuf],
        accept: bool,
        notes: &mut Vec<String>,
    ) -> Result<Vec<PathBuf>> {
        let mut ledger = Ledger::clone(&self.ledger());
        let (mut results, mut deleted) = (Vec::new(), Vec::new());
        for master in masters {
            let Some(design) = ledger.designs.get(master) else {
                continue;
            };
            let staged = index
                .get_path(Path::new(master), 0)
                .map(|e| e.id.to_string())
                .unwrap_or_default();
            let dropped = self.dropped_in(master, design, &staged)?;
            let states = self.states(&ledger, design)?;
            if dropped.is_none() && states.iter().all(|(_, now)| *now == Now::Gone) {
                deleted.push(master.clone());
                continue;
            }
            let joined = new
                .iter()
                .filter_map(|p| text_of(p))
                .any(|p| beside(master, &p).is_some_and(|file| belongs(ledger.name(master), file)));
            let edited = states
                .iter()
                .find(|(_, now)| *now != Now::AsWritten)
                .map(|(made, _)| plain(&made.path));
            let mut read = match (dropped, edited) {
                (Some(_), Some(file)) => {
                    let master = plain(master);
                    return Err(Error::conflict(format!("{file} and {master} were both changed, and they are the same design. Undo one of them with trunk restore --worktree -- {file}, or delete {master}."), vec![file, master]));
                }
                (Some(master), None) => Read {
                    master,
                    rewrite: true,
                    ..Read::default()
                },
                (None, None) if !joined => Read {
                    master: self.master(&design.shows)?,
                    ..Read::default()
                },
                _ => self.read_back(&ledger, master, design, new, accept)?,
            };
            // Git moved the design while the folder held an edit of the version before. Both changes count.
            if !design.index.is_empty() && !staged.is_empty() && staged != design.index {
                let merged = library().merge(
                    own_name(master),
                    &self.master(&design.index)?,
                    &read.master,
                    &self.master(&staged)?,
                );
                let merged = merged.map_err(|p| Error::from(p.message))?.ok_or_else(|| {
                    let file = plain(&design.files[0].path);
                    Error::conflict(format!("You edited {file}, and Git checked out another version of it. Copy your file to another place, run trunk restore --worktree -- {file}, and bring your changes back in."), vec![file])
                })?;
                (read.master, read.rewrite) = (merged, true);
            }
            results.push((master.clone(), self.repo.blob(&read.master)?, read));
        }
        let (mut absorbed, mut rewritten) = (Vec::new(), Vec::new());
        for (master, blob, read) in results {
            index.add(&entry(&master, blob))?;
            absorbed.extend(read.absorbed.iter().map(PathBuf::from));
            notes.extend(read.notes.iter().map(|note| plain(note)));
            if read.rewrite {
                rewritten.push((master, blob.to_string()));
            } else {
                self.take_over(&mut ledger, &master, blob, read, notes)?;
            }
        }
        for master in deleted {
            index.remove_path(Path::new(&master))?;
            let design = ledger.designs.remove(&master).expect("listed");
            for made in &design.files {
                self.give_up(&ledger, made, &Task::quiet())?;
            }
        }
        index.write()?;
        self.put(&mut ledger, index, &rewritten, true, &Task::quiet())?;
        for (master, blob) in rewritten {
            ledger.designs.get_mut(&master).expect("just written").index = blob;
        }
        self.save_ledger(&mut ledger)?;
        self.mark(&ledger, index)?;
        Ok(absorbed)
    }

    /// Show the version that an author's edits made: the files that this design gives to everybody.
    fn take_over(
        &self,
        ledger: &mut Ledger,
        master: &str,
        blob: Oid,
        read: Read,
        notes: &mut Vec<String>,
    ) -> Result<()> {
        let old = ledger.designs.get(master).cloned().unwrap_or_default();
        let written = library()
            .write(ledger.name(master), &read.master, &ledger.choices)
            .unwrap_or_default();
        let mut files = Vec::new();
        for file in &written.files {
            let (path, copy) = (join(master, &file.name), file.back == Back::Copy);
            let before = old.files.iter().find(|f| f.path == path);
            let edited = read
                .seen
                .get(&path)
                .filter(|seen| before.is_none_or(|b| b.sum != seen.sum));
            files.push(match (edited, before) {
                (Some(edited), _) => {
                    self.write_again(ledger, edited, &file.bytes, read.loses, notes)?
                }
                (None, Some(before)) if copy && self.look(ledger, before)? == Now::Edited => {
                    before.clone()
                }
                (None, None) if self.root().join(&path).symlink_metadata().is_ok() => continue, // somebody else's
                _ => self.write_file(&path, &file.bytes, copy)?,
            });
        }
        for made in old
            .files
            .iter()
            .filter(|f| files.iter().all(|new| new.path != f.path))
        {
            // What was read is in the design now, under another name.
            let read = read.seen.get(&made.path).unwrap_or(made);
            self.give_up(ledger, read, &Task::quiet())?;
        }
        for path in read
            .absorbed
            .iter()
            .filter(|p| files.iter().all(|new| new.path != **p))
        {
            remove_file(self.root(), Path::new(path))?; // it is in the design now, under the name the design gives it
        }
        ledger.designs.insert(
            master.to_owned(),
            Design {
                index: blob.to_string(),
                shows: blob.to_string(),
                files,
                cloud: old.cloud,
                edit: None,
                waits: ledger.waits(master, &read.master),
            },
        );
        Ok(())
    }

    /// The edited file as the design gives it. It can say a little more than the edited one, such as the value beside a
    /// part that has another model now. A file that changed again since it was read is the next edit, and stays.
    fn write_again(
        &self,
        ledger: &Ledger,
        edited: &Made,
        bytes: &[u8],
        loses: bool,
        notes: &mut Vec<String>,
    ) -> Result<Made> {
        if self.look(ledger, edited)? != Now::AsWritten {
            return Ok(edited.clone());
        }
        if loses && sum(bytes)? != edited.sum {
            let kept = self.keep_aside(edited)?;
            notes.push(format!("{} was written again with what its design can hold. The version you saved is kept in {}.", plain(&edited.path), kept.display()));
        }
        // Another program may hold the file. As that program wrote it, it shows the same design.
        let written = self.write_file(&edited.path, bytes, false);
        Ok(written.unwrap_or_else(|_| edited.clone()))
    }

    /// Put designs back in the index as they are in `tree`. The folder keeps its files, which are now a change.
    pub(crate) fn unstage_designs(
        &self,
        index: &mut Index,
        tree: Option<&Tree>,
        masters: &BTreeSet<String>,
    ) -> Result<()> {
        let mut ledger = Ledger::clone(&self.ledger());
        for master in masters {
            let before = tree
                .and_then(|t| t.get_path(Path::new(master)).ok())
                .map(|e| e.id());
            match before {
                Some(blob) => index.add(&entry(master, blob))?,
                None => index.remove_path(Path::new(master))?,
            }
            if let Some(design) = ledger.designs.get_mut(master) {
                design.index = before.map(|b| b.to_string()).unwrap_or_default();
            }
        }
        index.write()?;
        self.save_ledger(&mut ledger)?;
        self.mark(&ledger, index)
    }

    /// Write the files of designs again, from the index or from a revision. This discards edits.
    pub(crate) fn restore_designs(
        &self,
        index: &mut Index,
        tree: Option<&Tree>,
        masters: &BTreeSet<String>,
        task: &Task,
    ) -> Result<()> {
        let mut ledger = Ledger::clone(&self.ledger());
        let mut list = Vec::new();
        for master in masters {
            let blob = match tree {
                Some(tree) => tree.get_path(Path::new(master)).ok().map(|e| e.id()),
                None => index.get_path(Path::new(master), 0).map(|e| e.id),
            };
            match (blob, ledger.designs.get(master)) {
                (Some(blob), _) => list.push((master.clone(), blob.to_string())),
                // The revision does not have this design.
                (None, Some(design)) => design
                    .files
                    .iter()
                    .try_for_each(|made| remove_file(self.root(), Path::new(&made.path)))?,
                (None, None) => {}
            }
        }
        self.put(&mut ledger, index, &list, true, task)?;
        for (master, _) in &list {
            let staged = index
                .get_path(Path::new(master), 0)
                .map(|e| e.id.to_string())
                .unwrap_or_default();
            ledger.designs.get_mut(master).expect("just written").index = staged;
        }
        self.save_ledger(&mut ledger)?;
        self.mark(&ledger, index)
    }

    /// Record files as they are, although they were made from designs. The designs then show under another name.
    pub(crate) fn add_plain(&self, paths: &[PathBuf], task: &Task) -> Result<()> {
        let mut ledger = Ledger::clone(&self.ledger());
        let mut left = BTreeMap::new();
        for path in paths.iter().filter_map(|p| text_of(p)) {
            let Some(master) = ledger.owner(&path).map(str::to_owned) else {
                continue;
            };
            let design = ledger.designs.get_mut(&master).expect("found by its file");
            design.files.retain(|f| f.path != path);
            left.insert(
                master,
                if design.index.is_empty() {
                    design.shows.clone()
                } else {
                    design.index.clone()
                },
            );
        }
        for master in left.keys() {
            for made in ledger.designs[master].files.iter().filter(|f| !f.copy) {
                if self.look(&ledger, made)? == Now::Edited {
                    let file = plain(&made.path);
                    return Err(Error::conflict(format!("{file} belongs to the same design and was changed too. Name it as well, or undo it with trunk restore --worktree -- {file}."), vec![file]));
                }
            }
        }
        let mut index = self.repo.index()?;
        paths.iter().try_for_each(|path| index.add_path(path))?;
        index.write()?;
        self.put(
            &mut ledger,
            &index,
            &left.into_iter().collect::<Vec<_>>(),
            false,
            task,
        )?;
        self.save_ledger(&mut ledger)?;
        self.mark(&ledger, &mut index)
    }

    /// The designs that these new files belong to.
    pub(crate) fn designs_joined(&self, new: &[PathBuf]) -> BTreeSet<String> {
        if new.is_empty() || !self.converts() {
            return BTreeSet::new();
        }
        let ledger = self.ledger();
        let new: Vec<String> = new.iter().filter_map(|p| text_of(p)).collect();
        let joined = |master: &str| {
            new.iter()
                .any(|p| beside(master, p).is_some_and(|file| belongs(ledger.name(master), file)))
        };
        ledger
            .designs
            .iter()
            .filter(|(m, d)| !d.files.is_empty() && joined(m))
            .map(|(m, _)| m.clone())
            .collect()
    }

    /// The version that the folder holds now, with edits read back into it. Nothing is staged. None when it is deleted.
    pub(crate) fn design_now(&self, master: &str) -> Result<Option<Oid>> {
        let ledger = self.ledger();
        let Some(design) = ledger.designs.get(master).filter(|d| !d.files.is_empty()) else {
            let read = self.read_file(master)?;
            return read
                .map(|(bytes, _)| Ok(self.repo.blob(&bytes)?))
                .transpose();
        };
        if let Some(bytes) = self.dropped_in(master, design, &design.index)? {
            return Ok(Some(self.repo.blob(&bytes)?));
        }
        let states = self.states(&ledger, design)?;
        if states.iter().all(|(_, now)| *now == Now::Gone) {
            return Ok(None);
        }
        if states.iter().all(|(_, now)| *now == Now::AsWritten) {
            return id(&design.shows).map(Some);
        }
        Ok(Some(self.repo.blob(
            &self.read_back(&ledger, master, design, &[], true)?.master,
        )?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_edited_file_is_written_again_unless_it_changed_since_it_was_read() {
        let folder = tempfile::tempdir().unwrap();
        let project = Project::init(folder.path()).unwrap();
        let file = folder.path().join("amp.cir");
        fs::write(&file, "R1 a 0 1k ; load").unwrap();
        let (_, read) = project.read_file("amp.cir").unwrap().unwrap();
        let mut notes = Vec::new();
        let mut write = || {
            let ledger = Ledger::default();
            project.write_again(&ledger, &read, b"R1 a 0 1k", true, &mut notes)
        };

        fs::write(&file, "R1 a 0 2k ; load").unwrap();
        assert_eq!(write().unwrap(), read);
        assert_eq!(fs::read_to_string(&file).unwrap(), "R1 a 0 2k ; load");
        fs::write(&file, "R1 a 0 1k ; load").unwrap();
        assert_ne!(write().unwrap(), read);
        assert_eq!(fs::read_to_string(&file).unwrap(), "R1 a 0 1k");
        // Of the two, only the second gave way, and it was kept.
        assert_eq!(notes.len(), 1);
        let kept = notes[0].split(" is kept in ").nth(1).unwrap();
        let kept = fs::read_to_string(kept.trim_end_matches('.')).unwrap();
        assert_eq!(kept, "R1 a 0 1k ; load");
    }
}
