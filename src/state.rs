//! What this copy knows about the shared project: which one it is, how far it has read, and when it last looked.
use crate::{
    error::Result,
    large::Away,
    project::{Project, HEADS, SHARED},
    time,
    worktree::FileStatus,
};
use git2::{ConfigLevel, ErrorCode, Oid};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, io::Write};
use url::Url;

const LINK_KEY: &str = "trunk.projectUrl";
const FILE: &str = "sync.json";

/// Losing this file costs one full download and nothing else, so a damaged one counts as empty.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct State {
    pub url: String,
    /// Every pack up to this number is in this copy.
    pub cursor: u64,
    /// The state of the project's branches that `refs` holds.
    pub version: u64,
    pub default_branch: String,
    pub role: String,
    pub checked_at: i64,
    /// `refs/heads/…` and `refs/tags/…` on the project.
    pub refs: BTreeMap<String, String>,
    /// The file types this person picked for designs, the version of that choice, and changes the project does not know.
    pub file_types: Option<trunk_files::Choices>,
    pub types_version: u64,
    pub types_to_send: Vec<TypesToSend>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct TypesToSend {
    pub types: BTreeMap<String, String>,
    pub everywhere: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct Status {
    /// None when a revision is checked out directly.
    pub branch: Option<String>,
    /// None before the first revision.
    pub commit: Option<String>,
    pub merging: bool,
    pub files: Vec<FileStatus>,
    /// Large files that are not in the folder and only in the cloud.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub away: Vec<Away>,
    /// Changes that a commit would not save, such as edits in files made for viewing.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
    /// None when this copy is not linked to a project.
    pub sync: Option<SyncStatus>,
}

#[derive(Clone, Debug, Serialize)]
pub struct SyncStatus {
    pub project: String,
    /// Whether the project has a branch with this name.
    pub shared: bool,
    /// Revisions here that the project does not have, and the other way round, as of the last check.
    pub push: usize,
    pub pull: usize,
    pub checked_at: Option<String>,
    #[serde(skip)]
    checked: i64,
}

impl SyncStatus {
    /// "2 commits to push, 1 to pull, checked 5 minutes ago"
    pub fn words(&self) -> String {
        if self.checked_at.is_none() {
            return format!("Not compared with {} yet. Run trunk fetch.", self.project);
        }
        let commits = |n: usize| format!("{n} commit{}", if n == 1 { "" } else { "s" });
        let work = match (self.push, self.pull) {
            (0, 0) if self.shared => "Up to date with the project".into(),
            (0, 0) => "This branch is not on the project yet".into(),
            (push, 0) if self.shared => format!("{} to push", commits(push)),
            (push, 0) => format!("{} to push, new to the project", commits(push)),
            (0, pull) => format!("{} to pull", commits(pull)),
            (push, pull) => format!("{} to push, {pull} to pull", commits(push)),
        };
        format!("{work}, checked {}", time::ago(self.checked, time::now()))
    }
}

/// `https://…/community/projects/<slug>/trunk.git`
pub(crate) fn slug_of(url: &Url) -> &str {
    url.path_segments()
        .and_then(|mut parts| parts.nth_back(1))
        .unwrap_or_default()
}

impl Project {
    /// The address of the shared project, once this copy is linked to one.
    pub(crate) fn link(&self) -> Result<Option<Url>> {
        let config = self.repo.config()?.open_level(ConfigLevel::Local)?;
        match config.get_string(LINK_KEY) {
            Ok(value) => {
                let url = Url::parse(value.trim()).map_err(|_| "This copy is linked to an address that is not valid. Link it again with trunk link PROJECT.")?;
                Ok(Some(url))
            }
            Err(e) if e.code() == ErrorCode::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    pub(crate) fn set_link(&self, url: &Url) -> Result<()> {
        self.repo
            .config()?
            .open_level(ConfigLevel::Local)?
            .set_str(LINK_KEY, url.as_str())?;
        self.linked.set(None);
        Ok(())
    }

    /// The short name of the shared project, as in its web address.
    pub fn linked_project(&self) -> Result<Option<String>> {
        Ok(self.link()?.map(|url| slug_of(&url).to_owned()))
    }

    pub(crate) fn state(&self, url: &Url) -> State {
        let saved = fs::read(self.private(FILE)).ok();
        saved
            .and_then(|bytes| serde_json::from_slice::<State>(&bytes).ok())
            .filter(|state| state.url == url.as_str())
            .unwrap_or_else(|| State {
                url: url.as_str().into(),
                ..State::default()
            })
    }

    pub(crate) fn save_state(&self, state: &State) -> Result<()> {
        fs::create_dir_all(self.private(""))?;
        let mut part = tempfile::NamedTempFile::new_in(self.private(""))?;
        part.write_all(&serde_json::to_vec(state).expect("plain data"))?;
        part.persist(self.private(FILE)).map_err(|e| e.error)?;
        Ok(())
    }

    pub fn status(&self) -> Result<Status> {
        self.tidy_if_free()?;
        Ok(Status {
            branch: self.current_branch()?,
            commit: self.head()?.map(|c| c.id().to_string()),
            merging: self.is_merging(),
            files: self.files(false)?,
            away: self.away()?,
            notes: self.changed_copies()?,
            sync: self.sync_status()?,
        })
    }

    /// How many revisions lead to `tip` that none of `known` has.
    pub(crate) fn missing_from(&self, tip: Oid, known: &[Oid]) -> Result<usize> {
        let mut walk = self.repo.revwalk()?;
        walk.push(tip)?;
        for id in known {
            if let Ok(commit) = self
                .repo
                .find_object(*id, None)
                .and_then(|o| o.peel_to_commit())
            {
                walk.hide(commit.id())?;
            }
        }
        Ok(walk.count())
    }

    pub fn sync_status(&self) -> Result<Option<SyncStatus>> {
        let Some(url) = self.link()? else {
            return Ok(None);
        };
        let state = self.state(&url);
        let branch = self.current_branch()?;
        let here = self.head()?.map(|c| c.id());
        let there = branch
            .as_ref()
            .and_then(|b| self.tip(&format!("{SHARED}{b}")));
        let (push, pull) = match (here, there) {
            (Some(here), Some(there)) => self.distance(here, there)?,
            (Some(here), None) => {
                let shared: Vec<Oid> = self.names(SHARED)?.into_iter().map(|(_, id)| id).collect();
                (self.missing_from(here, &shared)?, 0)
            }
            (None, Some(there)) => (0, self.missing_from(there, &[])?),
            (None, None) => (0, 0),
        };
        Ok(Some(SyncStatus {
            project: slug_of(&url).to_owned(),
            shared: there.is_some()
                || branch.is_some_and(|b| state.refs.contains_key(&format!("{HEADS}{b}"))),
            push,
            pull,
            checked_at: (state.checked_at > 0).then(|| time::iso(state.checked_at)),
            checked: state.checked_at,
        }))
    }
}
