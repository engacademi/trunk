//! This computer next to the project in the cloud: what you would push, what you would pull, and for every file that
//! differs the versions that exist.
use crate::{
    api::Api,
    error::{Error, Kind, Result},
    git,
    history::{Revision, DESCRIBED},
    project::{plain, Project, HEADS, SHARED},
    projects::workspace_url,
    session::Session,
    sync::fetch_from,
    task::Task,
    time,
    worktree::{bytes_of, lossy, path_of},
};
use git2::{
    merge_file, Commit, Diff, DiffFormat, DiffOptions, MergeFileInput, ObjectType, Oid, Tree,
};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};
use trunk_large::LARGE;
use url::Url;

/// How many revisions are listed on each side, and how many are searched for who changed a file.
const LISTED: usize = 100;
const SEARCHED: usize = 1000;
/// Larger files are not merged in advance only to say whether that will work.
const COMBINED: u64 = 8 * 1024 * 1024;

#[derive(Clone, Debug, Serialize)]
pub struct Comparison {
    pub project: String,
    pub branch: String,
    /// The branch in the cloud that this is compared with. Another one than `branch` when that is not in the cloud yet.
    pub cloud_branch: Option<String>,
    /// The project's version at the last look. A push or anything else that changes a branch makes it larger.
    pub version: u64,
    pub here: Option<String>,
    pub cloud: Option<String>,
    /// The last revision that both sides have.
    pub base: Option<String>,
    /// This account's role in the project. Empty before the first look at the cloud.
    pub role: String,
    /// How many revisions each side has that the other does not, and the newest of them.
    pub push: usize,
    pub pull: usize,
    pub to_push: Vec<Revision>,
    pub to_pull: Vec<Revision>,
    pub files: Vec<Difference>,
    /// When the cloud was last looked at.
    pub checked_at: Option<String>,
    #[serde(skip)]
    pub checked: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Changed {
    Here,
    Cloud,
    Both,
}

#[derive(Clone, Debug, Serialize)]
pub struct Difference {
    #[serde(serialize_with = "lossy")]
    pub path: PathBuf,
    /// Which side changed it since the two parted.
    pub changed: Changed,
    /// The file as it is on this computer now, as it was last committed here, and as it is in the cloud.
    /// None where it does not exist.
    pub working: Option<Version>,
    pub committed: Option<Version>,
    pub cloud: Option<Version>,
    /// Edited, added or deleted here since the last commit.
    pub uncommitted: bool,
    /// When both sides changed it: whether Trunk can combine the two without asking.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub combines: Option<bool>,
    /// The file that Git has for a design. `path` is then the file that shows it on this computer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub design: Option<String>,
    /// What each side changed in a design since the two parted, in words.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub changes_here: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub changes_cloud: Vec<String>,
    /// Who changed it last in the cloud, and with which revision.
    pub cloud_author: Option<String>,
    pub cloud_date: Option<String>,
    pub cloud_subject: Option<String>,
    pub cloud_commit: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Version {
    /// The id of its contents. Equal ids mean equal files.
    pub oid: String,
    pub size: u64,
}

/// Which version of a file to read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    Working,
    Committed,
    Cloud,
    /// As it was when the two sides parted.
    Before,
}

/// Look at the cloud if it can be reached now. Returns why not, for one sentence beside the last known state.
pub fn refresh(project: &Project, session: Result<&Session>, task: &Task) -> Result<Option<Error>> {
    let Some(url) = project.link()? else {
        return Err("This copy is not connected to a project on Eng Academi. Connect it with trunk link PROJECT.".into());
    };
    let session = match session {
        Ok(session) => session,
        Err(e) => return Ok(Some(e)),
    };
    match fetch_from(project, &url, &Api::new(session, task).impatient()) {
        Ok(_) => Ok(None),
        Err(e) if matches!(e.kind(), Kind::Offline | Kind::Busy | Kind::SignIn) => Ok(Some(e)),
        Err(e) => Err(e),
    }
}

impl Project {
    /// Compare with the cloud as the last look left it. Needs no network.
    pub fn beside_cloud(&self) -> Result<Comparison> {
        let project = self.linked_project()?.ok_or("This copy is not connected to a project on Eng Academi. Connect it with trunk link PROJECT.")?;
        let state = self.state(&self.link()?.expect("just read"));
        let branch = self.on_branch()?;
        let here = self.head()?;
        let (cloud_branch, cloud) = self.cloud_side(&branch, &state.default_branch)?;
        let base = match (&here, &cloud) {
            (Some(here), Some(cloud)) => self
                .repo
                .merge_base(here.id(), cloud.id())
                .ok()
                .map(|id| self.repo.find_commit(id))
                .transpose()?,
            _ => None,
        };
        let [base_tree, here_tree, cloud_tree] =
            [&base, &here, &cloud].map(|commit| commit.as_ref().map(|c| c.tree()).transpose());
        let (base_tree, here_tree, cloud_tree) = (base_tree?, here_tree?, cloud_tree?);
        // A design is compared by the one file that Git has for it, whatever shows it here.
        let uncommitted: BTreeMap<PathBuf, PathBuf> = self
            .files(true)?
            .into_iter()
            .map(|f| {
                (
                    f.design.map_or_else(|| f.path.clone(), PathBuf::from),
                    f.path,
                )
            })
            .collect();
        let ledger = self.ledger();
        let mut described = 0;
        let mut ours = paths(self, base_tree.as_ref(), here_tree.as_ref())?;
        ours.extend(uncommitted.keys().cloned());
        let theirs = paths(self, base_tree.as_ref(), cloud_tree.as_ref())?;
        let mut files = Vec::new();
        for path in ours.union(&theirs) {
            let committed = self.version_in(here_tree.as_ref(), path)?;
            let cloud = self.version_in(cloud_tree.as_ref(), path)?;
            let is_card = |tree: &Option<Tree>| {
                let card = tree.as_ref().map(|tree| self.card_in(tree, path));
                card.flatten().is_some()
            };
            let large = is_card(&here_tree) || is_card(&cloud_tree) || self.is_large_now(path);
            let design = path.to_str().filter(|_| self.is_design(path) && !large);
            let mut problem = None;
            let working = match (uncommitted.get(path), design) {
                (None, _) => committed.clone(),
                (Some(file), None) => self.version_on_disk(file)?,
                (Some(file), Some(master)) => match self.design_now(master) {
                    Ok(now) => now.map(|id| self.version_of(id)).transpose()?,
                    Err(e) => {
                        problem = Some(e.message().to_owned());
                        self.version_on_disk(file)?
                    }
                },
            };
            if working == cloud && committed == cloud {
                continue; // both sides ended up with the same file
            }
            let changed = match (ours.contains(path), theirs.contains(path)) {
                (true, true) => Changed::Both,
                (true, false) => Changed::Here,
                _ => Changed::Cloud,
            };
            let combines = if changed != Changed::Both {
                None
            } else if large {
                Some(false) // somebody chooses one, or keeps both
            } else {
                let before = self.version_in(base_tree.as_ref(), path)?;
                Some(self.combines(path, [&before, &working, &cloud])?)
            };
            let (mut changes_here, mut changes_cloud, mut shown) =
                (Vec::new(), Vec::new(), path.clone());
            if large {
                let id = |version: &Option<Version>| {
                    let id = version.as_ref().and_then(|v| Oid::from_str(&v.oid).ok());
                    id.unwrap_or(Oid::ZERO_SHA1)
                };
                let before = base_tree.as_ref().and_then(|t| t.get_path(path).ok());
                let before = before.map_or(Oid::ZERO_SHA1, |e| e.id());
                let describe = |after: Oid| {
                    let grown = self.grown_from(before, after);
                    grown.map(|grown| grown.words()).into_iter().collect()
                };
                if changed != Changed::Cloud && !uncommitted.contains_key(path) {
                    changes_here = describe(id(&committed));
                }
                if changed != Changed::Here {
                    changes_cloud = describe(id(&cloud));
                }
            }
            if let Some(master) = design {
                let id = |version: &Option<Version>| {
                    version.as_ref().and_then(|v| Oid::from_str(&v.oid).ok())
                };
                let before = base_tree
                    .as_ref()
                    .and_then(|t| t.get_path(path).ok())
                    .map(|e| e.id());
                shown = self
                    .shown_as(&ledger, master, id(&cloud).or(id(&committed)))
                    .swap_remove(0)
                    .into();
                described += 1;
                if described <= DESCRIBED {
                    let describe = |after| self.describe_design(&ledger, master, before, after);
                    if changed != Changed::Cloud {
                        changes_here =
                            problem.map_or_else(|| describe(id(&working)), |problem| vec![problem]);
                    }
                    if changed != Changed::Here {
                        changes_cloud = describe(id(&cloud));
                    }
                }
            }
            files.push(Difference {
                changed,
                working,
                committed,
                cloud,
                uncommitted: uncommitted.contains_key(path),
                combines,
                path: shown,
                design: design.map(str::to_owned),
                changes_here,
                changes_cloud,
                cloud_author: None,
                cloud_date: None,
                cloud_subject: None,
                cloud_commit: None,
            });
        }
        let id = |commit: &Option<Commit>| commit.as_ref().map(|c| c.id());
        let (push, pull) = match (id(&here), id(&cloud)) {
            (Some(here), Some(cloud)) => self.distance(here, cloud)?,
            (Some(here), None) => (self.missing_from(here, &[])?, 0),
            (None, Some(cloud)) => (0, self.missing_from(cloud, &[])?),
            (None, None) => (0, 0),
        };
        if let Some(cloud) = id(&cloud) {
            self.credit(&mut files, id(&here), cloud)?;
        }
        Ok(Comparison {
            version: state.version,
            base: base.as_ref().map(|c| c.id().to_string()),
            to_push: id(&here)
                .filter(|_| push > 0)
                .map(|h| self.between(id(&cloud), h, LISTED))
                .transpose()?
                .unwrap_or_default(),
            to_pull: id(&cloud)
                .filter(|_| pull > 0)
                .map(|c| self.between(id(&here), c, LISTED))
                .transpose()?
                .unwrap_or_default(),
            here: id(&here).map(|id| id.to_string()),
            cloud: id(&cloud).map(|id| id.to_string()),
            checked_at: (state.checked_at > 0).then(|| time::iso(state.checked_at)),
            checked: state.checked_at,
            role: state.role,
            project,
            branch,
            cloud_branch,
            push,
            pull,
            files,
        })
    }

    /// Whether a merge would combine these versions of one file: the common one, mine and the cloud's.
    fn combines(&self, path: &Path, versions: [&Option<Version>; 3]) -> Result<bool> {
        let [Some(before), Some(mine), Some(theirs)] = versions else {
            return Ok(false);
        };
        if mine.oid == theirs.oid {
            return Ok(true);
        }
        let read = |version: &Version| -> Result<Option<Vec<u8>>> {
            if version.size > COMBINED {
                return Ok(None);
            }
            match self.repo.find_blob(Oid::from_str(&version.oid)?) {
                Ok(blob) => Ok(Some(blob.content().to_vec())),
                // An ordinary file that was edited is only in the folder.
                Err(_) => Ok(fs::read(self.root().join(path)).ok()),
            }
        };
        let (Some(before), Some(mine), Some(theirs)) = (read(before)?, read(mine)?, read(theirs)?)
        else {
            return Ok(false);
        };
        if self.is_design(path) {
            return Ok(self.merge_design(path, &before, &mine, &theirs).is_some());
        }
        if [&before, &mine, &theirs]
            .iter()
            .any(|bytes| bytes.contains(&0))
        {
            return Ok(false);
        }
        let input = |bytes| {
            let mut input = MergeFileInput::new();
            input.content(bytes);
            input
        };
        let merged = merge_file(&input(&before), &input(&mine), &input(&theirs), None)?;
        Ok(merged.is_automergeable())
    }

    /// The website's page of this project, or of one of its files or folders, on the branch that is checked out. Before
    /// that branch is on the project, the main one.
    pub fn web_page(&self, path: Option<&Path>) -> Result<String> {
        let slug = self.linked_project()?.ok_or("This copy is not connected to a project on Eng Academi. Connect it with trunk link PROJECT.")?;
        let main = self.state(&self.link()?.expect("just read")).default_branch;
        let tip = |branch: &String| self.tip(&format!("{SHARED}{branch}"));
        let found = self
            .current_branch()?
            .into_iter()
            .chain([main])
            .find(|b| tip(b).is_some());
        let address = workspace_url(&slug).ok_or("This project has no page on the website.")?;
        let mut page =
            Url::parse(&format!("{address}/version-control")).map_err(|e| e.to_string())?;
        page.query_pairs_mut().append_pair("view", "files");
        if let Some(branch) = &found {
            page.query_pairs_mut().append_pair("ref", branch);
        }
        if let Some(path) = path.filter(|path| !path.as_os_str().is_empty()) {
            let stored = self.stored_as(path);
            let tree = found
                .as_ref()
                .and_then(tip)
                .and_then(|id| self.repo.find_commit(id).ok()?.tree().ok());
            let there = tree.and_then(|tree| tree.get_path(&stored).ok());
            let name = plain(&path.to_string_lossy());
            let there = there.ok_or_else(|| {
                Error::new(
                    Kind::NotFound,
                    format!("{name} is not on the project. trunk push sends your revisions there."),
                )
            })?;
            let folder = there.kind() == Some(git2::ObjectType::Tree);
            let stored =
                stored.to_string_lossy().replace('\\', "/") + if folder { "/" } else { "" };
            page.query_pairs_mut().append_pair("path", &stored);
        }
        Ok(page.into())
    }

    /// The branch of the same name. Before the first push of a branch, the project's main one says more than nothing.
    fn cloud_side(
        &self,
        branch: &str,
        default: &str,
    ) -> Result<(Option<String>, Option<Commit<'_>>)> {
        for name in [branch, default] {
            if let Some(id) = self.tip(&format!("{SHARED}{name}")) {
                return Ok((Some(name.to_owned()), Some(self.repo.find_commit(id)?)));
            }
        }
        Ok((None, None))
    }

    /// Name the last revision in the cloud that touched each file, of those this copy does not have.
    fn credit(&self, files: &mut [Difference], here: Option<Oid>, cloud: Oid) -> Result<()> {
        let name = |f: &Difference| {
            f.design
                .as_ref()
                .map_or_else(|| f.path.clone(), PathBuf::from)
        };
        let mut open: BTreeMap<PathBuf, usize> = files
            .iter()
            .enumerate()
            .filter(|(_, f)| f.changed != Changed::Here)
            .map(|(n, f)| (name(f), n))
            .collect();
        let mut walk = self.repo.revwalk()?;
        walk.push(cloud)?;
        if let Some(here) = here {
            walk.hide(here)?;
        }
        for id in walk.take(SEARCHED) {
            if open.is_empty() {
                break;
            }
            let commit = self.repo.find_commit(id?)?;
            let before = commit.parent(0).ok().map(|p| p.tree()).transpose()?;
            for path in paths(self, before.as_ref(), Some(&commit.tree()?))? {
                if let Some(number) = open.remove(&path) {
                    let (file, author) = (&mut files[number], commit.author());
                    file.cloud_author =
                        Some(String::from_utf8_lossy(author.name_bytes()).into_owned());
                    file.cloud_date = Some(time::iso(author.when().seconds()));
                    file.cloud_subject = Some(crate::project::subject(&commit));
                    file.cloud_commit = Some(commit.id().to_string());
                }
            }
        }
        Ok(())
    }

    fn version_in(&self, tree: Option<&Tree>, path: &Path) -> Result<Option<Version>> {
        let Some(entry) = tree.and_then(|t| t.get_path(path).ok()) else {
            return Ok(None);
        };
        match entry.kind() {
            Some(ObjectType::Blob) => self.version_of(entry.id()).map(Some),
            _ => Ok(Some(Version {
                oid: entry.id().to_string(),
                size: 0,
            })),
        }
    }

    fn version_of(&self, blob: Oid) -> Result<Version> {
        let size = match self.card(blob) {
            Some(card) => card.size,
            None => self.repo.odb()?.read_header(blob)?.0 as u64,
        };
        Ok(Version {
            oid: blob.to_string(),
            size,
        })
    }

    /// The id the file would have if it were committed now.
    fn version_on_disk(&self, path: &Path) -> Result<Option<Version>> {
        let full = self.root().join(path);
        let Ok(meta) = full.symlink_metadata() else {
            return Ok(None);
        };
        let card = self.is_large_now(path).then(|| self.card_here(path));
        let oid = if let Some(card) = card.transpose()?.flatten() {
            Oid::hash_object(ObjectType::Blob, &card)?
        } else if meta.is_symlink() {
            Oid::hash_object(ObjectType::Blob, &bytes_of(&fs::read_link(&full)?))?
        } else if meta.is_dir() {
            return Ok(None);
        } else if self.is_converted(path)? {
            // Rare enough to ask Git, which knows every rule.
            let out = git::run(
                self.root(),
                "Comparing a file with changed line endings",
                ["hash-object".as_ref(), "--".as_ref(), path.as_os_str()],
            )?;
            Oid::from_str(git::text(out).trim())?
        } else {
            Oid::hash_file(ObjectType::Blob, &full)?
        };
        Ok(Some(Version {
            oid: oid.to_string(),
            size: meta.len(),
        }))
    }

    /// The contents of one version of a file. None when it does not exist there. The name of a design gives the one file
    /// that Git has for it, with the edits in the files that show it here. Of a large file these are the bytes of its card,
    /// which `large::Card::read` knows.
    pub fn contents(&self, path: &Path, which: Which) -> Result<Option<Vec<u8>>> {
        let commit = match which {
            Which::Working if self.is_large_now(path) => return self.card_here(path),
            Which::Working if self.converts() && self.is_design(path) => {
                let master = path.to_str().expect("a design's name is text");
                let now = self.design_now(master)?;
                return Ok(now
                    .map(|id| Ok::<_, git2::Error>(self.repo.find_blob(id)?.content().to_vec()))
                    .transpose()?);
            }
            Which::Working => {
                return match fs::read(self.root().join(path)) {
                    Ok(bytes) => Ok(Some(bytes)),
                    Err(e)
                        if matches!(
                            e.kind(),
                            std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
                        ) =>
                    {
                        Ok(None)
                    }
                    Err(e) => Err(e.into()),
                }
            }
            Which::Committed => self.head()?,
            Which::Cloud | Which::Before => {
                let default = self
                    .link()?
                    .map(|url| self.state(&url).default_branch)
                    .unwrap_or_default();
                let cloud = self.cloud_side(&self.on_branch()?, &default)?.1;
                match (which, self.head()?, &cloud) {
                    (Which::Before, Some(here), Some(there)) => self
                        .repo
                        .merge_base(here.id(), there.id())
                        .ok()
                        .map(|id| self.repo.find_commit(id))
                        .transpose()?,
                    (Which::Before, ..) => None,
                    _ => cloud,
                }
            }
        };
        commit.map_or(Ok(None), |commit| self.file_in(&commit.tree()?, path))
    }

    /// From the cloud's branch to the files as they are here now, saved or not. Text line by line, designs in words.
    pub fn diff_cloud(&self, only: &[PathBuf], limit: usize) -> Result<(String, bool)> {
        let default = self
            .link()?
            .map(|url| self.state(&url).default_branch)
            .unwrap_or_default();
        let (_, cloud) = self.cloud_side(&self.on_branch()?, &default)?;
        let cloud = cloud.ok_or_else(|| {
            Error::new(
                Kind::NotFound,
                "The cloud has no revisions of this project yet. Share yours with trunk push.",
            )
        })?;
        let mut options = DiffOptions::new();
        options
            .max_size(LARGE as i64)
            .include_untracked(true)
            .recurse_untracked_dirs(true)
            .show_untracked_content(true)
            .include_typechange(true)
            .disable_pathspec_match(true);
        for path in only.iter().filter(|p| !p.as_os_str().is_empty()) {
            options.pathspec(path)?;
        }
        let mut diff = self
            .repo
            .diff_tree_to_workdir_with_index(Some(&cloud.tree()?), Some(&mut options))?;
        crate::history::find_renames(&mut diff)?;
        let (mut text, clipped) = self.print(&diff, limit)?;
        if self.converts() {
            let ledger = self.ledger();
            let within =
                |f: &&Difference| only.is_empty() || only.iter().any(|p| f.path.starts_with(p));
            for file in self.beside_cloud()?.files.iter().filter(within) {
                let Some(master) = &file.design else { continue };
                let id = |version: &Option<Version>| {
                    version.as_ref().and_then(|v| Oid::from_str(&v.oid).ok())
                };
                text.push_str(&format!(
                    "{}\n",
                    crate::project::plain(&file.path.to_string_lossy())
                ));
                for line in
                    self.describe_design(&ledger, master, id(&file.cloud), id(&file.working))
                {
                    text.push_str(&format!("  {line}\n"));
                }
            }
        }
        Ok((text, clipped))
    }

    /// A patch without the designs, whose lines would mean nothing to a person. Stops after `limit` bytes and says so.
    pub(crate) fn print(&self, diff: &Diff, limit: usize) -> Result<(String, bool)> {
        let mut text = Vec::new();
        let printed = diff.print(DiffFormat::Patch, |delta, _, line| {
            let path = delta
                .new_file()
                .path_bytes()
                .or(delta.old_file().path_bytes())
                .map(path_of);
            let large = [delta.old_file().id(), delta.new_file().id()]
                .iter()
                .any(|id| self.card(*id).is_some());
            if large || path.is_some_and(|p| self.is_design(&p)) {
                return true; // said in words
            }
            if matches!(line.origin(), '+' | '-' | ' ') {
                text.push(line.origin() as u8);
            }
            text.extend_from_slice(line.content());
            text.len() <= limit
        });
        let clipped = text.len() > limit;
        if !clipped && !crate::history::unless_like_a_drive(printed.map(|()| true), false)? {
            text.extend_from_slice(
                b"The rest is not shown, because Windows cannot have a file with the next name.\n",
            );
        }
        text.truncate(limit);
        Ok((String::from_utf8_lossy(&text).into_owned(), clipped))
    }
}

/// Every path that differs between two revisions, as Git has it.
pub(crate) fn paths(
    project: &Project,
    from: Option<&Tree>,
    to: Option<&Tree>,
) -> Result<BTreeSet<PathBuf>> {
    let diff = project.repo.diff_tree_to_tree(from, to, None)?;
    let paths = diff
        .deltas()
        .filter_map(|d| d.new_file().path_bytes().map(path_of))
        .collect();
    Ok(paths)
}

/// The name a person typed for the cloud's side: `cloud`, unless they have a branch with that name.
pub(crate) fn means_cloud(project: &Project, word: &str) -> bool {
    word == "cloud" && project.tip(&format!("{HEADS}cloud")).is_none()
}
