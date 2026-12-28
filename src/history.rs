//! Looking at saved revisions: lists, differences, tags and exports.
use crate::{
    error::{Error, Kind, Result},
    git,
    large::with_files,
    project::{plain, subject, Project, HEADS, SHARED},
    task::Task,
    time,
    worktree::{lossy, lossy_option, path_of},
};
use git2::{Commit, Delta, Diff, DiffFindOptions, DiffOptions, ObjectType, Oid, Patch, Sort, Tree};
use serde::Serialize;
use std::{
    collections::HashMap,
    fs,
    io::Write,
    path::{Component, Path, PathBuf},
};
use trunk_large::LARGE;

#[derive(Clone, Debug, Serialize)]
pub struct Revision {
    pub commit: String,
    pub parents: Vec<String>,
    pub subject: String,
    /// The message after its first paragraph.
    pub body: String,
    pub author: String,
    pub email: String,
    pub date: String,
    /// The author's own calendar day.
    pub day: String,
    /// Branches and tags that point here: `main`, `trunk/main`, `tag: v1`.
    pub refs: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ChangedFile {
    #[serde(serialize_with = "lossy")]
    pub path: PathBuf,
    #[serde(serialize_with = "lossy_option")]
    pub old_path: Option<PathBuf>,
    /// A added, M modified, D deleted, R renamed, T changed type.
    pub status: char,
    /// 40 zeros when the file does not exist on that side.
    pub old_oid: String,
    pub new_oid: String,
    pub old_size: u64,
    pub new_size: u64,
    /// Lines, for text. Zero for binary files.
    pub additions: usize,
    pub deletions: usize,
    pub binary: bool,
    /// The file that Git has for a design. `path` is then the file that shows it on this computer, and ids and sizes
    /// are those of the one in Git.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub design: Option<String>,
    /// What changed in a design or a large file, in words.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub changes: Vec<String>,
    /// Git keeps a card for it. Sizes are those of the file itself, and ids those of the card.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub large: bool,
}

/// Describing a design reads both versions of it, so a very long list only names the rest.
pub(crate) const DESCRIBED: usize = 100;

#[derive(Clone, Debug, Serialize)]
pub struct Side {
    #[serde(rename = "ref")]
    pub name: String,
    pub oid: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct Comparison {
    pub base: Side,
    pub head: Side,
    pub merge_base: Option<String>,
    /// Revisions only on head, and only on base.
    pub ahead: usize,
    pub behind: usize,
    pub files: Vec<ChangedFile>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Tag {
    pub name: String,
    pub commit: String,
    pub message: String,
    pub date: String,
}

impl Project {
    /// The newest revisions reachable from `start`, or from the current one.
    pub fn log(&self, start: Option<&str>, limit: usize) -> Result<Vec<Revision>> {
        let Some(start) = start
            .map(|s| self.revision(s).map(Some))
            .unwrap_or_else(|| self.head())?
        else {
            return Ok(Vec::new());
        };
        let labels = self.labels()?;
        let mut walk = self.repo.revwalk()?;
        walk.push(start.id())?;
        walk.take(limit)
            .map(|id| Ok(revision(&self.repo.find_commit(id?)?, &labels)))
            .collect()
    }

    /// The newest revisions that changed one file, each with the name the file had then. Renames are followed.
    /// A design is asked for by the name that Git has for it.
    pub fn log_file(
        &self,
        start: Option<&str>,
        path: &Path,
        limit: usize,
    ) -> Result<Vec<(Revision, PathBuf)>> {
        let Some(start) = start
            .map(|s| self.revision(s).map(Some))
            .unwrap_or_else(|| self.head())?
        else {
            return Ok(Vec::new());
        };
        let labels = self.labels()?;
        let mut walk = self.repo.revwalk()?;
        walk.set_sorting(Sort::TOPOLOGICAL | Sort::TIME)?;
        walk.push(start.id())?;
        let mut path = path.to_owned();
        let mut found = Vec::new();
        for id in walk {
            if found.len() == limit {
                break;
            }
            let commit = self.repo.find_commit(id?)?;
            let at = |commit: &Commit| -> Result<Option<Oid>> {
                Ok(commit.tree()?.get_path(&path).ok().map(|e| e.id()))
            };
            let now = at(&commit)?;
            let before = commit
                .parents()
                .map(|p| at(&p))
                .collect::<Result<Vec<_>>>()?;
            // Where a merge has the file as one of its parents has it, that parent's side made the change.
            if before.contains(&now) || before.is_empty() && now.is_none() {
                continue;
            }
            let came = before.iter().all(Option::is_none);
            found.push((revision(&commit, &labels), path.clone()));
            if let Some(old) = came
                .then(|| self.renamed_from(&commit, &path))
                .transpose()?
                .flatten()
            {
                path = old;
            }
        }
        Ok(found)
    }

    fn renamed_from(&self, commit: &Commit, path: &Path) -> Result<Option<PathBuf>> {
        let Ok(parent) = commit.parent(0) else {
            return Ok(None);
        };
        let mut diff =
            self.repo
                .diff_tree_to_tree(Some(&parent.tree()?), Some(&commit.tree()?), None)?;
        find_renames(&mut diff)?;
        let named = |file: git2::DiffFile| file.path_bytes().map(path_of);
        let from = diff
            .deltas()
            .find(|d| d.status() == Delta::Renamed && named(d.new_file()).as_deref() == Some(path));
        Ok(from.and_then(|d| named(d.old_file())))
    }

    /// The newest revisions of every branch, here and in the cloud, each with its parents and before them.
    pub fn graph(&self, limit: usize) -> Result<Vec<(String, Vec<String>)>> {
        let mut walk = self.repo.revwalk()?;
        walk.set_sorting(Sort::TOPOLOGICAL)?;
        for (_, id) in self.names(HEADS)?.into_iter().chain(self.names(SHARED)?) {
            walk.push(id)?;
        }
        let row = |id: Result<Oid, git2::Error>| {
            let commit = self.repo.find_commit(id?)?;
            Ok((
                commit.id().to_string(),
                commit.parent_ids().map(|id| id.to_string()).collect(),
            ))
        };
        walk.take(limit).map(row).collect()
    }

    /// Revisions that `to` has and `from` lacks, newest first.
    pub(crate) fn between(
        &self,
        from: Option<Oid>,
        to: Oid,
        limit: usize,
    ) -> Result<Vec<Revision>> {
        let labels = self.labels()?;
        let mut walk = self.repo.revwalk()?;
        walk.push(to)?;
        if let Some(from) = from {
            walk.hide(from)?;
        }
        walk.take(limit)
            .map(|id| Ok(revision(&self.repo.find_commit(id?)?, &labels)))
            .collect()
    }

    /// The shortest unique form of a revision's id, at least 7 characters.
    pub fn short(&self, id: &str) -> String {
        let found = Oid::from_str(id).and_then(|oid| self.repo.find_object(oid, None)?.short_id());
        let short = found
            .ok()
            .and_then(|short| short.as_str().ok().map(str::to_owned));
        short.unwrap_or_else(|| id.chars().take(7).collect())
    }

    /// The author's own date and time, as Git prints it.
    pub(crate) fn full_date(&self, id: &str) -> Result<String> {
        let when = self.revision(id)?.author().when();
        Ok(time::full(when.seconds(), when.offset_minutes()))
    }

    fn labels(&self) -> Result<HashMap<Oid, Vec<String>>> {
        let mut labels: HashMap<Oid, Vec<String>> = HashMap::new();
        for (prefix, before) in [(HEADS, ""), (SHARED, "trunk/"), ("refs/tags/", "tag: ")] {
            for (name, _) in self.names(prefix)? {
                if let Some(commit) = self.tip(&name) {
                    labels
                        .entry(commit)
                        .or_default()
                        .push(format!("{before}{}", &name[prefix.len()..]));
                }
            }
        }
        Ok(labels)
    }

    /// One revision and what it changed from its first parent.
    pub fn show(&self, name: &str) -> Result<(Revision, Vec<ChangedFile>)> {
        let commit = self.revision(name)?;
        let before = commit.parent(0).ok().map(|p| p.tree()).transpose()?;
        let files = self.changed_files(before.as_ref(), &commit.tree()?)?;
        Ok((revision(&commit, &self.labels()?), files))
    }

    pub fn compare(&self, base: &str, head: &str) -> Result<Comparison> {
        let (from, to) = (self.revision(base)?, self.revision(head)?);
        let (ahead, behind) = self.distance(to.id(), from.id())?;
        let side = |name: &str, commit: &Commit| Side {
            name: name.to_owned(),
            oid: commit.id().to_string(),
        };
        Ok(Comparison {
            base: side(base, &from),
            head: side(head, &to),
            merge_base: self
                .repo
                .merge_base(from.id(), to.id())
                .ok()
                .map(|id| id.to_string()),
            ahead,
            behind,
            files: self.changed_files(Some(&from.tree()?), &to.tree()?)?,
        })
    }

    pub(crate) fn changed_files(&self, from: Option<&Tree>, to: &Tree) -> Result<Vec<ChangedFile>> {
        let mut diff = self.repo.diff_tree_to_tree(
            from,
            Some(to),
            Some(
                DiffOptions::new()
                    .include_typechange(true)
                    .max_size(LARGE as i64),
            ),
        )?;
        find_renames(&mut diff)?;
        let mut files = Vec::with_capacity(diff.deltas().len());
        for number in 0..diff.deltas().len() {
            let patch = unless_like_a_drive(Patch::from_diff(&diff, number), None)?;
            // Asking for the patch is what tells libgit2 whether the contents are text.
            let delta = diff.get_delta(number).expect("counted");
            let binary = patch.is_none() || delta.flags().is_binary();
            let (_, additions, deletions) = match &patch {
                Some(patch) if !binary => patch.line_stats()?,
                _ => (0, 0, 0),
            };
            let (old, new) = (delta.old_file(), delta.new_file());
            let path = |file: &git2::DiffFile| file.path_bytes().map(path_of).unwrap_or_default();
            files.push(ChangedFile {
                path: if delta.status() == Delta::Deleted {
                    path(&old)
                } else {
                    path(&new)
                },
                old_path: (delta.status() == Delta::Renamed).then(|| path(&old)),
                status: match delta.status() {
                    Delta::Added => 'A',
                    Delta::Deleted => 'D',
                    Delta::Renamed => 'R',
                    Delta::Typechange => 'T',
                    _ => 'M',
                },
                old_oid: old.id().to_string(),
                new_oid: new.id().to_string(),
                old_size: old.size(),
                new_size: new.size(),
                additions,
                deletions,
                binary,
                design: None,
                changes: Vec::new(),
                large: false,
            });
        }
        self.show_large(&mut files);
        self.show_designs(&mut files);
        Ok(files)
    }

    fn show_designs(&self, files: &mut [ChangedFile]) {
        let designs: Vec<&mut ChangedFile> = files
            .iter_mut()
            .filter(|f| self.is_design(&f.path) && !f.large)
            .collect();
        if designs.is_empty() {
            return;
        }
        let ledger = self.ledger();
        let some = |id: &str| Oid::from_str(id).ok().filter(|id| !id.is_zero());
        for (number, file) in designs.into_iter().enumerate() {
            let master = file.path.to_string_lossy().into_owned();
            let (old, new) = (some(&file.old_oid), some(&file.new_oid));
            if number < DESCRIBED {
                file.changes = self.describe_design(&ledger, &master, old, new);
            }
            file.path = self
                .shown_as(&ledger, &master, new.or(old))
                .swap_remove(0)
                .into();
            file.old_path = file.old_path.take().map(|p| {
                self.shown_as(&ledger, &p.to_string_lossy(), old)
                    .swap_remove(0)
                    .into()
            });
            (file.additions, file.deletions, file.binary, file.design) = (0, 0, true, Some(master));
        }
    }

    pub fn tags(&self) -> Result<Vec<Tag>> {
        let mut tags = Vec::new();
        for (name, id) in self.names("refs/tags/")? {
            let Some(commit) = self.tip(&name) else {
                continue;
            };
            let (message, seconds) = match self.repo.find_tag(id) {
                Ok(tag) => (
                    String::from_utf8_lossy(tag.message_bytes().unwrap_or_default())
                        .trim()
                        .to_owned(),
                    tag.tagger().map(|t| t.when().seconds()),
                ),
                Err(_) => (String::new(), None),
            };
            let seconds = match seconds {
                Some(seconds) => seconds,
                None => self.repo.find_commit(commit)?.time().seconds(),
            };
            tags.push(Tag {
                name: name["refs/tags/".len()..].to_owned(),
                commit: commit.to_string(),
                message,
                date: time::iso(seconds),
            });
        }
        Ok(tags)
    }

    pub fn create_tag(&self, name: &str, message: &str, revision: &str) -> Result<()> {
        let reference = format!("refs/tags/{name}");
        if name.starts_with(['-', '.'])
            || reference.len() > 250
            || !git2::Reference::is_valid_name(&reference)
        {
            return Err(Error::usage(format!(
                "{} cannot be a tag name.",
                plain(name)
            )));
        }
        if message.trim().is_empty() {
            return Err(Error::usage(
                "Describe the tag, as in trunk tag -a v1 -m \"Qualified\".",
            ));
        }
        let _lock = self.lock()?;
        self.not_merging()?;
        let target = self.revision(revision)?;
        if self.repo.find_reference(&reference).is_ok() {
            return Err(format!("There is already a tag called {name}. Tags do not move.").into());
        }
        let signed =
            self.switched_on("tag.gpgSign")? || self.switched_on("tag.forceSignAnnotated")?;
        if signed || self.hook(&["reference-transaction"])?.is_some() {
            let id = target.id().to_string();
            let why = if signed {
                "Signing tags"
            } else {
                "This project's Git hook"
            };
            git::run(
                self.root(),
                why,
                ["tag", "-a", "-m", message, "--", name, &id],
            )?;
            return Ok(());
        }
        let message = git2::message_prettify(message, None)?;
        self.repo.tag(
            name,
            target.as_object(),
            &self.author("committer")?,
            &message,
            false,
        )?;
        Ok(())
    }

    /// Where HEAD has been, newest first: revision, day, and what moved it.
    pub fn reflog(&self, limit: usize) -> Result<Vec<(String, String, String)>> {
        let log = self.repo.reflog("HEAD")?;
        let moves = log.iter().take(limit).map(|entry| {
            let when = entry.committer().when();
            (
                entry.id_new().to_string(),
                time::date(when.seconds(), when.offset_minutes()),
                String::from_utf8_lossy(entry.message_bytes().unwrap_or_default()).into_owned(),
            )
        });
        Ok(moves.collect())
    }

    /// Save the exact bytes of one file from a revision to a new file.
    pub fn export_file(&self, revision: &str, source: &Path, destination: &Path) -> Result<()> {
        let path: PathBuf = source
            .components()
            .filter(|c| *c != Component::CurDir)
            .collect();
        if path.as_os_str().is_empty()
            || path
                .components()
                .any(|c| !matches!(c, Component::Normal(_)))
        {
            return Err(Error::usage(
                "Give the file's path from the project's folder.",
            ));
        }
        let tree = self.revision(revision)?.tree()?;
        if let Some(card) = self.card_in(&tree, &path) {
            let contents = self.contents_of(&path, card)?;
            return save_new(destination, |file| {
                std::io::copy(&mut fs::File::open(&contents)?, file).map(|_| ())
            });
        }
        let bytes = self.file_in(&tree, &path)?.ok_or_else(|| {
            Error::new(
                Kind::NotFound,
                format!(
                    "{} has no file called {}.",
                    plain(revision),
                    plain(&path.to_string_lossy())
                ),
            )
        })?;
        save_new(destination, |file| file.write_all(&bytes))
    }

    /// One file of a revision, as this person's folder would have it. None when it is not there. Of a large file these are
    /// the bytes of its card, which `large::Card::read` knows. `export_file` gives the file itself.
    pub fn file_at(&self, revision: &str, path: &Path) -> Result<Option<Vec<u8>>> {
        self.file_in(&self.revision(revision)?.tree()?, path)
    }

    pub(crate) fn file_in(&self, tree: &Tree, path: &Path) -> Result<Option<Vec<u8>>> {
        match tree
            .get_path(path)
            .ok()
            .filter(|e| e.kind() == Some(ObjectType::Blob))
        {
            Some(entry) => Ok(Some(self.repo.find_blob(entry.id())?.content().to_vec())),
            None => Ok(self.design_file(tree, path)?.map(|(_, _, bytes)| bytes)),
        }
    }

    /// A ZIP of one revision.
    pub fn archive(&self, revision: &str, destination: &Path) -> Result<String> {
        self.archive_with(revision, destination, &Task::quiet())
    }

    /// The same with progress. When the contents of a large file are only in the cloud, the error has the code
    /// `large::ONLY_IN_CLOUD`.
    pub fn archive_with(&self, revision: &str, destination: &Path, task: &Task) -> Result<String> {
        let commit = self.revision(revision)?;
        let id = commit.id().to_string();
        let large = self.large_files_of(&commit.tree()?, task)?;
        let mut failed = None;
        let make = |file: &mut fs::File| {
            let made = git::finish(
                git::git_command(self.root())
                    .args(["archive", "--format=zip", &id])
                    .stdout(file.try_clone()?),
                "Exporting a ZIP",
            );
            Ok::<_, std::io::Error>(made.err())
        };
        let saved = save_new(destination, |file| {
            if large.is_empty() {
                failed = make(file)?;
                return Ok(());
            }
            // Git writes the cards, and then the files take their places.
            let mut cards = tempfile::tempfile()?;
            failed = make(&mut cards)?;
            if failed.is_none() {
                failed = with_files(&mut cards, file, &large, task).err();
            }
            Ok(())
        });
        match failed {
            Some(error) => {
                let _ = fs::remove_file(destination);
                Err(error)
            }
            None => saved.map(|()| id),
        }
    }
}

/// Write beside the destination first, so a failure leaves nothing and an existing file is never replaced.
fn save_new(
    destination: &Path,
    write: impl FnOnce(&mut fs::File) -> std::io::Result<()>,
) -> Result<()> {
    let folder = destination
        .parent()
        .ok_or("Choose a name for the new file.")?;
    let folder = if folder.as_os_str().is_empty() {
        Path::new(".")
    } else {
        folder
    };
    let mut part = tempfile::NamedTempFile::new_in(folder)
        .map_err(|e| format!("Cannot write in {}: {e}.", folder.display()))?;
    write(part.as_file_mut())?;
    part.persist_noclobber(destination)
        .map_err(|e| match e.error.kind() {
            std::io::ErrorKind::AlreadyExists => format!(
                "{} already exists. Choose a new name.",
                destination.display()
            )
            .into(),
            _ => Error::from(e.error),
        })?;
    Ok(())
}

/// The same limits as Git's defaults, so both name the same files as renamed.
pub(crate) fn find_renames(diff: &mut Diff) -> Result<()> {
    let looked = diff.find_similar(Some(
        DiffFindOptions::new()
            .renames(true)
            .rename_threshold(50)
            .rename_limit(1000),
    ));
    unless_like_a_drive(looked, ())
}

/// On Windows, libgit2 does not look at the contents of a file whose name begins like a drive. Such a file is not in the folder,
/// and must not keep anybody from the others.
pub(crate) fn unless_like_a_drive<T>(looked: Result<T, git2::Error>, instead: T) -> Result<T> {
    match looked {
        Err(e) if e.message().starts_with("unrecoverable internal error") => Ok(instead),
        looked => Ok(looked?),
    }
}

fn revision(commit: &Commit, labels: &HashMap<Oid, Vec<String>>) -> Revision {
    let author = commit.author();
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
    Revision {
        commit: commit.id().to_string(),
        parents: commit.parent_ids().map(|id| id.to_string()).collect(),
        subject: subject(commit),
        body: commit
            .body_bytes()
            .map(text)
            .unwrap_or_default()
            .trim_end()
            .to_owned(),
        author: text(author.name_bytes()),
        email: text(author.email_bytes()),
        date: time::iso(author.when().seconds()),
        day: time::date(author.when().seconds(), author.when().offset_minutes()),
        refs: labels.get(&commit.id()).cloned().unwrap_or_default(),
    }
}
