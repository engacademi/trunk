//! Designs under the names and in the words that people know.
use super::*;

impl Project {
    /// The files that show a design in this folder, or would if this version were here. The first stands for all.
    pub(crate) fn shown_as(&self, ledger: &Ledger, master: &str, blob: Option<Oid>) -> Vec<String> {
        if let Some(design) = ledger.designs.get(master) {
            return match design.own().map(|f| f.path.clone()).collect::<Vec<_>>() {
                files if files.is_empty() => vec![master.to_owned()],
                files => files,
            };
        }
        let written = blob
            .and_then(|b| self.repo.find_blob(b).ok())
            .and_then(|b| {
                library()
                    .write(ledger.name(master), b.content(), &ledger.choices)
                    .ok()
            });
        let files: Vec<String> = written
            .iter()
            .flat_map(|w| &w.files)
            .filter(|f| f.back != Back::Copy)
            .map(|f| join(master, &f.name))
            .collect();
        if files.is_empty() {
            vec![master.to_owned()]
        } else {
            files
        }
    }

    /// The name of each path as the person knows it. `tree` has the version to go by when a design is not here.
    pub(crate) fn names_here(&self, paths: &[PathBuf], tree: Option<&Tree>) -> Vec<String> {
        let ledger = if self.converts() {
            self.ledger()
        } else {
            Arc::default()
        };
        let name = |path: &PathBuf| match text_of(path).filter(|_| self.is_design(path)) {
            Some(master) => self
                .shown_as(
                    &ledger,
                    &master,
                    tree.and_then(|t| t.get_path(path).ok()).map(|e| e.id()),
                )
                .swap_remove(0),
            None => path.to_string_lossy().into_owned(),
        };
        paths.iter().map(|path| plain(&name(path))).collect()
    }

    /// The repository as libgit2 should see it while it looks for changes among many designs: the files that Trunk wrote
    /// are listed as known. Otherwise it would hold each of them against every line of the exclude file.
    pub(crate) fn with_written_files(&self) -> Result<Option<Repository>> {
        if !self.converts() {
            return Ok(None);
        }
        let ledger = self.ledger();
        let written: Vec<&Made> = ledger
            .designs
            .values()
            .flat_map(|d| d.files.iter().chain(&d.cloud))
            .collect();
        if written.len() < CROWD {
            return Ok(None);
        }
        let mut index = Index::new()?;
        self.repo
            .index()?
            .iter()
            .try_for_each(|entry| index.add(&entry))?;
        for made in written {
            index.add(&IndexEntry {
                flags: ASSUME_VALID,
                flags_extended: SKIP_WORKTREE,
                ..entry(&made.path, id(&made.sum)?)
            })?;
        }
        let repo = Repository::open(self.repo.path())?;
        repo.set_index(&mut index)?;
        Ok(Some(repo))
    }

    /// Put the files that show designs in the place of their masters.
    pub(crate) fn in_working_files(&self, raw: Vec<FileStatus>) -> Result<Vec<FileStatus>> {
        if !self.converts() {
            return Ok(raw);
        }
        let ledger = self.ledger();
        let ours: HashSet<&str> = ledger
            .designs
            .values()
            .flat_map(|d| d.files.iter().chain(&d.cloud))
            .map(|f| f.path.as_str())
            .collect();
        let index = self.repo.index()?;
        let head = self.head()?.map(|c| c.tree()).transpose()?;
        let saved = |path: &str| {
            head.as_ref()?
                .get_path(Path::new(path))
                .ok()
                .map(|e| e.id())
        };
        let (mut out, mut changed) = (Vec::new(), BTreeMap::new());
        for mut file in raw {
            let path = text_of(&file.path);
            if path
                .as_deref()
                .is_some_and(|p| ours.contains(p) && index.get_path(Path::new(p), 0).is_none())
            {
                continue;
            }
            if let Some(old) = file
                .old_path
                .as_deref()
                .and_then(text_of)
                .filter(|p| is_master(p))
            {
                file.old_path = Some(
                    self.shown_as(&ledger, &old, saved(&old))
                        .swap_remove(0)
                        .into(),
                );
            }
            let Some(master) = path.filter(|p| is_master(p)) else {
                out.push(file);
                continue;
            };
            file.design = Some(master.clone());
            if ledger.converts(&master) {
                changed.insert(master, file);
                continue;
            }
            // A design that is not here any more is still called by the name its file had.
            match ledger.designs.get(&master).and_then(|d| d.cloud.first()) {
                Some(theirs) if file.conflict == Some(Clash::DeletedHere) => {
                    file.path = PathBuf::from(&theirs.path)
                }
                None if file.staged == Some(Edit::Deleted) => {
                    file.path = self
                        .shown_as(&ledger, &master, saved(&master))
                        .swap_remove(0)
                        .into()
                }
                _ => {}
            }
            out.push(file);
        }
        for (master, design) in ledger.designs.iter().filter(|(_, d)| !d.files.is_empty()) {
            let staged = index.get_path(Path::new(master), 0).map(|e| e.id);
            // libgit2 does not tell of a new entry whose file is left out of the folder.
            let new = || (staged.is_some() && saved(master).is_none()).then_some(Edit::Added);
            let raw = changed
                .remove(master)
                .map(|r| (r.staged, r.conflict, r.old_path));
            let raw = raw.or_else(|| Some((Some(new()?), None, None)));
            let show = |path: &str, unstaged| FileStatus {
                path: path.into(),
                old_path: None,
                staged: None,
                unstaged,
                conflict: None,
                design: Some(master.clone()),
            };
            let main = &design.own().next().expect("has files").path;
            let mut files: Vec<FileStatus> = Vec::new();
            for (made, now) in self.changes(&ledger, master, design)? {
                files.push(show(
                    &made.path,
                    Some(if now == Now::Gone {
                        Edit::Deleted
                    } else {
                        Edit::Modified
                    }),
                ));
            }
            let staged = staged.map(|id| id.to_string()).unwrap_or_default();
            if self.dropped_in(master, design, &staged)?.is_some() {
                files.push(show(master, Some(Edit::Modified)));
            }
            if files.is_empty() && design.shows != design.index {
                files.push(show(
                    main,
                    Some(if design.index.is_empty() {
                        Edit::Untracked
                    } else {
                        Edit::Modified
                    }),
                ));
            }
            let raw = raw.filter(|(staged, conflict, _)| staged.is_some() || conflict.is_some());
            if let Some(raw) = raw {
                let first = files
                    .iter()
                    .position(|f| f.path == Path::new(main))
                    .unwrap_or_else(|| {
                        files.push(show(main, None));
                        files.len() - 1
                    });
                let file = &mut files[first];
                (file.staged, file.conflict, file.old_path) = raw;
            }
            out.extend(files);
        }
        self.pair_renamed(&mut out, head.as_ref(), &index)?;
        out.sort_by_cached_key(|f| (f.unstaged == Some(Edit::Untracked), f.path.clone()));
        self.remember_readings()?;
        Ok(out)
    }

    /// Say in one line that a design has another name now, instead of one that is gone and one that is new.
    fn pair_renamed(
        &self,
        files: &mut Vec<FileStatus>,
        head: Option<&Tree>,
        index: &Index,
    ) -> Result<()> {
        let staged = |edit| {
            let those = files.iter().filter(move |f| f.staged == Some(edit));
            those.filter_map(|f| f.design.clone()).collect::<Vec<_>>()
        };
        let (new, gone) = (staged(Edit::Added), staged(Edit::Deleted));
        if new.is_empty() || gone.is_empty() {
            return Ok(());
        }
        let (mut listed, mut only) = (Index::new()?, DiffOptions::new());
        only.disable_pathspec_match(true);
        for master in &new {
            if let Some(found) = index.get_path(Path::new(master), 0) {
                listed.add(&entry(master, found.id))?;
            }
        }
        for master in new.iter().chain(&gone) {
            only.pathspec(master)?;
        }
        let mut diff = self
            .repo
            .diff_tree_to_index(head, Some(&listed), Some(&mut only))?;
        find_renames(&mut diff)?;
        for pair in diff.deltas().filter(|d| d.status() == Delta::Renamed) {
            let master =
                |file: git2::DiffFile| file.path_bytes().map(path_of).and_then(|p| text_of(&p));
            let (old, new) = (master(pair.old_file()), master(pair.new_file()));
            let was = |f: &FileStatus| f.staged == Some(Edit::Deleted) && f.design == old;
            let Some(at) = files.iter().position(was) else {
                continue;
            };
            let old = files.remove(at).path;
            if let Some(file) = files
                .iter_mut()
                .find(|f| f.staged == Some(Edit::Added) && f.design == new)
            {
                (file.staged, file.old_path) = (Some(Edit::Renamed), Some(old));
            }
        }
        Ok(())
    }

    /// The designs shown as other files that these paths name, by one of those files, by a folder around them or by
    /// the name of the master.
    pub(crate) fn designs_at(&self, paths: &[PathBuf]) -> BTreeSet<String> {
        if !self.converts() {
            return BTreeSet::new();
        }
        let within = |path: &str| paths.iter().any(|p| Path::new(path).starts_with(p));
        let ledger = self.ledger();
        let named = |(master, design): &(&String, &Design)| {
            !design.files.is_empty()
                && (within(master) || design.files.iter().any(|f| within(&f.path)))
        };
        ledger
            .designs
            .iter()
            .filter(named)
            .map(|(m, _)| m.clone())
            .collect()
    }

    /// What Git and the website call this file: a file that shows a design goes by the design.
    pub(crate) fn stored_as(&self, path: &Path) -> PathBuf {
        let ledger = self.ledger();
        let master = text_of(path).and_then(|path| ledger.owner(&path).map(PathBuf::from));
        master.unwrap_or_else(|| path.to_owned())
    }

    /// The design of a revision that shows as `path` on this computer, its version, and that file.
    pub(crate) fn design_file(
        &self,
        tree: &Tree,
        path: &Path,
    ) -> Result<Option<(String, Oid, Vec<u8>)>> {
        let Some(wanted) = text_of(path).filter(|_| self.converts()) else {
            return Ok(None);
        };
        let ledger = self.ledger();
        // `amp.kicad_sch` lies beside its master, `amp/rtl/uart.v` further down.
        for folder in path.ancestors().skip(1) {
            let entries = if folder.as_os_str().is_empty() {
                Some(tree.clone())
            } else {
                tree.get_path(folder)
                    .ok()
                    .and_then(|e| self.repo.find_tree(e.id()).ok())
            };
            for entry in entries
                .iter()
                .flat_map(|t| t.iter())
                .filter(|e| is_regular(e.filemode()))
            {
                let Some(master) = entry
                    .name()
                    .ok()
                    .and_then(|name| text_of(&folder.join(name)))
                    .filter(|m| is_master(m))
                else {
                    continue;
                };
                let name = ledger.name(&master);
                if !beside(&master, &wanted).is_some_and(|file| belongs(name, file)) {
                    continue;
                }
                let written = library()
                    .write(
                        name,
                        self.repo.find_blob(entry.id())?.content(),
                        &ledger.choices,
                    )
                    .unwrap_or_default();
                if let Some(file) = written
                    .files
                    .into_iter()
                    .find(|f| join(&master, &f.name) == wanted)
                {
                    return Ok(Some((master, entry.id(), file.bytes)));
                }
            }
        }
        Ok(None)
    }

    /// What changed in a design, in words.
    pub(crate) fn describe_design(
        &self,
        ledger: &Ledger,
        master: &str,
        before: Option<Oid>,
        after: Option<Oid>,
    ) -> Vec<String> {
        let read = |blob: Option<Oid>| {
            blob.and_then(|b| self.repo.find_blob(b).ok())
                .map(|b| b.content().to_vec())
        };
        let lines = library().describe(
            ledger.name(master),
            read(before).as_deref(),
            read(after).as_deref(),
        );
        lines.iter().map(|line| plain(line)).collect()
    }
}
