//! One working copy: where it is, what it is called, which branches it has, and who may change it now.
use crate::{
    error::{Error, Kind, Result},
    help::closest,
    large,
    task::Task,
    time,
    working_files::{Ledger, Reading},
};
use git2::{Commit, Config, ConfigLevel, ErrorCode, Oid, Repository, RepositoryInitOptions};
use serde::Serialize;
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    fs::{self, File, TryLockError},
    io::Write,
    path::{Component, Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

const MARKER: &str = "trunk.repositoryVersion";
pub const NOT_A_PROJECT: &str =
    "This folder is not a Trunk project. Open one, or run trunk init to start one here.";
/// Where the branches of the shared project are kept, apart from this copy's own.
pub(crate) const SHARED: &str = "refs/remotes/trunk/";
pub(crate) const HEADS: &str = "refs/heads/";
/// Long enough for another command to finish, short enough that nobody wonders what is happening.
const LOCK_PATIENCE: Duration = Duration::from_secs(3);
const OPERATION: &str = "trunk-operation.lock";

pub struct Project {
    pub(crate) repo: Repository,
    root: PathBuf,
    /// Go on when reading an edited file back gives up something its design had. Without it, that fails with
    /// `Kind::Conflict` and the code `gives_up`.
    pub accept_losses: bool,
    /// Whether this copy is linked to a project in the cloud, once somebody asked.
    pub(crate) linked: Cell<Option<bool>>,
    pub(crate) known_ledger: RefCell<Option<Arc<Ledger>>>,
    /// Edited designs that were read back since the project was opened.
    pub(crate) readings: RefCell<HashMap<String, Reading>>,
    pub(crate) known_record: RefCell<Option<Arc<large::Record>>>,
    /// Large files that were read since then, and whole ones in the store that were checked.
    pub(crate) hashed: large::Hashed,
    pub(crate) gathered: RefCell<HashMap<large::Id, (i64, u32)>>,
}

/// Released when it is dropped, and by the system if this process ends in any other way. The file is only empty after
/// the first, so the next command knows when the last one did not finish.
pub(crate) struct Lock(File);

impl Drop for Lock {
    fn drop(&mut self) {
        self.0.set_len(0).ok();
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Branch {
    pub name: String,
    /// The full name: `refs/heads/…`, or `refs/remotes/trunk/…` for a branch of the shared project.
    #[serde(rename = "ref")]
    pub reference: String,
    pub commit: String,
    pub subject: String,
    pub author: String,
    pub date: String,
    pub current: bool,
    /// Revisions on this branch that the project does not have, as far as this copy knows.
    /// None when the project has no branch with this name.
    pub push: Option<usize>,
    /// Revisions of the project's branch that this copy does not have.
    pub pull: Option<usize>,
}

fn directory(path: &Path) -> Result<PathBuf> {
    // On Windows, canonical paths have a form that many programs, and people, do not read.
    let dir = if cfg!(windows) {
        std::path::absolute(path)
    } else {
        path.canonicalize()
    }
    .map_err(|e| format!("Cannot open {}: {e}.", path.display()))?;
    if !dir.is_dir() {
        return Err(format!("{} is not a folder.", dir.display()).into());
    }
    Ok(dir)
}

fn repository_around(dir: &Path) -> Option<&Path> {
    dir.ancestors()
        .find(|dir| dir.join(".git").symlink_metadata().is_ok())
}

/// libgit2 forgets every folder whose list has more than 4 KB, about 100 files, and unpacks it again for each file that is
/// looked up in it. With 10,000 files in four folders a switch took 7.6 seconds, and Git needs 0.2.
fn remember_folders() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        // SAFETY: both only set a number that libgit2 reads later. Nothing else of it runs before the first project is opened.
        unsafe {
            let _ = git2::opts::set_cache_object_limit(git2::ObjectType::Tree, 8 << 20);
            let _ = git2::opts::set_cache_max_size(128 << 20);
        }
    });
}

impl Project {
    /// The nearest project around `path`. An enclosing project never takes precedence over an ordinary Git
    /// repository inside it.
    pub fn open(path: &Path) -> Result<Self> {
        remember_folders();
        let dir = directory(path)?;
        let root =
            repository_around(&dir).ok_or_else(|| Error::new(Kind::NotFound, NOT_A_PROJECT))?;
        if dir.starts_with(root.join(".git")) {
            return Err("Open the project's own folder, not the .git folder inside it.".into());
        }
        let repo = Repository::open(root)?;
        let marker = repo
            .config()?
            .open_level(ConfigLevel::Local)
            .and_then(|c| c.get_string(MARKER));
        if marker.as_deref() != Ok("1") || repo.is_bare() {
            return Err(Error::new(
                Kind::NotFound,
                "This Git repository is not a Trunk project. Trunk works only in projects made with trunk init or trunk clone.",
            ));
        }
        Ok(Self::at(root.to_owned(), repo))
    }

    pub fn init(path: &Path) -> Result<Self> {
        let dir = directory(path)?;
        if repository_around(&dir).is_some() || Repository::open(&dir).is_ok() {
            return Err("Choose a folder outside an existing Git or Trunk project.".into());
        }
        let template =
            Config::open_default().is_ok_and(|config| config.get_path("init.templateDir").is_ok());
        let repo = Repository::init_opts(
            &dir,
            RepositoryInitOptions::new()
                .initial_head("main")?
                .external_template(template),
        )?;
        let mut config = repo.config()?.open_level(ConfigLevel::Local)?;
        // Keep the exact bytes of results across Windows and Unix, unless the project's own .gitattributes
        // asks for line endings to change.
        config.set_bool("core.autocrlf", false)?;
        // Without this, no file of Windows has a path of more than 260 characters.
        if cfg!(windows) {
            config.set_bool("core.longpaths", true)?;
        }
        config.set_i32(MARKER, 1)?;
        let project = Self::at(dir, repo);
        project.leave_out_scratch()?;
        Ok(project)
    }

    fn at(root: PathBuf, repo: Repository) -> Self {
        Self {
            repo,
            root,
            accept_losses: false,
            linked: Cell::new(None),
            known_ledger: RefCell::default(),
            readings: RefCell::default(),
            known_record: RefCell::default(),
            hashed: RefCell::default(),
            gathered: RefCell::default(),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The name and address that new revisions get here. None until somebody said who they are.
    pub fn identity(&self) -> Option<(String, String)> {
        let who = self.author("author").ok()?;
        Some((who.name().ok()?.to_owned(), who.email().ok()?.to_owned()))
    }

    pub fn set_identity(&self, name: &str, email: &str) -> Result<()> {
        if name.trim().is_empty() || email.trim().is_empty() {
            return Err(Error::usage("Give a name and an email address."));
        }
        let odd = |c: char| matches!(c, '<' | '>') || c.is_control();
        if name.trim().contains(odd) || email.trim().contains(odd) {
            // Git keeps both in one line, as "Ada Lovelace <ada@example.org>". With these signs in it no revision can be made.
            return Err(Error::usage(
                "A name and an email address cannot have < or > or a line break in them.",
            ));
        }
        let _lock = self.lock()?;
        let mut config = self.repo.config()?.open_level(ConfigLevel::Local)?;
        config.set_str("user.name", name.trim())?;
        config.set_str("user.email", email.trim())?;
        Ok(())
    }

    /// Trunk's own files inside `.git`, shared by linked worktrees.
    pub(crate) fn private(&self, name: &str) -> PathBuf {
        self.repo.commondir().join("trunk").join(name)
    }

    /// Trunk's own files about this folder. A linked worktree has its own.
    pub(crate) fn here(&self, name: &str) -> PathBuf {
        self.repo.path().join("trunk").join(name)
    }

    /// Held by whatever changes files or local branches, in the terminal and in the desktop.
    pub(crate) fn lock(&self) -> Result<Lock> {
        let lock = self.acquire(&self.repo.commondir().join(OPERATION), LOCK_PATIENCE)?;
        self.finish_interrupted_update()?;
        self.catch_up(&Task::quiet())?;
        Ok(lock)
    }

    pub(crate) fn lock_if_free(&self) -> Result<Lock> {
        self.acquire(&self.repo.commondir().join(OPERATION), Duration::ZERO)
    }

    /// For commands that only look: finish what others left if that is possible now, and never wait for it.
    pub(crate) fn tidy_if_free(&self) -> Result<()> {
        let cards_moved = !self.large_record().is_in_step(self);
        let offers_scratch = !self.leaves_out_scratch();
        if cards_moved || offers_scratch || self.converts() || self.here("update.json").exists() {
            if let Ok(_lock) = self.lock_if_free() {
                if offers_scratch {
                    self.leave_out_scratch()?;
                }
                self.finish_interrupted_update()?;
                self.catch_up(&Task::quiet())?;
            }
        }
        Ok(())
    }

    /// Held by whatever records what the shared project holds. Never held while waiting for the network.
    pub(crate) fn sync_lock(&self) -> Result<Lock> {
        fs::create_dir_all(self.private(""))?;
        self.acquire(&self.private("sync.lock"), LOCK_PATIENCE)
    }

    /// Remove the lock files that a stopped command left. A running Git holds one for a moment, so they get a second.
    fn clear_leftovers(&self) -> Result<()> {
        fn find(folder: &Path, deep: bool, found: &mut Vec<PathBuf>) {
            for path in fs::read_dir(folder)
                .into_iter()
                .flatten()
                .flatten()
                .map(|entry| entry.path())
            {
                if deep && path.is_dir() {
                    find(&path, true, found);
                } else if path.extension() == Some("lock".as_ref())
                    && path.file_name() != Some(OPERATION.as_ref())
                {
                    found.push(path);
                }
            }
        }
        let mut left = Vec::new();
        find(self.repo.path(), false, &mut left);
        find(self.repo.commondir(), false, &mut left);
        find(&self.repo.commondir().join("refs"), true, &mut left);
        for _ in 0..50 {
            left.retain(|path| path.exists());
            if left.is_empty() {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        left.iter().for_each(|path| drop(fs::remove_file(path)));
        Ok(())
    }

    pub(crate) fn acquire(&self, path: &Path, patience: Duration) -> Result<Lock> {
        let mut file = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)
            .map_err(|e| match e.kind() {
                std::io::ErrorKind::PermissionDenied => {
                    "This account cannot change files in this project. Check the folder's permissions.".into()
                }
                _ => Error::from(e),
            })?;
        let until = Instant::now() + patience;
        loop {
            match file.try_lock() {
                Ok(()) => {
                    let unfinished = file.metadata()?.len() > 0;
                    self.known_ledger.replace(None);
                    self.known_record.replace(None);
                    file.write_all(b"in use").ok();
                    let lock = Lock(file);
                    if unfinished {
                        self.clear_leftovers()?;
                    }
                    return Ok(lock);
                }
                Err(TryLockError::WouldBlock) if Instant::now() < until => {
                    std::thread::sleep(Duration::from_millis(20))
                }
                Err(TryLockError::WouldBlock) => return Err(Error::new(
                    Kind::Busy,
                    "Another Trunk command is working in this project. Try again when it finishes.",
                )),
                Err(TryLockError::Error(e)) => return Err(e.into()),
            }
        }
    }

    /// The branch that is checked out, even before its first revision. None when a revision was checked out directly.
    pub fn current_branch(&self) -> Result<Option<String>> {
        let head = self.repo.find_reference("HEAD")?;
        Ok(head
            .symbolic_target_bytes()
            .and_then(|target| std::str::from_utf8(target).ok())
            .and_then(|target| target.strip_prefix(HEADS))
            .map(str::to_owned))
    }

    pub(crate) fn on_branch(&self) -> Result<String> {
        self.current_branch()?.ok_or_else(|| {
            "No branch is checked out. Switch to one with trunk switch NAME first.".into()
        })
    }

    /// The revision that is checked out. None before the first one.
    pub(crate) fn head(&self) -> Result<Option<Commit<'_>>> {
        match self.repo.head() {
            Ok(head) => Ok(Some(head.peel_to_commit()?)),
            Err(e) if matches!(e.code(), ErrorCode::UnbornBranch | ErrorCode::NotFound) => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    pub(crate) fn revision(&self, name: &str) -> Result<Commit<'_>> {
        self.repo
            .revparse_single(name)
            .and_then(|object| object.peel_to_commit())
            .map_err(|_| {
                Error::new(
                    Kind::NotFound,
                    format!("There is no revision called {}.", plain(name)),
                )
            })
    }

    /// The commit a full reference name points to.
    pub(crate) fn tip(&self, reference: &str) -> Option<Oid> {
        let found = self.repo.find_reference(reference).ok()?;
        found.peel_to_commit().ok().map(|commit| commit.id())
    }

    pub(crate) fn local_branch(&self, name: &str) -> Result<Commit<'_>> {
        let reference = valid_branch(name)?;
        self.repo
            .find_reference(&reference)
            .and_then(|r| r.peel_to_commit())
            .map_err(|_| {
                Error::new(
                    Kind::NotFound,
                    if self.tip(&format!("{SHARED}{name}")).is_some() {
                        format!("{name} is on the project but not in this copy. Run trunk branch {name} trunk/{name} first.")
                    } else {
                        let known = self.branches().unwrap_or_default();
                        match closest(name, known.into_iter().map(|branch| branch.name)) {
                            Some(meant) => format!("There is no branch called {name}. Did you mean {meant}?"),
                            None => format!("There is no branch called {name}. Run trunk branch to see them."),
                        }
                    },
                )
            })
    }

    /// This copy's own branches, sorted by name.
    pub fn branches(&self) -> Result<Vec<Branch>> {
        self.list(HEADS)
    }

    /// The branches of the shared project, as of the last sync.
    pub fn shared_branches(&self) -> Result<Vec<Branch>> {
        self.list(SHARED)
    }

    pub(crate) fn names(&self, prefix: &str) -> Result<Vec<(String, Oid)>> {
        let mut found = Vec::new();
        for reference in self.repo.references_glob(&format!("{prefix}*"))? {
            let reference = reference?;
            // A name that is not Unicode cannot be shared or typed. Git still lists it.
            if let (Ok(name), Some(id)) = (
                std::str::from_utf8(reference.name_bytes()),
                reference.target(),
            ) {
                found.push((name.to_owned(), id));
            }
        }
        found.sort();
        Ok(found)
    }

    fn list(&self, prefix: &str) -> Result<Vec<Branch>> {
        let current = self.current_branch()?;
        self.names(prefix)?
            .into_iter()
            .map(|(reference, id)| {
                let name = reference[prefix.len()..].to_owned();
                let commit = self.repo.find_commit(id)?;
                let distance = match self.tip(&format!("{SHARED}{name}")) {
                    Some(shared) if prefix == HEADS => Some(self.distance(id, shared)?),
                    _ => None,
                };
                let author = commit.author();
                Ok(Branch {
                    commit: id.to_string(),
                    subject: subject(&commit),
                    author: String::from_utf8_lossy(author.name_bytes()).into_owned(),
                    date: time::iso(commit.time().seconds()),
                    current: prefix == HEADS && current.as_ref() == Some(&name),
                    push: distance.map(|d| d.0),
                    pull: distance.map(|d| d.1),
                    name,
                    reference,
                })
            })
            .collect()
    }

    /// How many revisions each side has that the other does not.
    pub(crate) fn distance(&self, here: Oid, there: Oid) -> Result<(usize, usize)> {
        if here == there {
            return Ok((0, 0));
        }
        Ok(self.repo.graph_ahead_behind(here, there)?)
    }

    pub fn create_branch(&self, name: &str, start: Option<&str>) -> Result<()> {
        let reference = valid_branch(name)?;
        let _lock = self.lock()?;
        let current = self.current_branch()?.as_deref() == Some(name);
        if current && self.head()?.is_none() {
            return Err("This is the branch you are on, and it has no revision yet. Use trunk pull to fill it, or choose another name.".into());
        }
        if self.tip(&reference).is_some() {
            return Err(format!("There is already a branch called {name}.").into());
        }
        if start.is_none() && self.head()?.is_none() {
            return Err("Save a first revision with trunk commit before you make a branch.".into());
        }
        let start = self.revision(start.unwrap_or("HEAD"))?;
        if self.hook(&["reference-transaction"])?.is_some() {
            let id = start.id().to_string();
            crate::git::run(
                &self.root,
                "This project's Git hook",
                ["branch", "--no-track", "--", name, &id],
            )?;
            return Ok(());
        }
        self.repo.branch(name, &start, false)?;
        Ok(())
    }

    pub fn rename_branch(&self, old: &str, new: &str) -> Result<()> {
        valid_branch(new)?;
        let _lock = self.lock()?;
        self.not_merging()?;
        self.local_branch(old)?;
        // On Windows and macOS, a change of case finds the branch itself. Renaming it is still right.
        if old.to_lowercase() != new.to_lowercase() && self.tip(&format!("{HEADS}{new}")).is_some()
        {
            return Err(format!("There is already a branch called {new}.").into());
        }
        if self.hook(&["reference-transaction"])?.is_some() {
            crate::git::run(
                &self.root,
                "This project's Git hook",
                ["branch", "-m", "--", old, new],
            )?;
            return Ok(());
        }
        self.repo
            .find_branch(old, git2::BranchType::Local)?
            .rename(new, false)?;
        Ok(())
    }

    /// Delete a local branch whose revisions are also on the current branch or on the shared project.
    pub fn delete_branch(&self, name: &str) -> Result<()> {
        let _lock = self.lock()?;
        self.not_merging()?;
        let tip = self.local_branch(name)?.id();
        let mut branch = self.repo.find_branch(name, git2::BranchType::Local)?;
        if branch.is_head() {
            return Err(format!(
                "You are on {name}. Switch to another branch before you delete it."
            )
            .into());
        }
        let kept_by = |other: Option<Oid>| match other {
            Some(other) => Ok(other == tip || self.repo.graph_descendant_of(other, tip)?),
            None => Ok::<_, git2::Error>(false),
        };
        if !kept_by(self.head()?.map(|c| c.id()))?
            && !kept_by(self.tip(&format!("{SHARED}{name}")))?
        {
            return Err(format!(
                "{name} has revisions that are nowhere else. Merge it or push it first."
            )
            .into());
        }
        if self.hook(&["reference-transaction"])?.is_some() {
            // The check above is Git's -d with the shared project taken into account.
            crate::git::run(
                &self.root,
                "This project's Git hook",
                ["branch", "-D", "--", name],
            )?;
            return Ok(());
        }
        branch.delete()?;
        Ok(())
    }

    pub(crate) fn not_merging(&self) -> Result<()> {
        if self.is_merging() || self.repo.index()?.has_conflicts() {
            return Err(Error::new(
                Kind::Conflict,
                "Finish the merge first: resolve the files and run trunk merge --continue, or run trunk merge --abort.",
            ));
        }
        Ok(())
    }

    /// The first of these hooks that Git would run here. libgit2 runs none, so such work goes to the installed Git.
    pub(crate) fn hook(&self, names: &[&'static str]) -> Result<Option<&'static str>> {
        let folder = match self.repo.config()?.get_path("core.hooksPath") {
            Ok(path) => self.root.join(path),
            Err(_) => self.repo.commondir().join("hooks"),
        };
        Ok(names.iter().copied().find(|name| {
            let hook = folder.join(name);
            runnable(&hook) && !large::is_ours(&hook)
        }))
    }

    pub(crate) fn switched_on(&self, key: &str) -> Result<bool> {
        Ok(self.repo.config()?.get_bool(key).unwrap_or(false))
    }

    /// A path of the project as somebody in `cwd` types it. None when it is not readable text.
    pub(crate) fn path_to(&self, cwd: &Path, path: &Path) -> Option<String> {
        let here = directory(cwd).ok()?;
        let here = here.strip_prefix(&self.root).ok()?;
        let typed = match path.strip_prefix(here) {
            Ok(below) => below.to_owned(),
            Err(_) => here
                .components()
                .map(|_| Component::ParentDir)
                .chain(path.components())
                .collect(),
        };
        Some(typed.to_str()?.replace('\\', "/"))
    }

    /// A path a person typed in `cwd`, relative to the project. The project itself is the empty path.
    pub fn path_from(&self, cwd: &Path, given: &Path) -> Result<PathBuf> {
        let full = directory(cwd)?.join(given);
        let mut parts = PathBuf::new();
        for part in full.components() {
            match part {
                Component::ParentDir => {
                    parts.pop();
                }
                Component::CurDir => {}
                part => parts.push(part),
            }
        }
        match parts.strip_prefix(&self.root) {
            Ok(inside) if !inside.starts_with(".git") => Ok(inside.to_owned()),
            _ => Err(Error::usage(format!(
                "{} is outside this project.",
                plain(&given.to_string_lossy())
            ))),
        }
    }
}

#[cfg(unix)]
fn runnable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.metadata()
        .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}
#[cfg(not(unix))]
fn runnable(path: &Path) -> bool {
    path.is_file()
}

/// The full reference name of a branch, if Git and the shared project both accept it.
pub(crate) fn valid_branch(name: &str) -> Result<String> {
    let reference = format!("{HEADS}{name}");
    if name.starts_with(['-', '.'])
        || name.eq_ignore_ascii_case("HEAD")
        || name == "@"
        || reference.len() > 250
        || !git2::Reference::is_valid_name(&reference)
    {
        return Err(Error::usage(format!(
            "{} cannot be a branch name. Use letters, digits, dashes and slashes, without spaces.",
            plain(name)
        )));
    }
    Ok(reference)
}

/// The first line of a message, as every list shows it.
pub(crate) fn subject(commit: &Commit) -> String {
    commit
        .summary_bytes()
        .map(|s| String::from_utf8_lossy(s).into_owned())
        .unwrap_or_default()
}

/// Names and messages come from other people. Control characters in them could rewrite a terminal's screen, and signs that turn
/// the direction of writing let `gpj.exe` pose as `exe.jpg`.
pub(crate) fn steers(c: char) -> bool {
    c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// A name or a message on one line, without what steers.
pub(crate) fn plain(text: &str) -> String {
    text.replace(steers, "\u{fffd}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn branch_names_follow_git_and_the_service() {
        for good in ["main", "load-case/hot", "größe", "v1.2", "a/b/c"] {
            assert!(valid_branch(good).is_ok(), "{good}");
        }
        for bad in [
            "", "-d", "HEAD", "head", "@", ".hidden", "a..b", "a b", "a~1", "a^", "a:b", "a?",
            "a*", "a[", "a\\b", "a/", "/a", "a//b", "a.lock", "a.", "a@{1}", "a\u{7}", "a/.b",
        ] {
            assert!(valid_branch(bad).is_err(), "{bad:?}");
        }
        assert!(valid_branch(&"x".repeat(240)).is_err());
    }

    #[test]
    fn hostile_names_cannot_drive_a_terminal() {
        assert_eq!(plain("a\u{1b}[2Jb\r\n"), "a\u{fffd}[2Jb\u{fffd}\u{fffd}");
        assert_eq!(plain("größe 1.step"), "größe 1.step");
    }

    /// Without it, every file that is looked up in the folder costs as much as reading the whole folder.
    #[test]
    fn the_list_of_a_large_folder_is_kept() {
        let folder = tempfile::tempdir().unwrap();
        let repo = git2::Repository::init(folder.path()).unwrap();
        super::remember_folders();
        let blob = repo.blob(b"a footprint").unwrap();
        let mut list = repo.treebuilder(None).unwrap();
        for k in 0..2_000 {
            list.insert(format!("part-{k:04}.kicad_mod"), blob, 0o100_644)
                .unwrap();
        }
        repo.find_tree(list.write().unwrap()).unwrap();
        // SAFETY: it only reads two numbers.
        let (kept, most) = unsafe { git2::opts::get_cached_memory() }.unwrap();
        assert!(kept >= 2_000 * 40 && most == 128 << 20, "{kept} of {most}");
    }
}
