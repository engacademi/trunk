//! Designs that both sides of a merge changed.
use super::*;

impl Project {
    /// Three versions of one design combined. None when that needs a person.
    pub(crate) fn merge_design(
        &self,
        path: &Path,
        base: &[u8],
        ours: &[u8],
        theirs: &[u8],
    ) -> Option<Vec<u8>> {
        let name = text_of(path).expect("a design's name is text");
        library()
            .merge(own_name(&name), base, ours, theirs)
            .unwrap_or(None)
    }

    /// Combine them by their contents and not by their lines, also when one side gave a design another name. Returns
    /// those that need a person.
    pub(crate) fn merge_designs(
        &self,
        combined: &mut Index,
        base: &Tree,
        ours: &Tree,
        theirs: &Tree,
        both: &[PathBuf],
    ) -> Result<Vec<PathBuf>> {
        let mut open = Vec::new();
        let both: Vec<&PathBuf> = both.iter().filter(|p| self.is_design(p)).collect();
        if both.is_empty() {
            return Ok(open);
        }
        let (here, there) = (
            self.renamed_designs(base, ours)?,
            self.renamed_designs(base, theirs)?,
        );
        for path in both {
            let mine = here.get(path).unwrap_or(path);
            let others = there.get(path).unwrap_or(path);
            let find = |tree: &Tree, path: &PathBuf| tree.get_path(path).ok();
            let found = [find(base, path), find(ours, mine), find(theirs, others)];
            if found.iter().flatten().any(|e| !is_regular(e.filemode())) {
                continue;
            }
            let [b, o, t] = found.map(|e| e.map(|e| e.id()));
            if o == t && mine == others {
                continue;
            }
            let merged = match (b, o, t) {
                (Some(b), Some(o), Some(t)) => {
                    let (b, o, t) = (
                        self.repo.find_blob(b)?,
                        self.repo.find_blob(o)?,
                        self.repo.find_blob(t)?,
                    );
                    self.merge_design(path, b.content(), o.content(), t.content())
                }
                _ => None,
            };
            for path in [path, mine, others] {
                combined.conflict_remove(path).ok();
                if combined.get_path(path, 0).is_some() {
                    combined.remove(path, 0)?;
                }
            }
            match merged {
                // When both sides gave it a name, mine stays.
                Some(bytes) => combined.add(&IndexEntry {
                    path: bytes_of(if mine == path { others } else { mine }),
                    ..entry("", self.repo.blob(&bytes)?)
                })?,
                None => {
                    for (stage, blob) in [(1, b), (2, o), (3, t)] {
                        if let Some(blob) = blob {
                            combined.add(&IndexEntry {
                                path: bytes_of(mine),
                                flags: stage << 12,
                                ..entry("", blob)
                            })?;
                        }
                    }
                    open.push(mine.clone());
                }
            }
        }
        Ok(open)
    }

    /// The designs that have another name on this side than in `base`.
    fn renamed_designs(&self, base: &Tree, side: &Tree) -> Result<HashMap<PathBuf, PathBuf>> {
        let mut diff = self.repo.diff_tree_to_tree(Some(base), Some(side), None)?;
        find_renames(&mut diff)?;
        let pairs = diff.deltas().filter(|d| d.status() == Delta::Renamed);
        let pairs = pairs.filter_map(|d| {
            let (old, new) = (d.old_file().path_bytes()?, d.new_file().path_bytes()?);
            Some((path_of(old), path_of(new)))
        });
        Ok(pairs
            .filter(|(old, new)| self.is_design(old) && self.is_design(new))
            .collect())
    }

    /// Write the other side's version of a design beside mine, as `amp (cloud).kicad_sch`.
    pub(crate) fn show_both(&self, open: &[PathBuf], mark: &str) -> Result<()> {
        let mut ledger = Ledger::clone(&self.ledger());
        let index = self.repo.index()?;
        for path in open {
            let (Some(master), Some(theirs)) = (text_of(path), index.get_path(path, 3)) else {
                continue;
            };
            let blob = self.repo.find_blob(theirs.id)?;
            let mut made = Vec::new();
            for number in 1.. {
                let mark = if number == 1 {
                    format!(" ({mark})")
                } else {
                    format!(" ({mark} {number})")
                };
                let written = library()
                    .write(
                        &renamed(own_name(&master), &mark),
                        blob.content(),
                        &ledger.choices,
                    )
                    .unwrap_or_default();
                if written
                    .files
                    .iter()
                    .any(|file| self.is_taken(&ledger, &index, &Owners::new(), &master, file))
                {
                    continue;
                }
                for file in &written.files {
                    made.push(self.write_file(&join(&master, &file.name), &file.bytes, false)?);
                }
                break;
            }
            ledger.designs.entry(master).or_default().cloud = made;
        }
        self.save_ledger(&mut ledger)
    }

    /// Settle designs of an unfinished merge. Returns the paths that were not designs.
    pub(crate) fn resolve_designs(
        &self,
        paths: &[PathBuf],
        take: Take,
        accept: bool,
    ) -> Result<Vec<PathBuf>> {
        let mut index = self.repo.index()?;
        let mut rest = Vec::new();
        for path in paths {
            let ledger = self.ledger();
            let master = text_of(path).map(|p| ledger.owner(&p).map(str::to_owned).unwrap_or(p));
            let side = |index: &Index, master: &str, stage| {
                index.get_path(Path::new(master), stage).map(|e| e.id)
            };
            let Some(master) = master.filter(|m| {
                is_master(m)
                    && self.converts()
                    && (side(&index, m, 2).is_some() || side(&index, m, 3).is_some())
            }) else {
                rest.push(path.clone());
                continue;
            };
            let (mine, cloud) = (side(&index, &master, 2), side(&index, &master, 3));
            let light = !ledger.converts(&master);
            let one = BTreeSet::from([master.clone()]);
            let now = if light && take != Take::Cloud {
                self.design_now(&master)?
            } else {
                None
            };
            index.conflict_remove(Path::new(&master)).ok();
            match (take, mine, cloud) {
                (Take::Cloud, _, Some(cloud)) => {
                    index.add(&entry(&master, cloud))?;
                    index.write()?;
                    self.restore_designs(&mut index, None, &one, &Task::quiet())?;
                }
                (Take::Cloud, _, None) => {
                    index.remove_path(Path::new(&master))?;
                    if light {
                        remove_file(self.root(), Path::new(&master))?;
                    }
                }
                // The folder holds mine, with whatever I changed in it since.
                (_, Some(mine), _) if !light => {
                    index.add(&entry(&master, mine))?;
                    self.stage_designs(&mut index, &one, &[], accept, &mut Vec::new())?;
                }
                (..) => match now {
                    Some(now) => index.add(&entry(&master, now))?,
                    None => index.remove_path(Path::new(&master))?,
                },
            }
            if let (Take::Both, Some(cloud)) = (take, cloud) {
                let second = (1..)
                    .map(|n| {
                        if n == 1 {
                            " (cloud)".to_owned()
                        } else {
                            format!(" (cloud {n})")
                        }
                    })
                    .map(|mark| join(&master, &renamed(own_name(&master), &mark)));
                let second = second
                    .into_iter()
                    .find(|p| index.get_path(Path::new(p), 0).is_none())
                    .expect("numbers do not end");
                index.add(&entry(&second, cloud))?;
            }
            index.write()?;
            self.forget_cloud_versions(|m| m == master)?;
            self.catch_up(&Task::quiet())?;
            index.read(true)?;
        }
        Ok(rest)
    }

    /// Remove the second versions that a merge wrote. One that somebody edited stays, as an ordinary new file.
    pub(crate) fn forget_cloud_versions(&self, of: impl Fn(&str) -> bool) -> Result<()> {
        let mut ledger = Ledger::clone(&self.ledger());
        let mut made = Vec::new();
        for (_, design) in ledger
            .designs
            .iter_mut()
            .filter(|(m, d)| of(m) && !d.cloud.is_empty())
        {
            made.append(&mut design.cloud);
        }
        if made.is_empty() {
            return Ok(());
        }
        for made in &made {
            self.give_up(&ledger, made, &Task::quiet())?;
        }
        ledger
            .designs
            .retain(|_, d| !(d.files.is_empty() && d.shows.is_empty()));
        self.save_ledger(&mut ledger)
    }
}
