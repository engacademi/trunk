//! The files a person edits: what changed, what the next revision will hold, and moving between revisions.
use crate::{
    error::{Error, Kind, Result},
    git,
    history::{find_renames, unless_like_a_drive},
    large::Grown,
    place,
    project::{plain, subject, valid_branch, Project, HEADS},
    session::Session,
    task::{Stage, Task},
    working_files::{in_the_way, is_scratch, left_out},
};
use git2::{
    build::CheckoutBuilder, AttrValue, CheckoutNotificationType, Commit, Delta, DiffOptions,
    ErrorClass, ErrorCode, Index, IndexEntry, IndexTime, ObjectType, Oid, Patch, Repository,
    Signature, StatusOptions, Tree,
};
use serde::{Deserialize, Serialize, Serializer};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::UNIX_EPOCH,
};
use trunk_large::{times::timed, LARGE};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Edit {
    Added,
    Modified,
    Deleted,
    Renamed,
    TypeChanged,
    Untracked,
}

/// What each side of a merge did to a file that needs a person.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Clash {
    BothModified,
    BothAdded,
    BothDeleted,
    DeletedHere,
    DeletedThere,
    AddedHere,
    AddedThere,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FileStatus {
    #[serde(serialize_with = "lossy")]
    pub path: PathBuf,
    /// Where a staged file was before it was renamed.
    #[serde(
        serialize_with = "lossy_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub old_path: Option<PathBuf>,
    /// What `trunk commit --staged` would record.
    pub staged: Option<Edit>,
    /// What changed since then. `trunk commit` records this too.
    pub unstaged: Option<Edit>,
    pub conflict: Option<Clash>,
    /// The design that this file shows, when it is not an ordinary file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub design: Option<String>,
}

/// What staging has to tell: folders that are Git repositories of their own, and words about designs.
#[derive(Default)]
pub(crate) struct Staged {
    pub nested: Vec<PathBuf>,
    pub notes: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Committed {
    pub branch: Option<String>,
    pub commit: String,
    pub subject: String,
    pub files: usize,
    pub insertions: usize,
    pub deletions: usize,
    /// Folders that are Git repositories of their own. Only their revision is recorded, not their files.
    #[serde(serialize_with = "lossy_list", skip_serializing_if = "Vec::is_empty")]
    pub nested: Vec<PathBuf>,
    /// What the person should know about designs that were read back from other programs' files.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
    /// The large files that are new or changed.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub large: Vec<Grown>,
}

pub(crate) fn lossy<S: Serializer>(path: &Path, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(&path.to_string_lossy())
}
pub(crate) fn lossy_option<S: Serializer>(path: &Option<PathBuf>, s: S) -> Result<S::Ok, S::Error> {
    path.as_ref().map(|p| p.to_string_lossy()).serialize(s)
}
fn lossy_list<S: Serializer>(paths: &[PathBuf], s: S) -> Result<S::Ok, S::Error> {
    s.collect_seq(paths.iter().map(|p| p.to_string_lossy()))
}

/// A path as Git stores it. On Unix that is any bytes, elsewhere it is Unicode.
pub(crate) fn path_of(bytes: &[u8]) -> PathBuf {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        PathBuf::from(std::ffi::OsStr::from_bytes(bytes))
    }
    #[cfg(not(unix))]
    PathBuf::from(place::tame(bytes))
}

/// Written before the working copy moves to another revision and removed afterwards. If Trunk is stopped in
/// between, the next command finishes the move instead of showing someone else's work as local changes.
#[derive(Serialize, Deserialize)]
struct Move {
    from: Option<String>,
    to: String,
    branch: String,
    reason: String,
    /// Files of the new revision that were in the folder already, as Git names them. Taking the move back leaves them there.
    #[serde(default)]
    there: Vec<Vec<u8>>,
}

/// What differs between two revisions.
#[derive(Default)]
struct Changes {
    /// The files that this computer can have.
    paths: Vec<PathBuf>,
    /// The others as Git names them, with what each of the two revisions has there.
    left_out: LeftOut,
    /// The name of a file that no computer can have in a project.
    bad: Option<String>,
}
pub(crate) type LeftOut = BTreeMap<Vec<u8>, [Option<(Oid, u32)>; 2]>;
const MOVE: &str = "update.json";
const RULES: &str = ".gitattributes";
/// Hooks that may have a say when a revision is made.
pub(crate) const HOOKS: [&str; 5] = [
    "pre-commit",
    "prepare-commit-msg",
    "commit-msg",
    "post-commit",
    "reference-transaction",
];

impl FileStatus {
    /// Whether one of these files or folders names this file, or the design it shows.
    fn is_within(&self, paths: &[PathBuf]) -> bool {
        paths.iter().any(|p| {
            self.path.starts_with(p)
                || self
                    .design
                    .as_ref()
                    .is_some_and(|d| Path::new(d).starts_with(p))
        })
    }

    /// The two letters of `git status --short`.
    pub fn code(&self) -> [char; 2] {
        if let Some(conflict) = self.conflict {
            return match conflict {
                Clash::BothModified => ['U', 'U'],
                Clash::BothAdded => ['A', 'A'],
                Clash::BothDeleted => ['D', 'D'],
                Clash::DeletedHere => ['D', 'U'],
                Clash::DeletedThere => ['U', 'D'],
                Clash::AddedHere => ['A', 'U'],
                Clash::AddedThere => ['U', 'A'],
            };
        }
        if self.unstaged == Some(Edit::Untracked) {
            return ['?', '?'];
        }
        [self.staged, self.unstaged].map(|edit| match edit {
            None => ' ',
            Some(Edit::Added) => 'A',
            Some(Edit::Modified) => 'M',
            Some(Edit::Deleted) => 'D',
            Some(Edit::Renamed) => 'R',
            Some(Edit::TypeChanged) => 'T',
            Some(Edit::Untracked) => '?',
        })
    }
}

impl Project {
    /// Every changed file. `each` lists the files inside new folders one by one, without looking for renames.
    pub fn files(&self, each: bool) -> Result<Vec<FileStatus>> {
        self.in_working_files(self.scan(each, None)?)
    }

    pub(crate) fn scan(&self, each: bool, only: Option<&[PathBuf]>) -> Result<Vec<FileStatus>> {
        self.with_large(self.scan_ordinary(each, only)?, only)
    }

    fn scan_ordinary(&self, each: bool, only: Option<&[PathBuf]>) -> Result<Vec<FileStatus>> {
        if self.rules_edited()? {
            // Asked first: libgit2 would record files as unchanged that the new rules change.
            if let Ok(files) = self.scan_with_git(each, only) {
                return Ok(files);
            }
        }
        if let Some(repo) = self.with_written_files()? {
            let files = self.scan_in(&repo, each, only)?;
            let staged = |edit| files.iter().any(|f| f.staged == Some(edit));
            if each || !(staged(Edit::Added) && staged(Edit::Deleted)) {
                return Ok(files); // nothing here can have been renamed
            }
        }
        self.scan_in(&self.repo, each, only)
    }

    fn scan_in(
        &self,
        repo: &Repository,
        each: bool,
        only: Option<&[PathBuf]>,
    ) -> Result<Vec<FileStatus>> {
        let ours = std::ptr::eq(repo, &self.repo);
        let mut options = StatusOptions::new();
        options
            .include_untracked(true)
            .recurse_untracked_dirs(each)
            .renames_head_to_index(!each && ours)
            .update_index(ours);
        if let Some(paths) = only.filter(|paths| !paths.iter().any(|p| p.as_os_str().is_empty())) {
            options.disable_pathspec_match(true);
            for path in paths {
                options.pathspec(path)?;
            }
        }
        // Remembering file times makes the next look fast. A read-only folder, or another program that holds the
        // index, only means it cannot be remembered.
        let found = match repo.statuses(Some(&mut options)) {
            Err(e)
                if matches!(
                    e.class(),
                    ErrorClass::Os | ErrorClass::Index | ErrorClass::Filesystem
                ) =>
            {
                repo.statuses(Some(options.update_index(false)))
            }
            found => found,
        }
        .map_err(|e| unreadable(e, self.root()))?;
        let index = self.repo.index()?;
        let (mut files, mut new) = (Vec::new(), Vec::new());
        for entry in found.iter() {
            let (path, state) = (path_of(entry.path_bytes()), entry.status());
            let mut file = FileStatus {
                path,
                old_path: None,
                staged: None,
                unstaged: None,
                conflict: None,
                design: None,
            };
            if state.is_conflicted() {
                file.conflict = Some(clash(&index, &file.path)?);
                files.push(file);
                continue;
            }
            file.staged = match () {
                _ if state.is_index_new() => Some(Edit::Added),
                _ if state.is_index_modified() => Some(Edit::Modified),
                _ if state.is_index_deleted() => Some(Edit::Deleted),
                _ if state.is_index_renamed() => Some(Edit::Renamed),
                _ if state.is_index_typechange() => Some(Edit::TypeChanged),
                _ => None,
            };
            if file.staged == Some(Edit::Renamed) {
                let old = entry
                    .head_to_index()
                    .and_then(|d| d.old_file().path_bytes().map(path_of));
                let now = entry
                    .head_to_index()
                    .and_then(|d| d.new_file().path_bytes().map(path_of));
                (file.path, file.old_path) = (now.unwrap_or(file.path), old);
            }
            file.unstaged = match () {
                _ if state.is_wt_modified() => Some(Edit::Modified),
                _ if state.is_wt_deleted() => Some(Edit::Deleted),
                _ if state.is_wt_typechange() => Some(Edit::TypeChanged),
                _ => None,
            };
            if state.is_wt_new() {
                new.push(FileStatus {
                    staged: None,
                    unstaged: Some(Edit::Untracked),
                    ..file.clone()
                });
            }
            if file.staged.is_some() || file.unstaged.is_some() {
                files.push(file);
            }
        }
        for file in &files {
            // libgit2 compared the raw bytes of a file whose stored form only its program can make.
            if file.unstaged == Some(Edit::Modified) && self.needs_program(&file.path)? {
                return self.scan_with_git(each, only);
            }
        }
        files.sort_by(|a, b| a.path.cmp(&b.path));
        files.append(&mut new);
        Ok(files)
    }

    /// The installed Git, for work on the files of this project. Most builds of it look at whole seconds, so a file
    /// that was saved twice within one looks unchanged to them once libgit2, which sees the difference, has written
    /// the index again. A size that cannot be right makes Git read the file.
    pub(crate) fn git_on_files(&self) -> Result<Command> {
        let mut index = self.repo.index()?;
        index.read(false)?;
        let saved_twice: Vec<IndexEntry> = index
            .iter()
            .filter(|entry| {
                let file = self.root().join(path_of(&entry.path)).symlink_metadata();
                let time = file.and_then(|meta| meta.modified()).ok();
                time.and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .is_some_and(|t| {
                        t.as_secs() as i32 == entry.mtime.seconds()
                            && t.subsec_nanos() != entry.mtime.nanoseconds()
                    })
            })
            .map(|entry| IndexEntry {
                file_size: 0,
                ..entry
            })
            .collect();
        if !saved_twice.is_empty() {
            saved_twice.iter().try_for_each(|entry| index.add(entry))?;
            index.write()?;
        }
        Ok(git::git_command(self.root()))
    }

    fn scan_with_git(&self, each: bool, only: Option<&[PathBuf]>) -> Result<Vec<FileStatus>> {
        let mode = if each {
            "--untracked-files=all"
        } else {
            "--untracked-files=normal"
        };
        let names = if each {
            "--no-renames"
        } else {
            "--find-renames"
        };
        let out = git::finish(
            self.git_on_files()?
                .args(["status", "--porcelain=v1", "-z", mode, names]),
            "A file filter in this project",
        )?;
        let mut fields = out.split(|&b| b == 0).filter(|f| !f.is_empty());
        let mut files = Vec::new();
        while let Some(record) = fields.next() {
            if record.len() < 4 {
                return Err("Git returned a change that Trunk cannot read.".into());
            }
            let edit = |letter| match letter {
                b'A' => Some(Edit::Added),
                b'M' => Some(Edit::Modified),
                b'D' => Some(Edit::Deleted),
                b'R' | b'C' => Some(Edit::Renamed),
                b'T' => Some(Edit::TypeChanged),
                b'?' => Some(Edit::Untracked),
                _ => None,
            };
            let conflict = match &record[..2] {
                b"UU" => Some(Clash::BothModified),
                b"AA" => Some(Clash::BothAdded),
                b"DD" => Some(Clash::BothDeleted),
                b"DU" => Some(Clash::DeletedHere),
                b"UD" => Some(Clash::DeletedThere),
                b"AU" => Some(Clash::AddedHere),
                b"UA" => Some(Clash::AddedThere),
                _ => None,
            };
            let renamed = matches!(record[0], b'R' | b'C');
            files.push(FileStatus {
                path: path_of(&record[3..]),
                old_path: if renamed {
                    fields.next().map(path_of)
                } else {
                    None
                },
                staged: edit(record[0]).filter(|e| *e != Edit::Untracked && conflict.is_none()),
                unstaged: edit(record[1]).filter(|_| conflict.is_none()),
                conflict,
                design: None,
            });
        }
        files.retain(|f| only.is_none_or(|paths| paths.iter().any(|p| f.path.starts_with(p))));
        Ok(files)
    }

    /// Whether this file's stored form is made by a program named in Git's configuration, or by a change of text
    /// encoding. libgit2 does neither, so the installed Git must handle the file.
    fn needs_program(&self, path: &Path) -> Result<bool> {
        let read = |name: &str| self.repo.get_attr_bytes(path, name, Default::default());
        if let AttrValue::Bytes(name) = AttrValue::always_bytes(read("filter")?) {
            if self.filter_configured(&String::from_utf8_lossy(name))? {
                return Ok(true);
            }
        }
        Ok(matches!(
            AttrValue::always_bytes(read("working-tree-encoding")?),
            AttrValue::Bytes(_)
        ))
    }

    /// Whether a .gitattributes file was edited and not staged. libgit2 then mixes the old rules with the new ones,
    /// where Git uses only the new.
    fn rules_edited(&self) -> Result<bool> {
        let index = self.repo.index()?;
        let mut rules = index.iter().filter(|entry| {
            let name = entry.path.strip_suffix(RULES.as_bytes());
            name.is_some_and(|folder| folder.is_empty() || folder.ends_with(b"/"))
        });
        Ok(rules.any(|entry| {
            let path = self.root().join(path_of(&entry.path));
            // When the file is gone, both use the staged rules.
            Oid::hash_file(ObjectType::Blob, path).is_ok_and(|now| now != entry.id)
        }))
    }

    /// Whether the stored form of this file differs from its bytes on disk.
    pub(crate) fn is_converted(&self, path: &Path) -> Result<bool> {
        for name in ["text", "eol", "crlf", "ident"] {
            let value = self.repo.get_attr_bytes(path, name, Default::default())?;
            if !matches!(
                AttrValue::always_bytes(value),
                AttrValue::Unspecified | AttrValue::False
            ) {
                return Ok(true);
            }
        }
        Ok(self
            .repo
            .config()?
            .get_entry("core.autocrlf")
            .is_ok_and(|e| e.value_bytes() != b"false")
            || self.needs_program(path)?)
    }

    fn filter_configured(&self, name: &str) -> Result<bool> {
        let config = self.repo.config()?;
        Ok(["clean", "smudge", "process"]
            .iter()
            .any(|kind| config.get_entry(&format!("filter.{name}.{kind}")).is_ok()))
    }

    /// The same question for files that are about to be written, whose rules are in the revision they come from.
    pub(crate) fn needs_program_from(&self, tree: &Tree, paths: &[PathBuf]) -> Result<bool> {
        let mut seen = BTreeSet::new();
        for path in paths {
            for folder in path.ancestors().skip(1) {
                if !seen.insert(folder.to_owned()) {
                    break; // its parents were looked at too
                }
                let entry = tree.get_path(&folder.join(RULES)).ok();
                let entry = entry.filter(|entry| entry.kind() == Some(ObjectType::Blob));
                let Some(entry) = entry else {
                    continue;
                };
                let rules = self.repo.find_blob(entry.id())?;
                let rules = String::from_utf8_lossy(rules.content());
                for word in rules
                    .lines()
                    .filter(|l| !l.starts_with('#'))
                    .flat_map(str::split_whitespace)
                {
                    if word.starts_with("working-tree-encoding=") {
                        return Ok(true);
                    }
                    if let Some(name) = word.strip_prefix("filter=") {
                        if self.filter_configured(name)? {
                            return Ok(true);
                        }
                    }
                }
            }
        }
        for path in paths {
            if self.needs_program(path)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub fn is_merging(&self) -> bool {
        self.repo.path().join("MERGE_HEAD").exists()
    }

    pub(crate) fn require_clean(&self, before: &str) -> Result<()> {
        let files = self.files(false)?;
        if files.is_empty() {
            return Ok(());
        }
        let names: Vec<String> = files
            .iter()
            .map(|f| plain(&f.path.to_string_lossy()))
            .collect();
        Err(Error::conflict(
            format!(
                "You have local changes in {}. Commit them, or shelve them with trunk stash push -m TEXT, before you {before}.",
                name_a_few(&names)
            ),
            names,
        ))
    }

    /// Stage these files or folders for the next revision, including deletions.
    pub fn add(&self, paths: &[PathBuf]) -> Result<Vec<String>> {
        self.add_with(paths, &Task::quiet())
    }

    /// The same with progress. Large files take a while.
    pub fn add_with(&self, paths: &[PathBuf], task: &Task) -> Result<Vec<String>> {
        let _lock = self.lock()?;
        if self.is_merging() {
            return Err(Error::new(
                Kind::Conflict,
                "Use trunk resolve for files in an unfinished merge.",
            ));
        }
        let mut files = self.in_working_files(self.scan(true, Some(paths))?)?;
        files.retain(|f| f.is_within(paths));
        let designs = self.designs_at(paths);
        let mut index = self.repo.index()?;
        // Nobody is offered what other programs leave. Whoever names such a file means it.
        for path in paths {
            let there = is_scratch(path) && self.root().join(path).is_file();
            if there && index.get_path(path, 0).is_none() && !files.iter().any(|f| f.path == *path)
            {
                files.push(FileStatus {
                    path: path.clone(),
                    old_path: None,
                    staged: None,
                    unstaged: Some(Edit::Untracked),
                    conflict: None,
                    design: None,
                });
            }
        }
        for path in paths {
            let tracked = path.as_os_str().is_empty()
                || !designs.is_empty()
                || index.get_path(path, 0).is_some()
                || files.iter().any(|f| f.path.starts_with(path))
                || self.root().join(path).is_dir();
            if !tracked {
                let name = plain(&path.to_string_lossy());
                return Err(if self.root().join(path).symlink_metadata().is_err() {
                    Error::new(Kind::NotFound, format!("There is no file called {name}."))
                } else {
                    format!(
                        "{name} is ignored by a .gitignore file. Change that file to record it."
                    )
                    .into()
                });
            }
        }
        self.stage(&mut index, &files, task)
            .map(|staged| staged.notes)
    }

    /// Record files as they are, although Trunk made them from designs. The designs then show under another name.
    pub fn add_as_is(&self, paths: &[PathBuf], task: &Task) -> Result<()> {
        let _lock = self.lock()?;
        self.not_merging()?;
        if let Some(other) = paths.iter().find(|p| !self.root().join(p).is_file()) {
            return Err(Error::new(
                Kind::NotFound,
                format!(
                    "There is no file called {}.",
                    plain(&other.to_string_lossy())
                ),
            ));
        }
        self.add_plain(paths, task)
    }

    pub(crate) fn stage(
        &self,
        index: &mut Index,
        files: &[FileStatus],
        task: &Task,
    ) -> Result<Staged> {
        let mut staged = Staged::default();
        let ledger = self.ledger();
        let (shown, ordinary): (Vec<_>, Vec<_>) = files
            .iter()
            .filter(|f| f.unstaged.is_some())
            .partition(|f| f.design.as_ref().is_some_and(|d| ledger.converts(d)));
        let new: Vec<PathBuf> = ordinary
            .iter()
            .filter(|f| f.unstaged == Some(Edit::Untracked) && f.design.is_none())
            .map(|f| f.path.clone())
            .collect();
        // First what takes long and can be stopped. The index is as it was until all of it is done.
        let here = |f: &&&FileStatus| f.unstaged != Some(Edit::Deleted);
        let large = ordinary.iter().filter(here).map(|f| f.path.clone());
        let large: Vec<PathBuf> = large.filter(|path| self.is_large_now(path)).collect();
        let mut boxed = self.box_large(index, &large, task)?;
        let mut designs: BTreeSet<String> = shown.iter().filter_map(|f| f.design.clone()).collect();
        designs.extend(self.designs_joined(&new));
        let absorbed = if designs.is_empty() {
            Vec::new()
        } else {
            self.stage_designs(index, &designs, &new, self.accept_losses, &mut staged.notes)?
        };
        let ordinary: Vec<_> = ordinary
            .into_iter()
            .filter(|f| !absorbed.contains(&f.path) && !large.contains(&f.path))
            .collect();
        boxed.leave_out(&absorbed);
        staged.nested = timed("save small files", || self.stage_plain(index, &ordinary))?;
        let ordinary: Vec<PathBuf> = ordinary.iter().map(|f| f.path.clone()).collect();
        self.stage_large(index, boxed, &ordinary)?;
        Ok(staged)
    }

    /// Returns the folders that are Git repositories of their own.
    fn stage_plain(&self, index: &mut Index, files: &[&FileStatus]) -> Result<Vec<PathBuf>> {
        let mut nested = Vec::new();
        let (gone, written): (Vec<_>, Vec<_>) = files
            .iter()
            .copied()
            .partition(|f| f.unstaged == Some(Edit::Deleted));
        let mut replaced = Vec::new();
        for file in &written {
            if file.unstaged == Some(Edit::TypeChanged)
                || self.keeps_line_endings_by_mistake(index, &file.path)?
            {
                replaced.push(*file);
            }
        }
        let programs = written
            .iter()
            .map(|f| self.needs_program(&f.path))
            .collect::<Result<Vec<_>>>()?
            .contains(&true);
        // Deletions first: a file may have become a folder with the same name, or the other way round.
        let is_rules = |f: &&FileStatus| f.path.file_name() == Some(RULES.as_ref());
        for file in gone.iter().copied().chain(replaced) {
            index.remove_path(&file.path)?;
        }
        // Rules next, because the new ones decide how the others are stored.
        for file in written.iter().copied().filter(is_rules) {
            index.add_path(&file.path)?;
        }
        let mut by_git = false;
        if programs || self.rules_edited()? {
            index.write()?;
            let names: Vec<u8> = written
                .iter()
                .flat_map(|f| [&bytes_of(&f.path)[..], b"\0"].concat())
                .collect();
            let mut command = self.git_on_files()?;
            command.args(["add", "--pathspec-from-file=-", "--pathspec-file-nul"]);
            by_git = match git::feed(&mut command, "A file filter in this project", &names) {
                Err(e) if e.kind() == Kind::NeedsGit && !programs => false,
                done => done.map(|_| true)?,
            };
            index.read(true)?;
        }
        for file in written.iter().filter(|_| !by_git) {
            if self.root().join(&file.path).join(".git").exists() {
                nested.push(file.path.clone());
            }
            index
                .add_path(&file.path)
                .map_err(|e| unreadable(e, &self.root().join(&file.path)))?;
        }
        index.write()?;
        Ok(nested)
    }

    /// The edits since the last staging, or the staged ones, as a patch. Stops after `limit` bytes and says so.
    pub fn diff(&self, staged: bool, limit: usize) -> Result<(String, bool)> {
        let mut options = DiffOptions::new();
        options.max_size(LARGE as i64);
        let crowd = if staged {
            None
        } else {
            self.with_written_files()?
        };
        let mut diff = if staged {
            let tree = self.head()?.map(|c| c.tree()).transpose()?;
            self.repo
                .diff_tree_to_index(tree.as_ref(), None, Some(&mut options))?
        } else {
            crowd
                .as_ref()
                .unwrap_or(&self.repo)
                .diff_index_to_workdir(None, Some(&mut options))?
        };
        find_renames(&mut diff)?;
        let (mut text, clipped) = self.print(&diff, limit)?;
        text.push_str(&self.describe_changes(staged)?);
        Ok((text, clipped))
    }

    /// The lines of a design would mean nothing to a person, so its changes are said in words.
    fn describe_changes(&self, staged: bool) -> Result<String> {
        let mut text = self.describe_large(staged)?;
        if !self.converts() {
            return Ok(text);
        }
        let (ledger, index) = (self.ledger(), self.repo.index()?);
        let head = self.head()?.map(|c| c.tree()).transpose()?;
        let mut seen = BTreeSet::new();
        let changed = |f: &&FileStatus| {
            if staged {
                f.staged.is_some()
            } else {
                f.unstaged.is_some_and(|e| e != Edit::Untracked)
            }
        };
        for file in self.files(true)?.iter().filter(changed) {
            let Some(master) = file.design.as_ref().filter(|m| seen.insert((*m).clone())) else {
                continue;
            };
            let saved = index.get_path(Path::new(master), 0).map(|e| e.id);
            let before = head
                .as_ref()
                .and_then(|t| t.get_path(Path::new(master)).ok())
                .map(|e| e.id());
            let lines = match if staged {
                Ok(saved)
            } else {
                self.design_now(master)
            } {
                Ok(now) => {
                    self.describe_design(&ledger, master, if staged { before } else { saved }, now)
                }
                Err(e) => vec![e.message().to_owned()],
            };
            text.push_str(&format!("{}\n", plain(&file.path.to_string_lossy())));
            lines
                .iter()
                .for_each(|line| text.push_str(&format!("  {line}\n")));
        }
        Ok(text)
    }

    /// Under `text=auto`, a file whose last version had Windows line endings keeps them. For libgit2 any carriage
    /// return in the last version is enough, even in a binary file. Git wants text, and so does this. Without the
    /// old entry, libgit2 decides from the new contents alone.
    fn keeps_line_endings_by_mistake(&self, index: &Index, path: &Path) -> Result<bool> {
        let rule = self.repo.get_attr_bytes(path, "text", Default::default())?;
        let (Some(b"auto"), Some(entry)) = (rule, index.get_path(path, 0)) else {
            return Ok(false);
        };
        let Ok(before) = self.repo.find_blob(entry.id) else {
            return Ok(false);
        };
        Ok(before.content().contains(&b'\r') && !is_windows_text(before.content()))
    }

    /// Take these files or folders out of the next revision. The files themselves stay as they are.
    pub fn unstage(&self, paths: &[PathBuf]) -> Result<()> {
        let _lock = self.lock()?;
        if self.is_merging() {
            return Err(Error::new(
                Kind::Conflict,
                "Use trunk resolve for files in an unfinished merge.",
            ));
        }
        let tree = self.head()?.map(|c| c.tree()).transpose()?;
        let mut index = self.repo.index()?;
        let within = |path: &Path| paths.iter().any(|p| path.starts_with(p));
        let files = self
            .files(false)?
            .into_iter()
            .filter(|f| f.staged.is_some() && f.is_within(paths));
        let designs: BTreeSet<String> = files.filter_map(|f| f.design).collect();
        if !designs.is_empty() {
            self.unstage_designs(&mut index, tree.as_ref(), &designs)?;
        }
        let staged: Vec<PathBuf> = self
            .repo
            .diff_tree_to_index(tree.as_ref(), Some(&index), None)?
            .deltas()
            .filter_map(|d| d.new_file().path_bytes().map(path_of))
            .collect();
        for path in paths {
            let known = path.as_os_str().is_empty()
                || !designs.is_empty()
                || self.root().join(path).symlink_metadata().is_ok()
                || staged.iter().any(|s| s.starts_with(path));
            if !known {
                let name = plain(&path.to_string_lossy());
                return Err(Error::new(
                    Kind::NotFound,
                    format!("There is no file called {name}."),
                ));
            }
        }
        let staged: Vec<PathBuf> = staged
            .into_iter()
            .filter(|s| within(s) && !s.to_str().is_some_and(|s| designs.contains(s)))
            .collect();
        for path in &staged {
            match tree.as_ref().and_then(|t| t.get_path(path).ok()) {
                Some(entry) => index.add(&IndexEntry {
                    ctime: IndexTime::new(0, 0),
                    mtime: IndexTime::new(0, 0),
                    dev: 0,
                    ino: 0,
                    mode: entry.filemode() as u32,
                    uid: 0,
                    gid: 0,
                    file_size: 0,
                    id: entry.id(),
                    flags: 0,
                    flags_extended: 0,
                    path: bytes_of(path),
                })?,
                None => index.remove_path(path)?,
            }
        }
        index.write()?;
        self.note_cards(&mut index, &staged)
    }

    /// Put files back as they were staged, or as they are in `source`. This discards edits.
    pub fn restore(&self, source: Option<&str>, paths: &[PathBuf]) -> Result<()> {
        self.restore_with(source, paths, &Task::quiet())
    }

    /// The same with progress. When the contents of a large file are only in the cloud, nothing changes, and the error has
    /// the code `large::ONLY_IN_CLOUD`.
    pub fn restore_with(&self, source: Option<&str>, paths: &[PathBuf], task: &Task) -> Result<()> {
        let _lock = self.lock()?;
        self.not_merging()?;
        let commit = source.map(|name| self.revision(name)).transpose()?;
        let tree = commit.as_ref().map(|c| c.tree()).transpose()?;
        let mut index = self.repo.index()?;
        let large = self.restore_large(tree.as_ref(), paths, task)?;
        let mut designs = self.designs_at(paths);
        let gone = tree
            .as_ref()
            .map(|t| self.only_in(t, paths))
            .transpose()?
            .unwrap_or_default();
        let (gone_designs, gone) = self.apart(&gone, tree.iter().collect::<Vec<_>>().as_slice());
        designs.extend(
            gone_designs
                .iter()
                .filter_map(|p| p.to_str())
                .map(str::to_owned),
        );
        if let Some(tree) = &tree {
            for path in paths {
                designs.extend(self.design_file(tree, path)?.map(|(master, _, _)| master));
            }
        }
        if !designs.is_empty() {
            self.restore_designs(&mut index, tree.as_ref(), &designs, &Task::quiet())?;
        }
        let tracked: Vec<PathBuf> = index
            .iter()
            .map(|e| path_of(&e.path))
            .filter(|p| !p.to_str().is_some_and(|p| designs.contains(p)))
            .collect();
        let tracked = self.apart(&tracked, &[]).1;
        for path in paths {
            let found = path.as_os_str().is_empty()
                || !designs.is_empty()
                || large.iter().any(|done| done.starts_with(path))
                || tracked.iter().any(|t| t.starts_with(path))
                || tree.as_ref().is_some_and(|t| t.get_path(path).is_ok());
            if !found {
                let name = plain(&path.to_string_lossy());
                return Err(Error::new(
                    Kind::NotFound,
                    format!("Trunk has no saved version of {name}."),
                ));
            }
        }
        let inside: Vec<PathBuf> = tracked
            .into_iter()
            .filter(|t| paths.iter().any(|p| t.starts_with(p)) && !large.contains(t))
            .collect();
        let gone: Vec<PathBuf> = gone.into_iter().filter(|g| !large.contains(g)).collect();
        let programs = match &tree {
            Some(tree) => self.needs_program_from(tree, &inside)?,
            None => inside
                .iter()
                .map(|p| self.needs_program(p))
                .collect::<Result<Vec<_>>>()?
                .contains(&true),
        };
        if programs {
            let mut command = self.git_on_files()?;
            command.args(["restore", "--worktree"]);
            if let Some(commit) = &commit {
                command.arg("--source").arg(commit.id().to_string());
            }
            let everything = [PathBuf::from(".")];
            // Git would write the cards. It gets the other files by name.
            let others: Vec<PathBuf> = inside.iter().chain(&gone).cloned().collect();
            let paths = match () {
                _ if !large.is_empty() => &others[..],
                _ if paths.iter().any(|p| p.as_os_str().is_empty()) => &everything[..],
                _ => paths,
            };
            if paths.is_empty() {
                return Ok(());
            }
            git::finish(
                command.arg("--").args(paths),
                "A file filter in this project",
            )?;
            return Ok(());
        }
        let chosen: Vec<&PathBuf> = inside.iter().chain(&gone).collect();
        if chosen.is_empty() {
            return Ok(());
        }
        let mut options = CheckoutBuilder::new();
        only(options.force().update_index(false), chosen)?;
        match &tree {
            Some(tree) => {
                self.repo
                    .checkout_tree(tree.as_object(), Some(&mut options))?;
                // A tracked file that the revision does not have goes away, as in `git restore --source`.
                for path in inside.iter().filter(|p| tree.get_path(p).is_err()) {
                    remove_file(self.root(), path)?;
                }
            }
            None => self.repo.checkout_index(None, Some(&mut options))?,
        }
        Ok(())
    }

    /// Files of a revision under these paths that are not in the index.
    fn only_in(&self, tree: &Tree, paths: &[PathBuf]) -> Result<Vec<PathBuf>> {
        let diff = self.repo.diff_tree_to_index(Some(tree), None, None)?;
        let found = diff
            .deltas()
            .filter(|d| d.status() == Delta::Deleted)
            .filter_map(|d| d.old_file().path_bytes().map(path_of));
        Ok(found
            .filter(|f| paths.iter().any(|p| f.starts_with(p)))
            .collect())
    }

    /// Record every change in the project as one revision.
    pub fn commit(&self, message: &str) -> Result<Committed> {
        self.commit_with(message, &Task::quiet())
    }

    /// The same with progress. Large files take a while, and until they are saved the work can be stopped.
    pub fn commit_with(&self, message: &str, task: &Task) -> Result<Committed> {
        let _lock = self.lock()?;
        self.not_merging()?;
        if message.trim().is_empty() {
            return Err(Error::usage(
                "Describe the revision, as in trunk commit -m \"Wider bore\".",
            ));
        }
        let files = timed("look for changes", || self.files(true))?;
        let copies = self.changed_copies()?;
        self.author("author")?;
        if files.is_empty() {
            return Err(match copies.as_slice() {
                [] => "There is nothing to save. Your files match the last revision.".into(),
                copies => copies.join(" ").into(),
            });
        }
        let staged = self.stage(&mut self.repo.index()?, &files, task)?;
        self.card_staged(task)?;
        let mut done = self.record(message)?;
        (done.nested, done.notes) = (staged.nested, [staged.notes, copies].concat());
        timed("follow the revision", || self.catch_up(&Task::quiet()))?;
        Ok(done)
    }

    /// Record only what was staged.
    pub fn commit_staged(&self, message: &str) -> Result<Committed> {
        let _lock = self.lock()?;
        self.not_merging()?;
        if message.trim().is_empty() {
            return Err(Error::usage(
                "Describe the revision, as in trunk commit --staged -m \"Wider bore\".",
            ));
        }
        self.card_staged(&Task::quiet())?;
        self.record(message)
    }

    /// Whether the installed Git must make the revision: it runs hooks and signs, and libgit2 does neither.
    pub(crate) fn committing_needs_git(
        &self,
        hooks: &[&'static str],
    ) -> Result<Option<&'static str>> {
        if self.hook(hooks)?.is_some() {
            return Ok(Some("This project's Git hook"));
        }
        if self.switched_on("commit.gpgSign")? {
            return Ok(Some("Signing revisions"));
        }
        let config = self.repo.config()?;
        let unusual = config.get_entry("commit.cleanup").is_ok()
            || config
                .get_string("i18n.commitEncoding")
                .is_ok_and(|e| !e.eq_ignore_ascii_case("utf-8"));
        Ok(unusual.then_some("This Git configuration"))
    }

    pub(crate) fn record(&self, message: &str) -> Result<Committed> {
        let mut index = self.repo.index()?;
        let parent = self.head()?;
        let tree = timed("write folders", || index.write_tree())?;
        let tree = self.repo.find_tree(tree)?;
        if parent
            .as_ref()
            .map_or(tree.is_empty(), |p| p.tree_id() == tree.id())
        {
            return Err("Nothing is staged. Choose files with trunk add FILE, or save every change with trunk commit -m TEXT.".into());
        }
        if let Some(why) = self.committing_needs_git(&HOOKS)? {
            self.commit_with_git(why, &["-m", message])?;
        } else {
            let (author, committer) = (self.author("author")?, self.author("committer")?);
            let message = git2::message_prettify(message, None)?;
            let parents: Vec<&Commit> = parent.iter().collect();
            self.repo
                .commit(Some("HEAD"), &author, &committer, &message, &tree, &parents)?;
        }
        let made = self.head()?.ok_or("Git did not record the revision.")?;
        timed("describe the revision", || self.describe(&made))
    }

    pub(crate) fn describe(&self, commit: &Commit) -> Result<Committed> {
        let before = commit.parent(0).ok().map(|p| p.tree()).transpose()?;
        let diff = self.repo.diff_tree_to_tree(
            before.as_ref(),
            Some(&commit.tree()?),
            Some(DiffOptions::new().ignore_submodules(true)),
        )?;
        let (mut insertions, mut deletions, mut large) = (0, 0, Vec::new());
        for (number, delta) in diff.deltas().enumerate() {
            // The lines of a card are no lines that somebody wrote.
            if let Some(grown) = self.grown_in(&delta) {
                large.push(grown);
            } else if let Some(patch) = unless_like_a_drive(Patch::from_diff(&diff, number), None)?
            {
                let (_, added, removed) = patch.line_stats()?;
                (insertions, deletions) = (insertions + added, deletions + removed);
            }
        }
        Ok(Committed {
            branch: self.current_branch()?,
            commit: commit.id().to_string(),
            subject: subject(commit),
            files: diff.deltas().len(),
            insertions,
            deletions,
            nested: Vec::new(),
            notes: Vec::new(),
            large,
        })
    }

    /// The person a revision is credited to: what Git is told, or whoever is signed in, under the address by which the
    /// website knows them. `role` is author or committer, which Git lets people set apart.
    pub(crate) fn author(&self, role: &str) -> Result<Signature<'static>> {
        let config = self.repo.config()?;
        let read = |field: &str| {
            [role, "user"]
                .iter()
                .find_map(|section| config.get_string(&format!("{section}.{field}")).ok())
                .filter(|value| !value.trim().is_empty())
        };
        let (name, email) = match (read("name"), read("email")) {
            (Some(name), Some(email)) => (name, email),
            (name, email) => {
                let account = Session::restore()
                    .map(|session| session.username())
                    .unwrap_or_default();
                if account.is_empty() {
                    return Err("Your revisions need your name. Sign in with trunk auth login, or say who you are: trunk identity \"Ada Engineer\" ada@example.org".into());
                }
                let address = format!("{account}@users.engacademi.org");
                (name.unwrap_or(account), email.unwrap_or(address))
            }
        };
        Ok(Signature::now(&name, &email)?)
    }

    /// Tell the installed Git who makes the revision. A person who only signed in never told it.
    pub(crate) fn with_author(&self, mut git: Command) -> Result<Command> {
        for (role, name, email) in [
            ("author", "GIT_AUTHOR_NAME", "GIT_AUTHOR_EMAIL"),
            ("committer", "GIT_COMMITTER_NAME", "GIT_COMMITTER_EMAIL"),
        ] {
            let who = self.author(role)?;
            git.env(name, who.name()?).env(email, who.email()?);
        }
        Ok(git)
    }

    /// Let the installed Git make the revision, with its hooks and its signing.
    pub(crate) fn commit_with_git(&self, why: &str, rest: &[&str]) -> Result<()> {
        let mut git = self.with_author(git::git_command(self.root()))?;
        git::finish(git.args(["commit", "--quiet"]).args(rest), why)?;
        Ok(())
    }

    /// Put every change aside. The installed Git keeps it, as `git stash` does.
    pub fn shelve(&self, message: &str) -> Result<()> {
        let _lock = self.lock()?;
        self.not_merging()?;
        // Git shelves what is staged. Of a large file it gets the card, and the contents stay in boxes here.
        let ours: Vec<FileStatus> = self
            .files(true)?
            .into_iter()
            .filter(|f| f.design.is_some() || self.is_large_now(&f.path))
            .collect();
        self.stage(&mut self.repo.index()?, &ours, &Task::quiet())?;
        // Stash builds its own patterns to clean up the new files it saved. No path of ours reaches Git here.
        let args = [
            "--no-literal-pathspecs",
            "stash",
            "push",
            "--include-untracked",
            "-m",
            message,
        ];
        let shelved = git::finish(self.git_on_files()?.args(args), "Shelving changes");
        self.catch_up(&Task::quiet())?;
        shelved.map(|_| ())
    }

    pub fn unshelve(&self) -> Result<()> {
        let _lock = self.lock()?;
        self.not_merging()?;
        let shelf = self.repo.find_reference("refs/stash");
        let shelf = shelf.and_then(|shelf| shelf.peel_to_commit()).ok();
        let paths = match &shelf {
            Some(shelf) => self.make_way_for(shelf)?,
            None => Vec::new(),
        };
        let pop = ["--no-literal-pathspecs", "stash", "pop", "--index"];
        let bring =
            |args: &[&str]| git::finish(self.git_on_files()?.args(args), "Shelving changes");
        let back = match (bring(&pop), &shelf) {
            // What was staged is the same as a later revision or does not go together with it. Git changed nothing yet, and
            // can still combine the files.
            (Err(e), Some(shelf)) if e.message().contains("--index") => {
                self.let_masters_in(&paths)?;
                let back = bring(&pop[..3]);
                if back.is_ok() {
                    self.stage_masters(&paths, &shelf.tree()?)?;
                }
                back
            }
            (back, _) => back,
        };
        self.catch_up(&Task::quiet())?;
        back.map(|_| ())
    }

    /// Git combines the shelved files with those in the folder, and of a large file it can only do that with the card.
    /// Returns the files that the shelf changes.
    fn make_way_for(&self, shelf: &Commit) -> Result<Vec<PathBuf>> {
        let (before, staged) = (shelf.parent(0).ok(), shelf.parent(1).ok());
        let mut paths = self.changed_paths(before.as_ref(), Some(shelf))?;
        if let Some(staged) = &staged {
            paths.extend(self.changed_paths(before.as_ref(), Some(staged))?);
        }
        let trees = [before.as_ref(), Some(shelf), staged.as_ref()];
        let trees = trees.into_iter().flatten().map(Commit::tree);
        let trees = trees.collect::<Result<Vec<_>, _>>()?;
        let index = self.repo.index()?;
        let mut both = BTreeSet::new();
        for path in &paths {
            let large = trees.iter().any(|tree| self.card_in(tree, path).is_some());
            let now = index.get_path(path, 0).map(|entry| entry.id);
            let known = |tree: &Tree| tree.get_path(path).ok().map(|entry| entry.id()) == now;
            if large && !trees.iter().any(known) {
                both.insert(plain(&path.to_string_lossy()));
            }
        }
        if !both.is_empty() {
            let both: Vec<String> = both.into_iter().collect();
            return Err(Error::conflict(format!("{} changed since you shelved it, and nobody can combine two versions of a large file. trunk restore --source stash@{{0}} -- FILE brings the shelved one. Commit it, then bring the rest back.", name_a_few(&both)), both));
        }
        self.show_cards(&paths)?;
        Ok(paths)
    }

    pub fn switch(&self, name: &str, task: &Task) -> Result<()> {
        let reference = valid_branch(name)?;
        let _lock = self.lock()?;
        let target = self.local_branch(name)?;
        self.not_merging()?;
        if self.current_branch()?.as_deref() == Some(name) {
            return Ok(());
        }
        // Between two branches that end at the same revision no file changes, so edits come along.
        if self.head()?.map(|c| c.id()) != Some(target.id()) {
            self.require_clean("switch branches")?;
        }
        self.advance(&reference, &target, "", task)
    }

    /// Bring the files from the revision that is checked out to `to`, and check out `reference` there.
    /// Files that Trunk does not track are never overwritten. When something goes wrong, nothing has moved.
    pub(crate) fn advance(
        &self,
        reference: &str,
        to: &Commit,
        reason: &str,
        task: &Task,
    ) -> Result<()> {
        let from = self.head()?;
        let changes = self.differences(from.as_ref(), Some(to))?;
        changes.may_come()?;
        let changed = &changes.paths;
        let (before, after) = (from.as_ref().map(|c| c.tree()).transpose()?, to.tree()?);
        self.links_in_the_way(changed, &after)?;
        let mut rest = changed.clone();
        let large = self.large_among(&mut rest, before.as_ref(), Some(&after));
        let (designs, ordinary) =
            self.apart(&rest, &before.iter().chain([&after]).collect::<Vec<_>>());
        self.make_room(&designs, &ordinary, &after)?;
        self.large_in_the_way(&large)?;
        // Ordinary files that take the place of large ones are written once those are gone.
        let (instead, ordinary): (Vec<_>, Vec<_>) =
            ordinary.into_iter().partition(|p| large.contains_key(p));
        if !large.is_empty() {
            self.write_files(to, &ordinary, true, true, task)?;
        }
        let hook = self.hook(&["post-checkout", "post-merge", "reference-transaction"])?;
        if hook.is_some() || self.needs_program_from(&after, &ordinary)? {
            let why = if hook.is_some() {
                "This project's Git hook"
            } else {
                "A file filter in this project"
            };
            let moved = self.advance_with_git(reference, to, from.is_none(), why);
            return self.catch_up(task).and(moved);
        }
        let known = |path: &Path| {
            before
                .as_ref()
                .is_some_and(|tree| tree.get_path(path).is_ok())
        };
        let there = changed
            .iter()
            .filter(|path| !known(path) && self.root().join(path).symlink_metadata().is_ok());
        fs::create_dir_all(self.here(""))?;
        let note = Move {
            from: from.as_ref().map(|c| c.id().to_string()),
            to: to.id().to_string(),
            branch: reference.to_owned(),
            reason: reason.to_owned(),
            there: there.map(|path| bytes_of(path)).collect(),
        };
        fs::write(
            self.here(MOVE),
            serde_json::to_vec(&note).expect("plain data"),
        )?;
        let moved = self
            .clear_large(&large, before.as_ref())
            .and_then(|()| {
                // Without a list, libgit2 looks at every file, and at a large one for a long time.
                let listed = self.converts() || !large.is_empty() || self.shows_cards();
                timed("write small files", || {
                    self.write_files(to, &ordinary, listed, false, task)
                })
            })
            .and_then(|()| self.write_anew(to, &instead))
            .and_then(|()| self.leave_out(&changes.left_out, 1))
            .and_then(|()| self.fill_large(&large, task))
            .and_then(|()| self.move_designs(&designs, Some(to), task));
        if let Err(e) = moved {
            // libgit2 looks for files in the way before it touches any. Anything else may have stopped half way.
            if e.kind() != Kind::Conflict {
                self.take_back(&note, &changes, [from.as_ref(), Some(to)])?;
            } else if !large.is_empty() {
                let large: Vec<PathBuf> = large.keys().cloned().collect();
                self.settle(&large, from.as_ref(), &BTreeSet::new())?;
            }
            self.catch_up(&Task::quiet())?;
            fs::remove_file(self.here(MOVE))?;
            return Err(e);
        }
        timed("follow the revision", || self.arrive(&note))?;
        changes.tell(task);
        Ok(())
    }

    /// The first revision of a folder that has files and no history: it starts from `to`, a revision of the project.
    /// Nothing that is here is written over. Where both have a file and they differ, the one here stays and shows as
    /// changed. Until the last step the folder only gained files, so a start that was interrupted can be repeated.
    pub(crate) fn begin(&self, branch: &str, to: &Commit, task: &Task) -> Result<()> {
        let tree = to.tree()?;
        let changes = self.differences(None, Some(to))?;
        changes.may_come()?;
        self.links_in_the_way(&changes.paths, &tree)?;
        let mut paths = changes.paths.clone();
        // They are compared, and written where they are missing, when the folder follows the index at the end.
        self.large_among(&mut paths, None, Some(&tree));
        let (designs, ordinary) = self.apart(&paths, &[&tree]);
        self.make_room(&designs, &ordinary, &tree)?;
        let missing: Vec<PathBuf> = ordinary
            .into_iter()
            .filter(|path| self.root().join(path).symlink_metadata().is_err())
            .collect();
        if self.needs_program_from(&tree, &missing)? {
            let reference = format!("{HEADS}{branch}");
            return self.advance(&reference, to, "trunk pull: First revision", task);
        }
        self.write_files(to, &missing, true, false, task)?;
        let mut index = self.repo.index()?;
        index.read_tree(&tree)?;
        index.write()?;
        self.leave_out(&changes.left_out, 1)?;
        let reference = format!("{HEADS}{branch}");
        self.repo
            .reference(&reference, to.id(), true, "trunk pull: First revision")?;
        self.repo.set_head(&reference)?;
        changes.tell(task);
        self.catch_up(task)
    }

    fn advance_with_git(
        &self,
        reference: &str,
        to: &Commit,
        unborn: bool,
        why: &str,
    ) -> Result<()> {
        let id = to.id().to_string();
        let name = &reference[HEADS.len()..];
        let same = self.current_branch()?.as_deref() == Some(name);
        let back = match self.head()? {
            Some(head) => self.repo.graph_descendant_of(head.id(), to.id())?,
            None => false,
        };
        let mut command = self.git_on_files()?;
        match (unborn, same) {
            (true, _) => command.args([
                "switch",
                "--quiet",
                "--no-overwrite-ignore",
                "-c",
                name,
                &id,
            ]),
            (_, true) if back => command.args(["reset", "--quiet", "--keep", &id]),
            (_, true) => command.args([
                "merge",
                "--quiet",
                "--ff-only",
                "--no-overwrite-ignore",
                &id,
            ]),
            _ => command.args([
                "switch",
                "--quiet",
                "--no-overwrite-ignore",
                "--no-guess",
                "--",
                name,
            ]),
        };
        git::finish(&mut command, why)?;
        Ok(())
    }

    /// `listed` limits the work to `changed`. Otherwise libgit2 finds out by itself what differs. `only_look` finds what is in
    /// the way and writes nothing.
    fn write_files(
        &self,
        to: &Commit,
        changed: &[PathBuf],
        listed: bool,
        only_look: bool,
        task: &Task,
    ) -> Result<()> {
        let mut blocked = Vec::new();
        let mut write = |prepare: &dyn Fn(&mut CheckoutBuilder) -> Result<(), git2::Error>| {
            let mut options = CheckoutBuilder::new();
            options
                .safe()
                .overwrite_ignored(false)
                .notify_on(CheckoutNotificationType::CONFLICT)
                .notify(|_, path, _, _, _| {
                    blocked.extend(path.map(|p| plain(&p.to_string_lossy())));
                    true
                })
                .progress(|_, done, total| task.step(Stage::Writing, done as u64, total as u64));
            prepare(&mut options)?;
            self.repo.checkout_tree(to.as_object(), Some(&mut options))
        };
        let (rules, files): (Vec<_>, Vec<_>) = changed.iter().partition(|p| is_rules(p));
        let result = if rules.is_empty() && !listed {
            write(&|_| Ok(()))
        } else if changed.is_empty() {
            Ok(())
        } else {
            // Rules decide how the other files are written, so they go first, once nothing is known to be in the way.
            write(&|options| only(options.dry_run(), changed)).and_then(|()| {
                if only_look {
                    return Ok(());
                }
                // A file that gives way to the folder of the rules has to go before them.
                let folders: HashSet<&Path> =
                    rules.iter().flat_map(|p| p.ancestors().skip(1)).collect();
                for path in files.iter().filter(|p| folders.contains(p.as_path())) {
                    remove_file(self.root(), path)
                        .map_err(|e| git2::Error::from_str(e.message()))?;
                }
                let parts = [&rules, &files]
                    .into_iter()
                    .filter(|paths| !paths.is_empty());
                parts
                    .into_iter()
                    .try_for_each(|paths| write(&|options| only(options, paths.iter().copied())))
            })
        };
        result.map_err(|e| {
            if e.code() == ErrorCode::Conflict || !blocked.is_empty() {
                return in_the_way(blocked);
            }
            unreadable(e, self.root())
        })
    }

    /// Write these files of a revision over whatever is in their places.
    fn write_anew(&self, to: &Commit, paths: &[PathBuf]) -> Result<()> {
        if paths.is_empty() {
            return Ok(());
        }
        let mut options = CheckoutBuilder::new();
        only(options.force().recreate_missing(true), paths)?;
        Ok(self
            .repo
            .checkout_tree(to.as_object(), Some(&mut options))?)
    }

    fn arrive(&self, to: &Move) -> Result<()> {
        let id = Oid::from_str(&to.to)?;
        if self.tip(&to.branch) != Some(id) {
            self.repo.reference(&to.branch, id, true, &to.reason)?;
        }
        if self
            .current_branch()?
            .is_none_or(|b| to.branch != format!("{HEADS}{b}"))
        {
            self.repo.set_head(&to.branch)?;
        }
        fs::remove_file(self.here(MOVE))?;
        Ok(())
    }

    /// Called with the lock held, so whoever left the note is gone.
    pub(crate) fn finish_interrupted_update(&self) -> Result<()> {
        let Ok(note) = fs::read(self.here(MOVE)) else {
            return Ok(());
        };
        let Ok(note) = serde_json::from_slice::<Move>(&note) else {
            // Trunk was stopped while it wrote the note, before it touched any file.
            fs::remove_file(self.here(MOVE))?;
            return Ok(());
        };
        let find = |id: &str| Ok::<_, Error>(self.repo.find_commit(Oid::from_str(id)?)?);
        let (from, to) = (note.from.as_deref().map(find).transpose()?, find(&note.to)?);
        let changes = self.differences(from.as_ref(), Some(&to))?;
        let sides = [from.as_ref(), Some(&to)];
        let edited = self.edited_meanwhile(&changes.paths, sides)?;
        // An edit goes with the version that the folder showed. In a folder that shows the new one already, only the last
        // steps are missing. Otherwise the edit would undo the changes that it does not know.
        let arrived = self.head()?.map(|c| c.id()) == Some(to.id());
        if changes.bad.is_none() && (arrived || edited.is_empty()) {
            self.settle(&changes.paths, Some(&to), &edited)?;
            self.leave_out(&changes.left_out, 1)?;
            return self.arrive(&note);
        }
        self.take_back(&note, &changes, sides)?;
        Ok(fs::remove_file(self.here(MOVE))?)
    }

    /// Go back to where a move began. Only files that the move made or took away change, and only as long as they are as it
    /// left them. One that was there before, or that somebody changed since, stays as it is.
    fn take_back(&self, note: &Move, changes: &Changes, sides: [Option<&Commit>; 2]) -> Result<()> {
        let mut stays = self.edited_meanwhile(&changes.paths, sides)?;
        stays.extend(note.there.iter().map(|name| path_of(name)));
        self.settle(&changes.paths, sides[0], &stays)?;
        self.leave_out(&changes.left_out, 0)
    }

    /// The files among these that are neither as one of the revisions has them nor the beginning of that.
    fn edited_meanwhile(
        &self,
        paths: &[PathBuf],
        sides: [Option<&Commit>; 2],
    ) -> Result<BTreeSet<PathBuf>> {
        let trees = sides.into_iter().flatten().map(Commit::tree);
        let trees = trees.collect::<Result<Vec<_>, _>>()?;
        let mut edited = BTreeSet::new();
        // Designs have a record of their own of what Trunk wrote.
        let ordinary = self.apart(paths, &trees.iter().collect::<Vec<_>>()).1;
        let mut left = Vec::new();
        for path in ordinary {
            let Ok(meta) = self.root().join(&path).symlink_metadata() else {
                continue;
            };
            if place::is_behind_link(self.root(), &path) {
                continue; // that is a file of another folder
            }
            let large = match meta.is_file() {
                true => self.is_known_large(&path, &trees)?,
                false => None,
            };
            match large {
                Some(true) => {}
                Some(false) => drop(edited.insert(path)),
                None if meta.is_dir() => {}
                None => left.push(path),
            }
        }
        // libgit2 knows about the ends of lines, about links and about what may be run.
        for tree in &trees {
            if left.is_empty() {
                break;
            }
            let mut options = DiffOptions::new();
            options.include_untracked(true).recurse_untracked_dirs(true);
            options.include_ignored(true).recurse_ignored_dirs(true);
            options.disable_pathspec_match(true);
            options.pathspec("\u{7f}")?; // see `only`
            for path in &left {
                options.pathspec(path)?;
            }
            let diff = self
                .repo
                .diff_tree_to_workdir(Some(tree), Some(&mut options))?;
            let differ = diff.deltas().filter(|d| d.status() != Delta::Deleted);
            let differ = differ.filter_map(|d| d.new_file().path_bytes().map(path_of));
            let differ: BTreeSet<PathBuf> = differ.collect();
            left.retain(|path| differ.contains(path));
        }
        for path in left {
            let full = self.root().join(&path);
            let now = match full.symlink_metadata()?.is_file() {
                true => Some(fs::read(full)?),
                false => None,
            };
            let begun = |tree: &Tree| {
                let blob = self.repo.find_blob(tree.get_path(&path).ok()?.id()).ok()?;
                Some(begins_with(blob.content(), now.as_ref()?))
            };
            if !trees.iter().any(|tree| begun(tree) == Some(true)) {
                edited.insert(path);
            }
        }
        Ok(edited)
    }

    /// What differs between two revisions, apart into what this computer can have and what it cannot.
    fn differences(&self, from: Option<&Commit>, to: Option<&Commit>) -> Result<Changes> {
        let (from, to) = (
            from.map(|c| c.tree()).transpose()?,
            to.map(|c| c.tree()).transpose()?,
        );
        let diff = self
            .repo
            .diff_tree_to_tree(from.as_ref(), to.as_ref(), None)?;
        let mut changes = Changes::default();
        for delta in diff.deltas() {
            let sides = [delta.old_file(), delta.new_file()];
            let side = usize::from(delta.status() != Delta::Deleted);
            let Some(name) = sides[side].path_bytes() else {
                continue;
            };
            if place::leads(name) {
                changes.bad = Some(plain(&String::from_utf8_lossy(name)));
            } else if let Some(path) = self.path_here(name) {
                changes.paths.push(path);
            } else {
                let what = changes.left_out.entry(name.to_owned()).or_default();
                for (what, file) in what.iter_mut().zip(&sides) {
                    let there = !file.id().is_zero();
                    *what = what.or(there.then(|| (file.id(), file.mode().into())));
                }
            }
        }
        Ok(changes)
    }

    /// Refuse to put files where somebody made a link in the place of their folder. libgit2 would replace it without a word.
    fn links_in_the_way(&self, changed: &[PathBuf], to: &Tree) -> Result<()> {
        let (mut known, mut links) = (HashMap::new(), BTreeSet::new());
        for path in changed {
            let folders = path.ancestors().skip(1);
            for folder in folders.filter(|folder| !folder.as_os_str().is_empty()) {
                let is_link = *known.entry(folder).or_insert_with(|| {
                    let meta = self.root().join(folder).symlink_metadata();
                    meta.is_ok_and(|meta| meta.is_symlink())
                });
                // One that the project has itself goes away before its folder comes.
                let own = || changed.iter().any(|path| path == folder);
                if is_link && to.get_path(path).is_ok() && !own() {
                    links.insert(plain(&folder.to_string_lossy()));
                }
            }
        }
        match links.is_empty() {
            true => Ok(()),
            false => Err(in_the_way(links.into_iter().collect())),
        }
    }

    fn changed_paths(&self, from: Option<&Commit>, to: Option<&Commit>) -> Result<Vec<PathBuf>> {
        Ok(self.differences(from, to)?.paths)
    }

    /// Where the folder has this file of a revision, or None when this computer cannot have it. The files that show a design
    /// get names that every system can have, so of a design only the folder counts.
    pub(crate) fn path_here(&self, name: &[u8]) -> Option<PathBuf> {
        let path = path_of(name);
        let fits = |path: &Path| path.as_os_str().is_empty() || place::fits_in(self.root(), path);
        let shown = || self.is_design(&path) && path.parent().is_none_or(fits);
        (bytes_of(&path) == name && (fits(&path) || shown())).then_some(path)
    }

    /// Point the index at one side of files that this computer cannot have, marked as left out on purpose. So the next revision
    /// still has them, and nobody takes them for deleted. Windows would read their names in another way, so nothing here
    /// makes a path of them.
    pub(crate) fn leave_out(&self, files: &LeftOut, side: usize) -> Result<()> {
        if files.is_empty() {
            return Ok(());
        }
        // An index without a repository does not look every object up again.
        let mut index = Index::open(&self.repo.path().join("index"))?;
        let others = index
            .iter()
            .filter(|entry| !files.contains_key(&entry.path));
        let others: Vec<IndexEntry> = others.collect();
        index.clear()?;
        others.iter().try_for_each(|entry| index.add(entry))?;
        for (name, sides) in files {
            if let Some((id, mode)) = sides[side] {
                index.add(&left_out(name, id, mode))?;
            }
        }
        index.write()?;
        Ok(self.repo.index()?.read(true)?)
    }

    /// Make exactly these paths equal to `to`, whatever state an interrupted move left them in. For those in `stays` only the
    /// index changes, and what is in the folder is shown as an edit.
    pub(crate) fn settle(
        &self,
        paths: &[PathBuf],
        to: Option<&Commit>,
        stays: &BTreeSet<PathBuf>,
    ) -> Result<()> {
        let tree = to.map(Commit::tree).transpose()?;
        let mut index = self.repo.index()?;
        index.read(true)?;
        let mut paths = paths.to_vec();
        let large = self.large_to_settle(&mut paths, tree.as_ref());
        let mut ours = large.clone();
        ours.retain(|path, _| !stays.contains(path));
        self.settle_large(&ours)?;
        let (designs, paths) = self.apart(&paths, &tree.iter().collect::<Vec<_>>());
        let known = |path: &PathBuf| tree.as_ref().and_then(|t| t.get_path(path).ok());
        let (mut kept, gone): (Vec<_>, Vec<_>) =
            paths.into_iter().partition(|p| known(p).is_some());
        // libgit2 does not touch the index where a file is as it should be already.
        let mut wrong = designs;
        wrong.extend(
            kept.iter()
                .filter(|path| {
                    let is = index.get_path(path, 0).map(|e| (e.id, e.mode));
                    is != known(path).map(|e| (e.id(), e.filemode() as u32))
                })
                .cloned(),
        );
        if !wrong.is_empty() {
            self.point_index(&wrong, to)?;
            index.read(true)?;
        }
        for path in &gone {
            if !stays.contains(path) {
                remove_file(self.root(), path)?;
            }
            if index.get_path(path, 0).is_some() {
                index.remove_path(path)?;
            }
        }
        index.write()?;
        kept.retain(|path| !stays.contains(path));
        // Where the branch has a folder, libgit2 writes a file only in the place of a folder. Anything else it clears away.
        let branch = self.head()?.map(|c| c.tree()).transpose()?;
        for path in &kept {
            let was = branch.as_ref().and_then(|tree| tree.get_path(path).ok());
            if was.is_some_and(|entry| entry.kind() == Some(ObjectType::Tree)) {
                place::make_folder(self.root(), path)?;
            }
        }
        let (rules, files): (Vec<_>, Vec<_>) = kept.into_iter().partition(|p| is_rules(p));
        for paths in [rules, files].iter().filter(|paths| !paths.is_empty()) {
            let mut options = CheckoutBuilder::new();
            options.force().recreate_missing(true);
            // The index is right already. Where a file takes the place of a folder, libgit2 would forget the file.
            only(options.update_index(false), paths.iter())?;
            self.repo.checkout_tree(
                tree.as_ref().expect("has these paths").as_object(),
                Some(&mut options),
            )?;
        }
        self.fill_large(&large, &Task::quiet())
    }
}

impl Changes {
    /// Refuse a revision that would lead out of the folder. A service checks names, so somebody made this one on purpose.
    fn may_come(&self) -> Result<()> {
        match &self.bad {
            Some(name) => Err(format!("The project has a file called {name}. That name leads out of the project or to Git's own files, so Trunk does not take this revision. Nothing changed here.").into()),
            None => Ok(()),
        }
    }

    /// Say which files of the new revision are not in the folder, and why.
    fn tell(&self, task: &Task) {
        let left = self.left_out.iter().filter(|(_, sides)| sides[1].is_some());
        let left: Vec<&Vec<u8>> = left.map(|(name, _)| name).collect();
        let names = left
            .iter()
            .map(|name| plain(&String::from_utf8_lossy(name)));
        let names: Vec<String> = names.collect();
        match &left[..] {
            [] => {}
            [one] => task.note(format!("{} is not in this folder, {}. It stays in the project.", names[0], place::why_not(one))),
            _ => task.note(format!("{} are not in this folder, because this computer cannot have files with such names. They stay in the project.", name_a_few(&names))),
        }
    }
}

/// Whether `whole` begins with these bytes, whatever the ends of the lines are.
fn begins_with(whole: &[u8], bytes: &[u8]) -> bool {
    let bare = |bytes: &[u8]| {
        bytes
            .iter()
            .copied()
            .filter(|b| *b != b'\r')
            .collect::<Vec<_>>()
    };
    bare(whole).starts_with(&bare(bytes))
}

fn is_rules(path: &Path) -> bool {
    path.file_name() == Some(RULES.as_ref())
}

/// Limit a checkout to exactly these files.
pub(crate) fn only<'p>(
    options: &mut CheckoutBuilder,
    paths: impl IntoIterator<Item = &'p PathBuf>,
) -> Result<(), git2::Error> {
    options.disable_pathspec_match(true);
    // Of what all the paths begin with, libgit2 takes a backslash for an escape. With a name that nothing has among
    // them, they begin with nothing in common.
    let mut odd = false;
    for path in paths {
        // It would stop at a name that this computer cannot have.
        let fits = place::fits(path);
        odd |= !fits || bytes_of(path).contains(&b'\\');
        if fits {
            options.path(path)?;
        }
    }
    if odd {
        options.path("\u{7f}")?;
    }
    Ok(())
}

/// Remove one file and the folders it leaves empty, as Git does.
pub(crate) fn remove_file(root: &Path, path: &Path) -> Result<()> {
    place::remove(root, path)
}

pub(crate) fn bytes_of(path: &Path) -> Vec<u8> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        path.as_os_str().as_bytes().to_vec()
    }
    #[cfg(not(unix))]
    path.to_string_lossy().replace('\\', "/").into_bytes()
}

fn clash(index: &Index, path: &Path) -> Result<Clash> {
    let stage = |n| index.get_path(path, n).is_some();
    Ok(match (stage(1), stage(2), stage(3)) {
        (_, true, true) if !stage(1) => Clash::BothAdded,
        (_, true, true) => Clash::BothModified,
        (true, false, true) => Clash::DeletedHere,
        (true, true, false) => Clash::DeletedThere,
        (false, true, false) => Clash::AddedHere,
        (false, false, true) => Clash::AddedThere,
        _ => Clash::BothDeleted,
    })
}

/// "a.cir", "a.cir and b.cir", or "a.cir, b.cir and 7 more".
pub(crate) fn name_a_few(names: &[String]) -> String {
    match names {
        [] => "A file".into(),
        [one] => one.clone(),
        [one, two] => format!("{one} and {two}"),
        [one, two, rest @ ..] => format!("{one}, {two} and {} more", rest.len()),
    }
}

/// Simulators keep their result files open, and Windows then refuses to read them.
fn unreadable(error: git2::Error, path: &Path) -> Error {
    let words = error.message();
    if words.contains("ermission denied")
        || words.contains("being used by another process")
        || words.contains("Access is denied")
    {
        return format!(
            "{} cannot be read. It may be open in another program, or belong to another account. Close it, or list it in .gitignore, then try again. ({})",
            plain(&path.to_string_lossy()),
            words
        )
        .into();
    }
    error.into()
}

/// Git's own test: text by the balance of its bytes, with at least one CRLF and no lone CR.
fn is_windows_text(content: &[u8]) -> bool {
    let (mut pairs, mut printable, mut odd) = (0, 0usize, 0usize);
    let mut bytes = content.iter().peekable();
    while let Some(byte) = bytes.next() {
        match byte {
            b'\r' if bytes.next_if(|next| **next == b'\n').is_some() => pairs += 1,
            b'\r' | 0 => return false,
            b'\n' => {}
            8 | b'\t' | 12 | 27 => printable += 1,
            ..32 | 127 => odd += 1,
            _ => printable += 1,
        }
    }
    let end_mark = usize::from(content.last() == Some(&26));
    pairs > 0 && printable >> 7 >= odd - end_mark
}
