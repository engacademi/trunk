//! Combining branches. Clean merges happen in this process. A conflict goes to the installed Git when there is
//! one, because it recognizes more moved files, and is written here when there is none.
use crate::{
    error::{Error, Kind, Result},
    git, place,
    project::{plain, Project, HEADS, SHARED},
    task::Task,
    working_files::{left_out, Take},
    worktree::{bytes_of, name_a_few, only, path_of, Edit, FileStatus, LeftOut},
};
use git2::{
    build::CheckoutBuilder, AttrValue, Commit, Delta, ErrorCode, Index, IndexEntry, MergeOptions,
    Tree,
};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Component, Path, PathBuf},
};

const HOOKS: [&str; 6] = [
    "pre-merge-commit",
    "prepare-commit-msg",
    "commit-msg",
    "post-merge",
    "post-checkout",
    "reference-transaction",
];

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case", tag = "result")]
pub enum Merged {
    UpToDate,
    /// The current branch had nothing of its own, so it moved to the other branch's revision.
    FastForward {
        commit: String,
    },
    Combined {
        commit: String,
    },
}

impl Project {
    /// The commit a merge source names: a local branch, or a branch of the shared project as `trunk/NAME`.
    fn source(&self, name: &str) -> Result<(String, Commit<'_>)> {
        let shared = name
            .strip_prefix(SHARED)
            .or_else(|| name.strip_prefix("trunk/"));
        if let Some(branch) = shared {
            if self.tip(&format!("{HEADS}{name}")).is_none() {
                let id = self.tip(&format!("{SHARED}{branch}")).ok_or_else(|| {
                    Error::new(Kind::NotFound, format!("The project has no branch called {} yet. Run trunk fetch to look again.", plain(branch)))
                })?;
                return Ok((format!("trunk/{branch}"), self.repo.find_commit(id)?));
            }
        }
        Ok((name.to_owned(), self.local_branch(name)?))
    }

    pub fn merge(&self, name: &str, task: &Task) -> Result<Merged> {
        let _lock = self.lock()?;
        let (label, source) = self.source(name)?;
        self.merge_commit(&label, &source, task)
    }

    /// Merge only if both branches are still the revisions a person looked at.
    pub fn merge_reviewed(
        &self,
        target: &str,
        target_id: &str,
        name: &str,
        source_id: &str,
        task: &Task,
    ) -> Result<Merged> {
        let _lock = self.lock()?;
        let target_tip = self.local_branch(target)?.id().to_string();
        let (label, source) = self.source(name)?;
        if self.current_branch()?.as_deref() != Some(target)
            || target_tip != target_id
            || source.id().to_string() != source_id
        {
            return Err(Error::new(
                Kind::Stale,
                "One of these branches moved since you looked. Refresh and compare again.",
            ));
        }
        self.merge_commit(&label, &source, task)
    }

    /// What people read in the history: whose work came in, or which branches were merged.
    fn merge_message(
        &self,
        label: &str,
        branch: &str,
        ours: &Commit,
        source: &Commit,
    ) -> Result<String> {
        let name = match label.strip_prefix("trunk/") {
            None => return Ok(format!("Merge {label} into {branch}")),
            Some(name) if name != branch => {
                return Ok(format!("Merge {name} from the cloud into {branch}"))
            }
            Some(name) => name,
        };
        let mut coming = self.between(Some(ours.id()), source.id(), 100)?;
        coming.retain(|r| r.parents.len() < 2);
        let mut authors: Vec<String> = Vec::new();
        for revision in &coming {
            let author = plain(&revision.author);
            if !authors.contains(&author) {
                authors.push(author);
            }
        }
        if authors.is_empty() {
            return Ok(format!("Combine {name} with the cloud"));
        }
        let mut message = format!("Combine with changes by {}\n\n", name_a_few(&authors));
        const LISTED: usize = 10;
        for revision in coming.iter().take(LISTED) {
            message.push_str(&format!("- {}\n", revision.subject));
        }
        if coming.len() > LISTED {
            message.push_str(&format!("- and {} more\n", coming.len() - LISTED));
        }
        Ok(message)
    }

    pub(crate) fn merge_commit(&self, label: &str, source: &Commit, task: &Task) -> Result<Merged> {
        self.not_merging()?;
        let branch = self.on_branch()?;
        let reference = format!("{HEADS}{branch}");
        let ours = self
            .head()?
            .ok_or("Pull the first branch, or commit a first revision, before you merge.")?;
        if ours.id() == source.id() || self.repo.graph_descendant_of(ours.id(), source.id())? {
            return Ok(Merged::UpToDate);
        }
        self.require_clean("merge")?;
        let style = self
            .repo
            .config()?
            .get_string("merge.ff")
            .unwrap_or_default()
            .to_lowercase();
        if self.repo.graph_descendant_of(source.id(), ours.id())?
            && !matches!(&*style, "false" | "no" | "off" | "0")
        {
            self.advance(
                &reference,
                source,
                &format!("merge {label}: Fast-forward"),
                task,
            )?;
            return Ok(Merged::FastForward {
                commit: source.id().to_string(),
            });
        }
        if style == "only" {
            return Err("Both branches have revisions of their own, and this Git configuration (merge.ff) forbids combining them.".into());
        }
        let base = self.parted(&ours, source)?;
        // A folder that was connected to a project after its first revision has nothing in common with it yet. Its
        // owner chose that project. Two branches of one copy are another matter.
        if base.is_none() && !label.starts_with("trunk/") {
            return Err(
                "These branches have no revision in common, so they cannot be merged.".into(),
            );
        }
        let message = self.merge_message(label, &branch, &ours, source)?;
        let unrelated = base.is_none();
        let base = self.tree_or_nothing(base.as_ref())?;
        let both = self.changed_since(&base, &ours.tree()?, &source.tree()?)?;
        let program = self.merge_needs_git(&both)?;
        let designs = both.iter().any(|p| self.is_design(p));
        let (here, there) = (ours.tree()?, source.tree()?);
        let large = |p: &PathBuf| self.card_in(&here, p).or(self.card_in(&there, p)).is_some();
        let large = both.iter().any(large);
        if program.is_none() || designs || large {
            let mut combined =
                self.repo
                    .merge_commits(&ours, source, Some(&MergeOptions::new()))?;
            let open =
                self.merge_designs(&mut combined, &base, &ours.tree()?, &source.tree()?, &both)?;
            if combined.has_conflicts() && (designs || large) {
                self.author("author")?;
                self.write_combined(combined, &open, label, &branch, &ours, source, &message)?;
                return Err(self.explain_conflicts()?);
            }
            if !combined.has_conflicts() {
                let (author, committer) = (self.author("author")?, self.author("committer")?);
                if let Some(why) = program {
                    // Git runs its hooks and signs, but the combined files are ours.
                    self.write_combined(combined, &open, label, &branch, &ours, source, &message)?;
                    self.commit_with_git(why, &["--no-edit"])?;
                    return Ok(Merged::Combined {
                        commit: self.head()?.expect("just merged").id().to_string(),
                    });
                }
                let tree = self.repo.find_tree(combined.write_tree_to(&self.repo)?)?;
                // The revision exists before any file changes, so the rest is the same step as moving to a newer one.
                let made = self.repo.commit(
                    None,
                    &author,
                    &committer,
                    &message,
                    &tree,
                    &[&ours, source],
                )?;
                let made = self.repo.find_commit(made)?;
                self.advance(
                    &reference,
                    &made,
                    &format!("merge {label}: Merge made by Trunk"),
                    task,
                )?;
                return Ok(Merged::Combined {
                    commit: made.id().to_string(),
                });
            }
        }
        let id = source.id().to_string();
        let mut args = vec!["merge", "--no-overwrite-ignore", "--no-edit"];
        args.extend(unrelated.then_some("--allow-unrelated-histories"));
        args.extend(["-m", &message, "--", &id]);
        let merged = git::finish(
            self.with_author(self.git_on_files()?)?.args(args),
            program.unwrap_or("Merging these files"),
        );
        self.catch_up(task)?;
        match merged {
            Ok(_) => {
                let made = self.head()?.expect("just merged").id().to_string();
                return Ok(Merged::Combined { commit: made });
            }
            Err(e) if e.kind() == Kind::NeedsGit && program.is_none() => {
                self.write_conflicts(label, &branch, source, &message)?
            }
            Err(e) if !self.is_merging() => return Err(e),
            Err(_) => {}
        }
        Err(self.explain_conflicts()?)
    }

    /// The last revision that both have.
    pub(crate) fn parted(&self, ours: &Commit, theirs: &Commit) -> Result<Option<Commit<'_>>> {
        match self.repo.merge_base(ours.id(), theirs.id()) {
            Ok(base) => Ok(Some(self.repo.find_commit(base)?)),
            Err(e) if e.code() == ErrorCode::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    fn tree_or_nothing(&self, commit: Option<&Commit>) -> Result<Tree<'_>> {
        Ok(match commit {
            Some(commit) => self.repo.find_tree(commit.tree_id())?,
            None => self.repo.find_tree(self.repo.treebuilder(None)?.write()?)?,
        })
    }

    fn merge_needs_git(&self, both: &[PathBuf]) -> Result<Option<&'static str>> {
        if let Some(why) = self.committing_needs_git(&HOOKS)? {
            return Ok(Some(why));
        }
        let config = self.repo.config()?;
        for path in both {
            let driver = self
                .repo
                .get_attr_bytes(path, "merge", Default::default())?;
            if let AttrValue::Bytes(name) = AttrValue::always_bytes(driver) {
                if config
                    .get_entry(&format!("merge.{}.driver", String::from_utf8_lossy(name)))
                    .is_ok()
                {
                    return Ok(Some("This project's merge program"));
                }
            }
        }
        Ok(None)
    }

    /// Files that both sides changed since they parted, and whether a merge would combine them without a person.
    pub(crate) fn changed_on_both_sides(
        &self,
        ours: &Commit,
        theirs: &Commit,
    ) -> Result<(Vec<PathBuf>, bool)> {
        let base = self.tree_or_nothing(self.parted(ours, theirs)?.as_ref())?;
        let both = self.changed_since(&base, &ours.tree()?, &theirs.tree()?)?;
        let mut combined = self
            .repo
            .merge_commits(ours, theirs, Some(&MergeOptions::new()))?;
        self.merge_designs(&mut combined, &base, &ours.tree()?, &theirs.tree()?, &both)?;
        Ok((both, !combined.has_conflicts()))
    }

    pub(crate) fn changed_since(
        &self,
        base: &Tree,
        ours: &Tree,
        theirs: &Tree,
    ) -> Result<Vec<PathBuf>> {
        let changed = |side: &Tree| -> Result<BTreeSet<PathBuf>> {
            let diff = self.repo.diff_tree_to_tree(Some(base), Some(side), None)?;
            let paths = diff
                .deltas()
                .filter_map(|d| d.new_file().path_bytes().map(path_of))
                .collect();
            Ok(paths)
        };
        Ok(changed(ours)?
            .intersection(&changed(theirs)?)
            .cloned()
            .collect())
    }

    /// Leave an unfinished merge that Trunk made itself, because designs are combined by their contents and Git would
    /// combine their lines.
    #[allow(clippy::too_many_arguments)]
    fn write_combined(
        &self,
        mut combined: Index,
        open: &[PathBuf],
        label: &str,
        branch: &str,
        ours: &Commit,
        source: &Commit,
        message: &str,
    ) -> Result<()> {
        let (mine, theirs) = (ours.tree()?, source.tree()?);
        let mut written: BTreeSet<PathBuf> = BTreeSet::new();
        for conflict in combined.conflicts()? {
            let conflict = conflict?;
            written.extend(
                [conflict.our, conflict.their, conflict.ancestor]
                    .into_iter()
                    .flatten()
                    .filter_map(|e| self.path_here(&e.path)),
            );
        }
        for entry in combined.iter() {
            let Some(path) = self.path_here(&entry.path) else {
                continue;
            };
            if mine.get_path(&path).map_or(true, |e| e.id() != entry.id) {
                written.insert(path);
            }
        }
        written.extend(
            self.repo
                .diff_tree_to_tree(Some(&mine), Some(&theirs), None)?
                .deltas()
                .filter(|d| d.status() == Delta::Deleted)
                .filter_map(|d| self.path_here(d.old_file().path_bytes()?)),
        );
        // Of a large file that both sides changed the folder keeps mine until somebody chooses.
        let open_large = self.open_large(&combined)?;
        let left = |p: &PathBuf| !open.contains(p) && !open_large.contains(p);
        let mut written: Vec<PathBuf> = written.into_iter().filter(left).collect();
        let coming = self.repo.find_tree(self.without_conflicts(&combined)?)?;
        let large = self.large_among(&mut written, Some(&mine), Some(&coming));
        self.large_in_the_way(&large)?;
        let (designs, ordinary) = self.apart(&written, &[&mine, &theirs]);
        self.make_room(&designs, &ordinary, &theirs)?;
        if !ordinary.is_empty() {
            let mut options = CheckoutBuilder::new();
            options
                .safe()
                .allow_conflicts(true)
                .overwrite_ignored(false)
                .conflict_style_merge(true)
                .update_index(false);
            only(options.our_label(branch)?.their_label(label)?, &ordinary)?;
            self.repo
                .checkout_index(Some(&mut combined), Some(&mut options))?;
        }
        self.take_index(&combined)?;
        let state = self.repo.path();
        fs::write(state.join("MERGE_MSG"), format!("{message}\n"))?;
        fs::write(state.join("MERGE_MODE"), "")?;
        fs::write(state.join("MERGE_HEAD"), format!("{}\n", source.id()))?;
        let mark = if label.starts_with("trunk/") {
            "cloud".to_owned()
        } else {
            label.replace('/', "-")
        };
        self.show_both(open, &mark)?;
        self.catch_up(&Task::quiet())
    }

    /// What a merge decided by itself, as a tree.
    fn without_conflicts(&self, combined: &Index) -> Result<git2::Oid> {
        let mut decided = Index::new()?;
        for entry in combined.iter().filter(|e| e.flags >> 12 & 3 == 0) {
            decided.add(&entry)?;
        }
        Ok(decided.write_tree_to(&self.repo)?)
    }

    /// Make the index hold these entries. The ones that stay keep what Git knows about their files.
    fn take_index(&self, combined: &Index) -> Result<()> {
        let mut index = self.repo.index()?;
        let key = |e: &IndexEntry| (e.path.clone(), e.flags >> 12 & 3);
        let mut wanted: BTreeMap<_, _> = combined.iter().map(|e| (key(&e), e)).collect();
        let now: Vec<IndexEntry> = index.iter().collect();
        // Files that this computer cannot have are marked as left out.
        let mut left = LeftOut::new();
        for entry in now {
            let same = wanted
                .get(&key(&entry))
                .is_some_and(|new| (new.id, new.mode) == (entry.id, entry.mode));
            if same {
                wanted.remove(&key(&entry));
            } else if self.path_here(&entry.path).is_none() {
                left.insert(entry.path, [None; 2]);
            } else {
                index.remove(&path_of(&entry.path), i32::from(entry.flags >> 12 & 3))?;
            }
        }
        for (_, entry) in wanted {
            if entry.flags >> 12 & 3 == 0 && self.path_here(&entry.path).is_none() {
                left.insert(entry.path, [None, Some((entry.id, entry.mode))]);
            } else {
                index.add(&entry)?;
            }
        }
        index.write()?;
        self.leave_out(&left, 1)
    }

    fn write_conflicts(
        &self,
        label: &str,
        branch: &str,
        source: &Commit,
        message: &str,
    ) -> Result<()> {
        let theirs = self.repo.find_annotated_commit(source.id())?;
        let mut options = CheckoutBuilder::new();
        options
            .safe()
            .allow_conflicts(true)
            .overwrite_ignored(false)
            .conflict_style_merge(true)
            .our_label(branch)?
            .their_label(label)?;
        self.repo.merge(
            &[&theirs],
            Some(&mut MergeOptions::new()),
            Some(&mut options),
        )?;
        fs::write(self.repo.path().join("MERGE_MSG"), format!("{message}\n"))?;
        Ok(())
    }

    /// The files of an unfinished merge that still need a person.
    pub fn conflicts(&self) -> Result<Vec<FileStatus>> {
        let mut files = self.files(true)?;
        files.retain(|f| f.conflict.is_some());
        Ok(files)
    }

    fn explain_conflicts(&self) -> Result<Error> {
        let open = self.conflicts()?;
        let names: Vec<String> = open
            .iter()
            .map(|f| plain(&f.path.to_string_lossy()))
            .collect();
        let designs = open.iter().filter(|f| f.design.is_some()).count();
        let large = self.open_large(&self.repo.index()?)?.len();
        let how = match (designs, designs == open.len()) {
            _ if large == open.len() => "Nobody can combine two versions of a large file. Choose one with trunk resolve FILE --mine or --cloud, or keep both with --both",
            _ if large > 0 => "Choose a version of each large file and each design with trunk resolve FILE --mine, --cloud or --both. Edit every other file so it holds what you want and run trunk resolve -- FILE",
            (0, _) => "Edit each file so it holds what you want, then run trunk resolve -- FILE",
            (_, true) => "The other version is beside yours, with its side in brackets. Settle each one with trunk resolve FILE --mine, --cloud or --both",
            (_, false) => "Edit each text file so it holds what you want and run trunk resolve -- FILE. For a design, the other version is beside yours: run trunk resolve FILE --mine, --cloud or --both",
        };
        Ok(Error::conflict(
            format!("Both sides changed {}. {how}, then trunk merge --continue. To go back to where you were, run trunk merge --abort.", name_a_few(&names)),
            names,
        ))
    }

    fn require_merge(&self) -> Result<()> {
        if self.is_merging() {
            return Ok(());
        }
        Err("There is no unfinished merge.".into())
    }

    /// Accept these files of a merge as they are now, including files that were deleted.
    pub fn resolve(&self, paths: &[PathBuf], take: Take) -> Result<()> {
        self.resolve_with(paths, take, &Task::quiet())
    }

    /// The same with progress. Large files take a while.
    pub fn resolve_with(&self, paths: &[PathBuf], take: Take, task: &Task) -> Result<()> {
        let _lock = self.lock()?;
        self.require_merge()?;
        let paths = &self.resolve_designs(paths, take, self.accept_losses)?[..];
        let paths = &self.resolve_large(paths, take, task)?[..];
        if paths.is_empty() {
            return Ok(());
        }
        if take != Take::AsItIs {
            return self.take_side(paths, take);
        }
        let open = self.conflicts()?;
        let mut files = Vec::new();
        for path in paths {
            let name = plain(&path.to_string_lossy());
            let plain_file = path.components().next().is_some()
                && path.components().all(|c| matches!(c, Component::Normal(_)))
                && !self.root().join(path).is_dir();
            if !plain_file {
                return Err(Error::usage(
                    "Name each file by its path from the project's folder.",
                ));
            }
            let Some(file) = open.iter().find(|f| f.path == *path) else {
                return Err(Error::usage(format!("{name} has no conflict to resolve.")));
            };
            let content = fs::read(self.root().join(path)).ok();
            if content.as_ref().is_some_and(|c| has_marks(c)) {
                return Err(Error::conflict(
                    format!("{name} still has both versions between <<<<<<< and >>>>>>> marks. Edit it first."),
                    vec![name],
                ));
            }
            let edit = if content.is_some() {
                Edit::Modified
            } else {
                Edit::Deleted
            };
            files.push(FileStatus {
                unstaged: Some(edit),
                ..file.clone()
            });
        }
        self.stage(&mut self.repo.index()?, &files, &Task::quiet())?;
        Ok(())
    }

    /// Take one side of an ordinary file as a whole, or both under two names.
    fn take_side(&self, paths: &[PathBuf], take: Take) -> Result<()> {
        let mut index = self.repo.index()?;
        for path in paths {
            let (mine, cloud) = (index.get_path(path, 2), index.get_path(path, 3));
            if mine.is_none() && cloud.is_none() {
                let name = plain(&path.to_string_lossy());
                return Err(Error::usage(format!("{name} has no conflict to resolve.")));
            }
            let (side, second) = match take {
                Take::Cloud => (cloud, None),
                // Where only one side still has the file, that one is all there is to keep.
                Take::Both if mine.is_none() => (cloud, None),
                Take::Both => (mine, cloud),
                _ => (mine, None),
            };
            index.conflict_remove(path)?;
            let mut written = Vec::new();
            let mut put = |index: &mut git2::Index, entry: git2::IndexEntry, path: &Path| {
                written.push(path.to_owned());
                if !place::fits(path) {
                    return index.add(&left_out(&bytes_of(path), entry.id, entry.mode));
                }
                index.add(&git2::IndexEntry {
                    flags: 0,
                    path: bytes_of(path),
                    ..entry
                })
            };
            let gone = side.is_none();
            if let Some(entry) = side {
                put(&mut index, entry, path)?;
            }
            if let Some(entry) = second {
                let beside = self.beside(&index, path);
                put(&mut index, entry, &beside)?;
            }
            index.write()?;
            if gone {
                crate::worktree::remove_file(self.root(), path)?;
            }
            if !written.is_empty() {
                let mut options = CheckoutBuilder::new();
                only(options.force(), &written)?;
                self.repo.checkout_index(None, Some(&mut options))?;
            }
            index.read(true)?;
        }
        Ok(())
    }

    /// A free name beside a file for the cloud's version of it: `notes (cloud).md`.
    pub(crate) fn beside(&self, index: &Index, path: &Path) -> PathBuf {
        let names = (1..).map(|n| {
            let mut name = path.file_stem().unwrap_or_default().to_owned();
            match n {
                1 => name.push(" (cloud)"),
                n => name.push(format!(" (cloud {n})")),
            }
            // The ending stays the last part, because it decides which program opens the file.
            if let Some(ending) = path.extension() {
                name.push(".");
                name.push(ending);
            }
            path.with_file_name(name)
        });
        let mut free = names.filter(|p| {
            index.get_path(p, 0).is_none() && self.root().join(p).symlink_metadata().is_err()
        });
        free.next().expect("numbers do not end")
    }

    pub fn finish_merge(&self) -> Result<Merged> {
        let _lock = self.lock()?;
        self.require_merge()?;
        let mut index = self.repo.index()?;
        if index.has_conflicts() {
            return Err(self.explain_conflicts()?);
        }
        if let Some(why) = self.committing_needs_git(&HOOKS)? {
            self.commit_with_git(why, &["--no-edit"])?;
        } else {
            let ours = self.head()?.expect("a merge starts from a revision");
            let heads = fs::read_to_string(self.repo.path().join("MERGE_HEAD"))?;
            let theirs = heads
                .lines()
                .map(|id| Ok(self.repo.find_commit(git2::Oid::from_str(id)?)?))
                .collect::<Result<Vec<_>>>()?;
            let parents: Vec<&Commit> = std::iter::once(&ours).chain(&theirs).collect();
            let message = fs::read(self.repo.path().join("MERGE_MSG")).unwrap_or_default();
            // Git adds the list of conflicts as comments, which belong to an editor and not to the history.
            let message = git2::message_prettify(&*String::from_utf8_lossy(&message), Some(b'#'))?;
            let message = if message.is_empty() {
                "Merge"
            } else {
                &message
            };
            let tree = self.repo.find_tree(index.write_tree()?)?;
            let (author, committer) = (self.author("author")?, self.author("committer")?);
            self.repo
                .commit(Some("HEAD"), &author, &committer, message, &tree, &parents)?;
            self.repo.cleanup_state()?;
        }
        Ok(Merged::Combined {
            commit: self.head()?.expect("just made").id().to_string(),
        })
    }

    /// Go back to the revision before the merge. Edits to files that the merge did not touch stay.
    pub fn abort_merge(&self) -> Result<()> {
        let _lock = self.lock()?;
        self.require_merge()?;
        let head = self.head()?.expect("a merge starts from a revision");
        let mut touched: BTreeSet<PathBuf> = self
            .conflicts()?
            .into_iter()
            .map(|f| f.design.map_or(f.path, PathBuf::from))
            .collect();
        let mut index = self.repo.index()?;
        let staged = self
            .repo
            .diff_tree_to_index(Some(&head.tree()?), Some(&index), None)?;
        for delta in staged.deltas() {
            touched.extend(delta.new_file().path_bytes().map(path_of));
        }
        drop(staged);
        let touched: Vec<PathBuf> = touched.into_iter().collect();
        if self.repo.path().join("MERGE_AUTOSTASH").exists()
            || self.needs_program_from(&head.tree()?, &touched)?
        {
            git::finish(
                self.git_on_files()?.args(["merge", "--abort"]),
                "A file filter in this project",
            )?;
            return self.catch_up(&Task::quiet());
        }
        for path in &touched {
            index.conflict_remove(path).ok();
        }
        index.write()?;
        self.forget_cloud_versions(|_| true)?;
        self.settle(&touched, Some(&head), &BTreeSet::new())?;
        self.repo.cleanup_state()?;
        index.read(true)?;
        let designs = self.apart(&touched, &[&head.tree()?]).0;
        self.restore_designs(
            &mut index,
            None,
            &designs
                .iter()
                .filter_map(|p| p.to_str())
                .map(str::to_owned)
                .collect(),
            &Task::quiet(),
        )?;
        self.catch_up(&Task::quiet())
    }
}

fn has_marks(content: &[u8]) -> bool {
    let starts = |mark: &[u8]| {
        content
            .split(|&b| b == b'\n')
            .any(|line| line.starts_with(mark))
    };
    starts(b"<<<<<<< ") && starts(b"=======") && starts(b">>>>>>> ")
}

/// Accept Windows separators from a person's shell.
pub(crate) fn project_path(given: &Path) -> PathBuf {
    given
        .components()
        .filter(|c| *c != Component::CurDir)
        .collect()
}
