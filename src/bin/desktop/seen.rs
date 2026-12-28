//! What the screens show of a project, read in one go and away from the interface.
use std::{
    collections::hash_map::DefaultHasher,
    fs,
    hash::{Hash, Hasher},
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};
use trunk::{
    cloud::{Changed, Comparison, Difference},
    history::Revision,
    project::Branch,
    worktree::{Edit, FileStatus},
    Error, Project,
};

#[derive(Clone)]
pub struct Seen {
    /// Changes when anything below may have.
    mark: u64,
    pub linked: Option<String>,
    /// None when a commit is checked out directly.
    pub branch: Option<String>,
    /// Whether there is a first commit.
    pub begun: bool,
    pub files: Vec<Item>,
    /// Files of an unfinished merge that still need a person. None when nothing is being merged.
    pub merging: Option<Vec<PathBuf>>,
    /// The other branch, when branches are merged and not this computer with the cloud.
    pub merging_with: Option<String>,
    pub beside: Option<Comparison>,
    pub branches: Vec<Branch>,
    pub shared: Vec<Branch>,
    /// The newest commits of the branch in the cloud.
    pub recent: Vec<Revision>,
    /// The commit that can still be taken back.
    pub undo: Option<Revision>,
    pub notes: Vec<String>,
    /// 3D models that wait for the converter.
    pub waiting: Option<trunk::engine::Waiting>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    New,
    Edited,
    Deleted,
}

/// A file that is not the same here and in the cloud.
#[derive(Clone, Debug)]
pub struct Item {
    pub path: PathBuf,
    pub design: Option<String>,
    pub changed: Changed,
    /// Edited here since the last commit.
    pub uncommitted: bool,
    pub here: State,
    pub cloud: State,
    pub combines: bool,
    pub words_here: Vec<String>,
    pub words_cloud: Vec<String>,
    pub author: Option<String>,
    pub date: Option<String>,
    pub commit: Option<String>,
    /// Which contents the version here and the one in the cloud have.
    pub contents: [Option<String>; 2],
    /// The bytes of the larger version. Some files are too large to read them only to look.
    pub size: u64,
}

impl Item {
    fn beside(file: Difference) -> Self {
        let state = |before: bool, after: bool| match (before, after) {
            (false, true) => State::New,
            (true, false) => State::Deleted,
            _ => State::Edited,
        };
        Self {
            here: state(file.cloud.is_some(), file.working.is_some()),
            cloud: state(file.committed.is_some(), file.cloud.is_some()),
            size: [&file.working, &file.committed, &file.cloud]
                .iter()
                .filter_map(|v| Some(v.as_ref()?.size))
                .max()
                .unwrap_or(0),
            contents: [file.working, file.cloud].map(|v| v.map(|v| v.oid)),
            path: file.path,
            design: file.design,
            changed: file.changed,
            uncommitted: file.uncommitted,
            combines: file.combines.unwrap_or(false),
            words_here: file.changes_here,
            words_cloud: file.changes_cloud,
            author: file.cloud_author,
            date: file.cloud_date,
            commit: file.cloud_commit,
        }
    }
    fn alone(root: &Path, file: FileStatus) -> Self {
        let here = match file.unstaged.or(file.staged) {
            Some(Edit::Untracked | Edit::Added) => State::New,
            Some(Edit::Deleted) => State::Deleted,
            _ => State::Edited,
        };
        let meta = root.join(&file.path).metadata().ok();
        Self {
            design: file.design,
            changed: Changed::Here,
            uncommitted: true,
            here,
            cloud: State::Edited,
            combines: false,
            words_here: Vec::new(),
            words_cloud: Vec::new(),
            author: None,
            date: None,
            commit: None,
            // Without the cloud nothing gives the contents a number, so the time of the file stands for it.
            contents: [
                meta.as_ref()
                    .map(|m| format!("{:?} {}", m.modified().ok(), m.len())),
                None,
            ],
            size: meta.map_or(0, |m| m.len()),
            path: file.path,
        }
    }
    /// Both sides changed it, and Trunk cannot combine the two by itself.
    pub fn needs_a_choice(&self) -> bool {
        self.changed == Changed::Both && !self.combines
    }
}

impl Seen {
    /// None when nothing changed since the look that gave `known`.
    pub fn read(root: &Path, known: Option<u64>) -> Result<Option<Self>, Error> {
        let project = Project::open(root)?;
        let edits = project.files(true)?;
        let mark = mark(project.root(), &edits);
        if known == Some(mark) {
            return Ok(None);
        }
        let linked = project.linked_project()?;
        let branch = project.current_branch()?;
        let merging = project.is_merging();
        let beside = match (&linked, &branch) {
            (Some(_), Some(_)) => Some(project.beside_cloud()?),
            _ => None,
        };
        let mut files: Vec<Item> = match &beside {
            Some(beside) => beside.files.iter().cloned().map(Item::beside).collect(),
            None => {
                let mut files: Vec<Item> = Vec::new();
                for edit in edits.iter().cloned() {
                    // A design can show in several files. One row stands for it.
                    let known =
                        edit.design.is_some() && files.iter().any(|f| f.design == edit.design);
                    if !known {
                        files.push(Item::alone(project.root(), edit));
                    }
                }
                files
            }
        };
        let theirs = beside.as_ref().and_then(|b| b.cloud_branch.as_ref());
        let recent = match theirs {
            Some(name) => project.log(Some(&format!("refs/remotes/trunk/{name}")), 40)?,
            None => Vec::new(),
        };
        files
            .sort_by_cached_key(|f| (!f.needs_a_choice(), f.path.to_string_lossy().to_lowercase()));
        Ok(Some(Self {
            merging: merging.then(|| {
                edits
                    .iter()
                    .filter(|f| f.conflict.is_some())
                    .map(|f| f.path.clone())
                    .collect()
            }),
            merging_with: merging.then(|| other_branch(project.root())).flatten(),
            begun: project.current_branch()?.is_none() || !project.log(None, 1)?.is_empty(),
            branches: project.branches()?,
            shared: project.shared_branches()?,
            recent,
            undo: project.can_undo()?,
            notes: project.status()?.notes,
            waiting: project.waiting_models()?,
            mark,
            linked,
            branch,
            files,
            beside,
        }))
    }
    pub fn mark(&self) -> u64 {
        self.mark
    }
    /// The last commit that this computer and the cloud both have.
    pub fn base(&self) -> Option<&str> {
        self.beside.as_ref()?.base.as_deref()
    }

    pub fn uncommitted(&self) -> impl Iterator<Item = &Item> {
        self.files.iter().filter(|f| f.uncommitted)
    }
    pub fn undecided(&self) -> impl Iterator<Item = &Item> {
        self.files.iter().filter(|f| f.needs_a_choice())
    }
    /// The branch on this computer has no counterpart in the cloud yet.
    pub fn unshared_branch(&self) -> bool {
        let Some(beside) = &self.beside else {
            return false;
        };
        beside.checked_at.is_some()
            && self.begun
            && beside.cloud_branch.as_ref() != Some(&beside.branch)
    }
    /// Whether this account may only look. Unknown until the cloud was asked once.
    pub fn read_only(&self) -> bool {
        self.beside.as_ref().is_some_and(|b| b.role == "viewer")
    }
}

/// The branch that an unfinished merge brings in, as the message of the merge says it.
fn other_branch(root: &Path) -> Option<String> {
    let message = fs::read_to_string(root.join(".git/MERGE_MSG")).ok()?;
    let from = message
        .lines()
        .next()?
        .strip_prefix("Merge ")?
        .rsplit_once(" into ")?
        .0;
    let from = from.strip_suffix(" from the cloud").unwrap_or(from);
    Some(
        from.trim_start_matches("branch ")
            .trim_matches('\'')
            .to_owned(),
    )
}

/// Cheap signs that the folder or its history changed: the list of edited files with their times, and the files in which
/// Git and Trunk keep branches.
fn mark(root: &Path, edits: &[FileStatus]) -> u64 {
    let mut mark = DefaultHasher::new();
    let mut stamp = |path: &Path| {
        let meta = path.symlink_metadata().ok();
        let time = meta
            .as_ref()
            .and_then(|m| m.modified().ok()?.duration_since(UNIX_EPOCH).ok());
        (time, meta.map(|m| m.len())).hash(&mut mark);
    };
    for edit in edits {
        stamp(&root.join(&edit.path));
    }
    let git = root.join(".git");
    for name in [
        "HEAD",
        "index",
        "packed-refs",
        "MERGE_HEAD",
        "config",
        "trunk/sync.json",
        "trunk/files.json",
    ] {
        stamp(&git.join(name));
    }
    let mut folders = vec![git.join("refs")];
    while let Some(folder) = folders.pop() {
        let mut inside: Vec<_> = fs::read_dir(&folder)
            .into_iter()
            .flatten()
            .flatten()
            .collect();
        inside.sort_by_key(|entry| entry.file_name());
        for entry in inside {
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                folders.push(entry.path());
            } else {
                stamp(&entry.path());
            }
        }
    }
    for edit in edits {
        (
            &edit.path,
            format!("{:?}{:?}{:?}", edit.staged, edit.unstaged, edit.conflict),
        )
            .hash(&mut mark);
    }
    mark.finish()
}
