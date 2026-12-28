//! Designs whose files somebody renamed or moved in a file manager or in another program.
use super::*;

/// The identifiers that KiCad gives to every part of a sheet or board. They stay when it is saved under another name.
fn identifiers(text: &[u8]) -> HashSet<&[u8]> {
    let words = text.split(|&b| !b.is_ascii_hexdigit() && b != b'-');
    words
        .filter(|word| word.len() == 36 && [8, 13, 18, 23].iter().all(|&at| word[at] == b'-'))
        .collect()
}

/// How sure it is that a new file is the one that is gone. The greatest of several wins.
#[derive(PartialEq, PartialOrd)]
struct Likeness {
    same_bytes: bool,
    identifiers: usize,
    same_name: bool,
}

impl Project {
    /// Let designs follow their main file to where it is now. The caller has the project's lock and saves the ledger
    /// before the index, so that a rename that was stopped half way is found again. Returns whether there was one.
    pub(super) fn follow_renames(&self, ledger: &mut Ledger, index: &mut Index) -> Result<bool> {
        let absent = |made: &Made| self.root().join(&made.path).symlink_metadata().is_err();
        let gone: Vec<String> = ledger
            .designs
            .iter()
            .filter(|(master, d)| ledger.leaves_out(master) && d.own().next().is_some_and(absent))
            .map(|(master, _)| master.clone())
            .collect();
        if gone.is_empty() || self.is_merging() {
            return Ok(false);
        }
        // Whoever works with files that cannot be looked at hears of it from the command itself.
        let Ok(files) = self.scan(true, None) else {
            return Ok(false);
        };
        let new = files.iter().filter(|f| f.unstaged == Some(Edit::Untracked));
        let mut new: BTreeSet<String> = new.filter_map(|f| text_of(&f.path)).collect();
        let mut found = false;
        for master in gone {
            if let Some((file, name)) = self.moved_to(ledger, index, &master, &new)? {
                new.remove(&file);
                self.rename_design(ledger, index, &master, &name)?;
                found = true;
            }
        }
        Ok(found)
    }

    /// The new file that is this design's main one, and the name the design gets from it.
    fn moved_to(
        &self,
        ledger: &Ledger,
        index: &Index,
        master: &str,
        new: &BTreeSet<String>,
    ) -> Result<Option<(String, String)>> {
        let design = &ledger.designs[master];
        let main = design.own().next().expect("has files");
        let (stem, _) = parts(ledger.name(master));
        // `.kicad_sch`, or `/rtl/top.v` when the design has a folder.
        let Some(rest) = beside(master, &main.path).and_then(|file| file.strip_prefix(stem)) else {
            return Ok(None);
        };
        let drawn = [".kicad_sch", ".kicad_pcb"].contains(&rest);
        let (mut known, mut best) = (None, None::<(Likeness, String, String)>);
        for file in new.iter().filter(|file| file.ends_with(rest)) {
            let base = &file[..file.len() - rest.len()];
            let name = format!("{base}{}", parts(own_name(master)).1);
            let taken = ledger.designs.contains_key(&name)
                || index.get_path(Path::new(&name), 0).is_some()
                || self.root().join(&name).symlink_metadata().is_ok();
            if own_name(base).is_empty() || taken {
                continue;
            }
            let Some((bytes, made)) = self.read_file(file)? else {
                continue;
            };
            let mut likeness = Likeness {
                same_bytes: made.sum == main.sum,
                identifiers: 0,
                same_name: own_name(base) == stem,
            };
            if drawn && !likeness.same_bytes {
                if known.is_none() {
                    let written = library()
                        .write(
                            ledger.name(master),
                            &self.master(&design.shows)?,
                            &ledger.choices,
                        )
                        .unwrap_or_default();
                    let main = written
                        .files
                        .into_iter()
                        .find(|f| join(master, &f.name) == main.path);
                    known = Some(main.map(|f| f.bytes).unwrap_or_default());
                }
                let was = identifiers(known.as_deref().expect("just set"));
                let now = identifiers(&bytes);
                likeness.identifiers = was.intersection(&now).count();
                if likeness.identifiers * 2 < was.len().min(now.len()) {
                    likeness.identifiers = 0;
                }
            }
            let is_it = likeness.same_bytes || likeness.identifiers > 0;
            if is_it && best.as_ref().is_none_or(|(before, ..)| likeness > *before) {
                best = Some((likeness, file.clone(), name));
            }
        }
        Ok(best.map(|(_, file, name)| (file, name)))
    }

    /// Give a design another name or folder. Its files get what the design gives under the new name, and edits in them
    /// stay edits.
    fn rename_design(
        &self,
        ledger: &mut Ledger,
        index: &mut Index,
        old: &str,
        new: &str,
    ) -> Result<()> {
        let was = join(old, parts(ledger.name(old)).0);
        let mut design = ledger.designs.remove(old).expect("found in it");
        let written = library()
            .write(own_name(new), &self.master(&design.shows)?, &ledger.choices)
            .unwrap_or_default();
        let mut files = Vec::new();
        for file in &written.files {
            let path = join(new, &file.name);
            let rest = file.name.strip_prefix(parts(own_name(new)).0);
            let before = rest.map(|rest| format!("{was}{rest}"));
            let before = design
                .files
                .iter()
                .find(|f| Some(&f.path) == before.as_ref());
            let full = self.root().join(&path);
            if let Some(before) = before.filter(|_| full.symlink_metadata().is_err()) {
                // Only the main file was renamed. The others follow it.
                let (old, new) = (Path::new(&before.path), Path::new(&path));
                let left = self.root().join(old).is_file() && !is_behind_link(self.root(), old);
                if left && place::fits(new) {
                    place::rename(self.root(), old, new)?;
                }
            }
            let now = self.read_file(&path)?;
            let edited = now.is_some_and(|(_, now)| before.is_none_or(|b| b.sum != now.sum));
            let copy = file.back == Back::Copy;
            files.push(if edited {
                Made {
                    path,
                    size: file.bytes.len() as u64,
                    sum: sum(&file.bytes)?,
                    copy,
                    ..Made::default()
                }
            } else {
                self.write_file(&path, &file.bytes, copy)?
            });
        }
        for made in &design.files {
            self.give_up(ledger, made, &Task::quiet())?;
        }
        let staged = index.get_path(Path::new(old), 0);
        if let Some(staged) = staged {
            index.remove_path(Path::new(old))?;
            index.add(&entry(new, staged.id))?;
        }
        ledger.names.remove(old);
        (design.files, design.edit) = (files, None);
        ledger.designs.insert(new.to_owned(), design);
        Ok(())
    }
}
