//! Push, pull, fetch and clone. Nothing in the project moves before everything has arrived and been checked, and a
//! branch on the server only moves from the value this copy last saw.
use crate::{
    api::{Answer, Api, Payload},
    error::{Error, Kind, Result},
    help::closest,
    history::{ChangedFile, Revision},
    large::{Away, Card, Cloud, IN_HISTORY},
    legacy,
    merge::Merged,
    pack::Data,
    place,
    project::{plain, valid_branch, Project, HEADS, SHARED},
    session::Session,
    state::State,
    task::Task,
    time,
    transfer::{discard, receive, Offer, Trouble},
    upload,
    worktree::{name_a_few, path_of},
};
use git2::{Delta, Oid};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    env, fs,
    path::{Path, PathBuf},
};
use trunk_large::times::timed;
use ureq::http::Method;
use url::Url;

const TAGS: &str = "refs/tags/";
/// Of a project that was archived before anybody used it with Trunk.
pub(crate) const ARCHIVED: &str =
    "This project is archived. Its designs come into Trunk when it is restored.";
/// Files of a push that are named one by one.
const NAMED: usize = 20;

/// One branch or tag to move on the project, and the value it must have there now.
#[derive(Clone, Debug)]
pub(crate) struct Update {
    pub reference: String,
    pub old: Option<Oid>,
    pub new: Option<Oid>,
    pub force: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Change {
    New,
    Updated,
    /// Its earlier revisions are no longer part of it.
    Rewritten,
    Deleted,
}

#[derive(Clone, Debug, Serialize)]
pub struct BranchChange {
    pub name: String,
    pub change: Change,
    /// How many revisions came with it.
    pub commits: usize,
    pub before: Option<String>,
    pub after: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Fetched {
    pub project: String,
    pub branches: Vec<BranchChange>,
    pub tags: Vec<String>,
    pub default_branch: String,
    pub role: String,
    /// Nobody can change the project until its owner restores it. Only said together with something new.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub archived: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct Pushed {
    pub project: String,
    /// Branches and tags that hold this copy's revisions now, or were deleted.
    pub branches: Vec<String>,
    pub tags: Vec<String>,
    pub deleted: Vec<String>,
    /// How many revisions the project did not have before.
    pub commits: usize,
    /// The branches of these that the project did not have.
    pub created: Vec<String>,
    /// How many files the revisions add or change, the names of the first ones, and the bytes that went over.
    pub files: usize,
    pub names: Vec<String>,
    pub bytes: u64,
    /// Large files that the project had lost, for example because a backup came back, and that it has again.
    pub again: Vec<String>,
    /// How many revisions the project has that this copy lacks, when there was nothing to send.
    pub behind: usize,
    pub web_url: Option<String>,
}

impl Pushed {
    /// What this branch brings to the project. A new branch is held against the main one.
    fn contents(&mut self, project: &Project, main: &str, update: &Update) -> Result<()> {
        let Some(new) = update.new.filter(|_| update.reference.starts_with(HEADS)) else {
            return Ok(());
        };
        let main = || project.tip(&format!("{SHARED}{main}"));
        let before = update
            .old
            .or_else(|| project.repo.merge_base(new, main()?).ok());
        let tree = |id| {
            project
                .repo
                .find_commit(id)
                .and_then(|commit| commit.tree())
        };
        // A revision that is only on the project is unknown here, and then the push is refused anyway.
        let (before, after) = (before.and_then(|id| tree(id).ok()), tree(new)?);
        let diff = project
            .repo
            .diff_tree_to_tree(before.as_ref(), Some(&after), None)?;
        let paths = diff.deltas().filter(|d| d.status() != Delta::Deleted);
        let paths: Vec<PathBuf> = paths
            .filter_map(|d| d.new_file().path_bytes().map(path_of))
            .collect();
        self.files = paths.len();
        self.names = project.names_here(&paths[..paths.len().min(NAMED)], Some(&after));
        Ok(())
    }

    fn nothing(url: &Url) -> Self {
        Self {
            project: crate::state::slug_of(url).to_owned(),
            branches: Vec::new(),
            tags: Vec::new(),
            deleted: Vec::new(),
            commits: 0,
            created: Vec::new(),
            files: 0,
            names: Vec::new(),
            bytes: 0,
            again: Vec::new(),
            behind: 0,
            web_url: None,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Pulled {
    pub project: String,
    pub branch: String,
    pub result: Merged,
    /// What others added, newest first, and the files that changed here because of it.
    pub commits: Vec<Revision>,
    pub files: Vec<ChangedFile>,
}

#[derive(Clone, Copy)]
pub enum What<'a> {
    /// The branch with this name, or the current one. A name that no branch here has is what the current one is called
    /// on the project.
    Branch(Option<&'a str>),
    Tags,
    Delete(&'a str),
}

#[derive(Deserialize)]
struct Snapshot {
    version: u64,
    cursor: u64,
    default_branch: String,
    #[serde(default)]
    role: String,
    refs: BTreeMap<String, String>,
    #[serde(default)]
    mode: String,
    #[serde(default)]
    packs: Vec<Offer>,
    /// Present when this person's choice is another one than this copy knows.
    file_types: Option<FileTypes>,
    #[serde(default)]
    archived: bool,
}

#[derive(Deserialize)]
struct FileTypes {
    version: u64,
    effective: trunk_files::Choices,
}

enum Look {
    Same,
    Now(Snapshot),
    /// A server from before sync 1.0.
    Unknown,
}

pub(crate) fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.len() <= 180
        && slug.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
}

/// `<service>/community/projects/<slug>/trunk.git`. Copies made by Trunk 0.5 are linked to the same address.
pub(crate) fn address(base: &Url, slug: &str) -> Result<Url> {
    if !valid_slug(slug) {
        return Err(Error::usage(
            "Use the project's short name, as in its web address: trunk clone motor-study",
        ));
    }
    base.join(&format!("community/projects/{slug}/trunk.git"))
        .map_err(|_| "Eng Academi's address is not valid.".into())
}

pub(crate) fn linked(project: &Project, session: &Session) -> Result<Url> {
    let url = project.link()?.ok_or_else(|| Error::from("This copy is not connected to a project on Eng Academi. Connect it with trunk link PROJECT."))?;
    if address(session.base(), crate::state::slug_of(&url))
        .ok()
        .as_ref()
        != Some(&url)
    {
        return Err(
            "This copy belongs to a project on another server than the one you are signed in to."
                .into(),
        );
    }
    Ok(url)
}

/// Look at the project and bring what is new. The working copy and local branches stay as they are.
pub fn fetch(project: &Project, session: &Session, task: &Task) -> Result<Fetched> {
    fetch_from(
        project,
        &linked(project, session)?,
        &Api::new(session, task),
    )
}

pub(crate) fn fetch_from(project: &Project, url: &Url, api: &Api) -> Result<Fetched> {
    send_file_types(project, url, api)?;
    let before = project.state(url);
    let odb = project.repo.odb()?;
    let here = |id: &str| Oid::from_str(id).is_ok_and(|id| odb.exists(id));
    // `git gc` may have removed what only the project still uses. Then everything is asked for again.
    let mut cursor = if before.refs.values().all(|id| here(id)) {
        before.cursor
    } else {
        0
    };
    if before.checked_at == 0 && project.head()?.is_some() {
        // Trunk 0.5 made this copy, or Git did, and it may have everything already. An answer to somebody who has read
        // everything names the branches and brings no files.
        let known = u64::from(u32::MAX);
        if let Look::Now(now) = look(api, url, known, None, before.types_version)? {
            if now.refs.values().all(|id| here(id)) {
                return adopt(project, url, &before, now);
            }
        }
    }
    for _ in 0..4 {
        // Of an empty project the whole answer is short, and it also tells whether the project is archived.
        let same = cursor == before.cursor
            && before.checked_at > 0
            && !before.refs.is_empty()
            && unchanged(project, &before)?;
        let now = match look(
            api,
            url,
            cursor,
            same.then_some(before.version),
            before.types_version,
        )? {
            Look::Same => {
                let _lock = project.sync_lock()?;
                project.save_state(&State {
                    checked_at: time::now(),
                    ..project.state(url)
                })?;
                return Ok(Fetched::nothing(url, &before));
            }
            Look::Unknown => {
                legacy::fetch(project, url, api.session, false, api.task)?;
                let refs = project
                    .names(SHARED)?
                    .into_iter()
                    .map(|(name, id)| (name.replacen(SHARED, HEADS, 1), id.to_string()))
                    .collect();
                return adopt(
                    project,
                    url,
                    &before,
                    Snapshot {
                        version: 0,
                        cursor: 0,
                        default_branch: "main".into(),
                        role: String::new(),
                        refs,
                        mode: String::new(),
                        packs: Vec::new(),
                        file_types: None,
                        archived: false,
                    },
                );
            }
            Look::Now(now) => now,
        };
        if now.mode == "git" && now.cursor > cursor {
            match legacy::fetch(project, url, api.session, true, api.task) {
                // Without Git, every pack from the start brings the same objects.
                Err(e) if e.kind() == Kind::NeedsGit && cursor > 0 => {
                    cursor = 0;
                    continue;
                }
                done => done?,
            }
        } else {
            match receive(project, api, &now.packs) {
                Ok(()) => {}
                Err(Trouble::LinkEnded) => continue,
                Err(Trouble::Incomplete) if cursor > 0 => {
                    cursor = 0;
                    continue;
                }
                Err(Trouble::Incomplete) => return Err("The project arrived incomplete. Try again. If it happens again, tell Eng Academi.".into()),
                Err(Trouble::Other(e)) => return Err(e),
            }
        }
        if !now.refs.values().all(|id| here(id)) {
            if cursor == 0 {
                return Err("The project arrived incomplete. Try again. If it happens again, tell Eng Academi.".into());
            }
            cursor = 0;
            continue;
        }
        let types = now.file_types.is_some();
        let fetched = adopt(project, url, &before, now)?;
        let state = project.state(url);
        for (name, words) in not_here(project, &state, &project.names(SHARED)?)? {
            if !before.refs.contains_key(name) {
                api.task.note(words);
            }
        }
        if types && before.checked_at > 0 {
            api.task.note(
                "You chose other file types on the website. The designs here become those files.",
            );
        }
        return Ok(fetched);
    }
    Err(Error::new(
        Kind::Busy,
        "The project keeps changing while it downloads. Try again in a moment.",
    ))
}

/// Whether the project's branches in this copy are still what the last answer said. Somebody may have used Git on them.
fn unchanged(project: &Project, state: &State) -> Result<bool> {
    let ours = project.names(SHARED)?;
    let left = not_here(project, state, &ours)?;
    let theirs = state
        .refs
        .iter()
        .filter(|(name, _)| name.starts_with(HEADS) && !left.contains_key(name.as_str()));
    Ok(ours
        .iter()
        .map(|(name, id)| (name[SHARED.len()..].to_owned(), id.to_string()))
        .eq(theirs.map(|(name, id)| (name[HEADS.len()..].to_owned(), id.clone()))))
}

/// The branches and tags of the project that this computer cannot keep, and why. Each is a file in `.git`. Windows cannot have
/// some of them, and neither it nor macOS tells names apart that differ only in case: there `release` would silently take the
/// place of `Release`. Of those the copy keeps the one that it has.
fn not_here<'s>(
    project: &Project,
    state: &'s State,
    ours: &[(String, Oid)],
) -> Result<BTreeMap<&'s str, String>> {
    let config = project.repo.config()?;
    let alike = place::windows() || config.get_bool("core.ignorecase").unwrap_or(false);
    let ours: HashSet<&str> = ours.iter().map(|(name, _)| &name[SHARED.len()..]).collect();
    let has = |name: &&String| {
        name.strip_prefix(HEADS)
            .is_some_and(|name| ours.contains(name))
    };
    let (first, second): (Vec<_>, Vec<_>) = state.refs.keys().partition(has);
    let (mut kept, mut left) = (HashMap::<String, &str>::new(), BTreeMap::new());
    for name in first.into_iter().chain(second) {
        let short = name.splitn(3, '/').last().unwrap_or_default();
        let twin = kept.get(&name.to_lowercase()).filter(|_| alike);
        let why = match twin {
            _ if !place::fits(Path::new(short)) => place::why_not(short.as_bytes()).to_owned(),
            Some(twin) => format!(
                "because this computer does not tell its name from {}",
                plain(twin)
            ),
            None => {
                kept.insert(name.to_lowercase(), short);
                continue;
            }
        };
        left.insert(
            name.as_str(),
            format!(
                "{} is not here, {why}. It stays in the project.",
                plain(short)
            ),
        );
    }
    Ok(left)
}

/// Tell the website which file types were chosen here while it was out of reach.
fn send_file_types(project: &Project, url: &Url, api: &Api) -> Result<()> {
    for change in project.state(url).types_to_send {
        let address = url
            .join("trunk/file-types")
            .map_err(|_| "Eng Academi's address is not valid.")?;
        let answer = api.send(
            Method::PUT,
            &address,
            &[],
            Payload::Json(&json!({ "types": change.types, "everywhere": change.everywhere })),
        )?;
        let kept: Option<FileTypes> = match answer.status {
            200 => Some(answer.json()?),
            // A server that does not know file types yet, or not this one. The choice stays on this computer.
            404 | 422 => None,
            _ => return Err(refusal(&answer)),
        };
        let _lock = project.sync_lock()?;
        let mut state = project.state(url);
        state.types_to_send.retain(|waiting| *waiting != change);
        if let Some(kept) = kept.filter(|_| state.types_to_send.is_empty()) {
            (state.file_types, state.types_version) = (Some(kept.effective), kept.version);
        }
        project.save_state(&state)?;
    }
    Ok(())
}

fn look(api: &Api, url: &Url, cursor: u64, version: Option<u64>, types: u64) -> Result<Look> {
    let mut address = url
        .join("trunk/sync")
        .map_err(|_| "Eng Academi's address is not valid.")?;
    address
        .query_pairs_mut()
        .append_pair("cursor", &cursor.to_string())
        .append_pair("types", &types.to_string());
    let tag = version.map(|v| format!("\"{v}.{types}\""));
    let headers: Vec<_> = tag
        .iter()
        .map(|tag| ("If-None-Match", tag.as_str()))
        .collect();
    let answer = timed("look at the project", || api.get(&address, &headers))?;
    match answer.status {
        304 => Ok(Look::Same),
        200 => answer.json().map(Look::Now),
        404 if answer.code().is_none() => Ok(Look::Unknown),
        _ => Err(refusal(&answer)),
    }
}

/// Whether the project's server speaks sync 1.0. Also tells whether this account can see the project.
pub(crate) fn is_current(project: &Project, session: &Session, api: &Api) -> Result<bool> {
    let url = linked(project, session)?;
    let state = project.state(&url);
    Ok(!matches!(
        look(
            api,
            &url,
            state.cursor,
            Some(state.version),
            state.types_version
        )?,
        Look::Unknown
    ))
}

fn refusal(answer: &Answer) -> Error {
    let error = answer.error();
    match error.code() {
        Some("not_found") => error.with_message("Eng Academi does not have this project, or your account cannot see it any more. Your copy on this computer is untouched."),
        _ => error,
    }
}

impl Fetched {
    fn nothing(url: &Url, state: &State) -> Self {
        Self {
            project: crate::state::slug_of(url).to_owned(),
            branches: Vec::new(),
            tags: Vec::new(),
            default_branch: state.default_branch.clone(),
            role: state.role.clone(),
            archived: false,
        }
    }
}

/// Record the answer: move the copies of the project's branches, bring new tags, remember how far we read.
fn adopt(project: &Project, url: &Url, before: &State, now: Snapshot) -> Result<Fetched> {
    let _lock = project.sync_lock()?;
    let latest = project.state(url);
    if latest != *before && latest.version > now.version {
        return Ok(Fetched::nothing(url, &latest)); // another command looked later than we did
    }
    let mut state = State {
        url: url.as_str().into(),
        cursor: now.cursor,
        version: now.version,
        default_branch: now.default_branch,
        role: now.role,
        checked_at: time::now(),
        refs: now
            .refs
            .into_iter()
            .filter(|(name, id)| git2::Reference::is_valid_name(name) && Oid::from_str(id).is_ok())
            .collect(),
        ..latest
    };
    if let Some(types) = now.file_types.filter(|_| state.types_to_send.is_empty()) {
        (state.file_types, state.types_version) = (Some(types.effective), types.version);
    }
    let mut fetched = Fetched {
        archived: now.archived,
        ..Fetched::nothing(url, &state)
    };
    let old: BTreeMap<String, Oid> = if before.checked_at == 0 && before.url.is_empty() {
        BTreeMap::new()
    } else {
        project.names(SHARED)?.into_iter().collect()
    };
    let names: Vec<(String, Oid)> = old.iter().map(|(name, id)| (name.clone(), *id)).collect();
    let left = not_here(project, &state, &names)?;
    // Deleted ones first: a new branch may need the folder that an old one's name occupies.
    for (reference, id) in &old {
        let name = &reference[SHARED.len()..];
        if !state.refs.contains_key(&format!("{HEADS}{name}")) {
            project.repo.find_reference(reference)?.delete()?;
            fetched.branches.push(BranchChange {
                name: name.to_owned(),
                change: Change::Deleted,
                commits: 0,
                before: Some(id.to_string()),
                after: None,
            });
        }
    }
    for (name, id) in state
        .refs
        .iter()
        .filter(|(name, _)| !left.contains_key(name.as_str()))
    {
        let id = Oid::from_str(id)?;
        if let Some(short) = name.strip_prefix(HEADS) {
            let reference = format!("{SHARED}{short}");
            let previous = old.get(&reference).copied();
            if previous == Some(id) {
                continue;
            }
            project
                .repo
                .reference(&reference, id, true, "trunk fetch")?;
            let (commits, lost) = previous
                .map(|p| project.distance(id, p))
                .transpose()?
                .unwrap_or_default();
            let change = match previous {
                None => Change::New,
                Some(_) if lost > 0 => Change::Rewritten,
                Some(_) => Change::Updated,
            };
            fetched.branches.push(BranchChange {
                name: short.to_owned(),
                change,
                commits,
                before: previous.map(|p| p.to_string()),
                after: Some(id.to_string()),
            });
        } else if name.starts_with(TAGS) && project.repo.find_reference(name).is_err() {
            // A tag of the same name that this copy already has is never replaced.
            project.repo.reference(name, id, false, "trunk fetch")?;
            fetched.tags.push(name[TAGS.len()..].to_owned());
        }
    }
    project.save_state(&state)?;
    Ok(fetched)
}

/// Connect this copy to a project after checking that this account may use it.
pub fn link(project: &Project, session: &Session, slug: &str, task: &Task) -> Result<Fetched> {
    let url = address(session.base(), slug)?;
    if project.link()?.is_some_and(|previous| previous != url) {
        return Err(
            "This copy already belongs to another project. Start a new folder for this one.".into(),
        );
    }
    let fetched = fetch_from(project, &url, &Api::new(session, task))?;
    project.set_link(&url)?;
    follow(project, task)?;
    Ok(fetched)
}

/// What came of connecting a folder to a project.
#[derive(Clone, Debug, Serialize)]
pub struct Connected {
    #[serde(flatten)]
    pub fetched: Fetched,
    /// The project's files, when they came into the folder.
    pub pulled: Option<Pulled>,
}

/// Connect a folder to a project. A folder that is no project yet becomes one, and a folder without a revision of its own
/// starts from the project's: its files come and lie beside the ones that were there. Where both have a file, the one in
/// the folder stays.
pub fn connect(
    folder: &Path,
    session: &Session,
    slug: &str,
    task: &Task,
) -> Result<(Project, Connected)> {
    let project = match Project::open(folder) {
        Err(e) if e.kind() == Kind::NotFound => {
            let whole =
                |path: &Path| path.parent().is_none() || env::home_dir().as_deref() == Some(path);
            if std::path::absolute(folder).is_ok_and(|folder| whole(&folder)) {
                return Err(Error::usage("Everything in this folder would belong to the project. Make a folder for it, and run trunk link there."));
            }
            // A name that does not exist, or a project that this person cannot see, leaves the folder alone.
            let url = address(session.base(), slug)?;
            look(&Api::new(session, task), &url, 0, None, 0)?;
            Project::init(folder)?
        }
        project => project?,
    };
    let fetched = link(&project, session, slug, task)?;
    let main = &fetched.default_branch;
    let starts = project.head()?.is_none() && project.tip(&format!("{SHARED}{main}")).is_some();
    let pulled = if starts {
        project.repo.set_head(&format!("{HEADS}{main}"))?;
        Some(pull(&project, session, false, task)?)
    } else {
        None
    };
    let connected = Connected { fetched, pulled };
    Ok((project, connected))
}

/// From here on designs are in the folder as the files this person chose, also when they chose others just now.
fn follow(project: &Project, task: &Task) -> Result<()> {
    let _lock = project.lock()?;
    project.catch_up(task)
}

pub fn push(
    project: &Project,
    session: &Session,
    what: What,
    force: bool,
    task: &Task,
) -> Result<Pushed> {
    push_to(
        project,
        &linked(project, session)?,
        &Api::new(session, task),
        what,
        force,
    )
}

fn push_to(project: &Project, url: &Url, api: &Api, what: What, force: bool) -> Result<Pushed> {
    if project.state(url).checked_at == 0 {
        // Trunk 0.5 did not note where the project's branches are.
        fetch_from(project, url, api)?;
    }
    match push_from_here(project, url, api, what, force) {
        // The branch is not where this copy thought. If everything there came from this folder, with an older Trunk or
        // with Git, the push goes on. Otherwise this copy knows now what it lacks, and says so.
        Err(e) if e.code() == Some("stale_ref") && !force => {
            fetch_from(project, url, api)?;
            push_from_here(project, url, api, what, force)
        }
        done => done,
    }
}

/// Push as far as this copy knows where the project's branches are.
fn push_from_here(
    project: &Project,
    url: &Url,
    api: &Api,
    what: What,
    force: bool,
) -> Result<Pushed> {
    let state = project.state(url);
    let mut updates = Vec::new();
    match what {
        What::Branch(name) => {
            let current = project.current_branch()?;
            let name = match name {
                Some(name) => name.to_owned(),
                None => project.on_branch()?,
            };
            let reference = valid_branch(&name)?;
            let elsewhere = project.tip(&reference).is_none() && current.as_ref() != Some(&name);
            if elsewhere {
                let here = project.branches()?.into_iter().map(|branch| branch.name);
                if let Some(meant) = closest(&name, here) {
                    return Err(Error::new(
                        Kind::NotFound,
                        format!("There is no branch called {name}. Did you mean {meant}?"),
                    ));
                }
            }
            let from = if elsewhere { "HEAD" } else { &reference };
            if (elsewhere || current.as_ref() == Some(&name)) && project.head()?.is_none() {
                return Err("There is nothing to push yet. Save a first revision with trunk commit -m TEXT.".into());
            }
            let here = project.revision(from)?.id();
            let shared = format!("{SHARED}{name}");
            // How many revisions the project has more, when it has all of these.
            let behind = || -> Result<Option<usize>> {
                let distance = project
                    .tip(&shared)
                    .map(|there| project.distance(here, there))
                    .transpose()?;
                Ok(distance
                    .filter(|(ahead, behind)| *ahead == 0 && !(force && *behind > 0))
                    .map(|(_, behind)| behind))
            };
            if behind()?.is_some() {
                // Nothing to send, as far as this copy knows. Somebody may have moved or deleted the branch since.
                fetch_from(project, url, api)?;
                if let Some(behind) = behind()? {
                    let mut pushed = Pushed {
                        branches: vec![name],
                        behind,
                        ..Pushed::nothing(url)
                    };
                    send_lost(project, url, api, here, &mut pushed)?;
                    return Ok(pushed);
                }
            }
            let old = project.tip(&shared);
            let missing = old.map_or(Ok(0), |there| project.missing_from(there, &[here]))?;
            if missing > 0 && !force {
                // The project would refuse it, and this copy knows that already.
                let words = if elsewhere {
                    format!("{name} on the project has revisions that you do not have here. See them with trunk compare HEAD trunk/{name}. Then push under another name, or replace it with trunk push {name} --force.")
                } else {
                    before_you(&name)
                };
                return Err(Error::new(Kind::Stale, words));
            }
            updates.push(Update {
                old,
                new: Some(here),
                reference,
                force,
            });
        }
        What::Tags => {
            for (reference, id) in project.names(TAGS)? {
                match state.refs.get(&reference) {
                    None => updates.push(Update { reference, old: None, new: Some(id), force: false }),
                    Some(there) if *there != id.to_string() => api.task.note(format!(
                        "The project has another tag called {}, so yours stays here. Tags do not move.",
                        plain(&reference[TAGS.len()..])
                    )),
                    Some(_) => {}
                }
            }
        }
        What::Delete(name) => {
            let reference = valid_branch(name)?;
            let shared = format!("{SHARED}{name}");
            if project.tip(&shared).is_none() {
                fetch_from(project, url, api)?;
            }
            let old = project.tip(&shared).ok_or_else(|| {
                Error::new(
                    Kind::NotFound,
                    format!("The project has no branch called {name}."),
                )
            })?;
            updates.push(Update {
                reference,
                old: Some(old),
                new: None,
                force: false,
            });
        }
    }
    let mut pushed = Pushed::nothing(url);
    if let [update] = updates.as_slice() {
        pushed.contents(project, &state.default_branch, update)?;
    }
    for part in updates.chunks(100) {
        send(project, url, api, part, &mut pushed)?;
    }
    Ok(pushed)
}

/// A project that came back from a backup can have a revision and not its large files. Everybody who has them sends them with
/// an ordinary push, although there is no revision to send.
fn send_lost(project: &Project, url: &Url, api: &Api, tip: Oid, pushed: &mut Pushed) -> Result<()> {
    let files = project.large_at(&project.repo.find_commit(tip)?.tree()?)?;
    if files.is_empty() {
        return Ok(());
    }
    let cloud = Cloud::new(api, url);
    let cards: Vec<Card> = files.iter().map(|(_, card)| *card).collect();
    // A service that has no answer to this now still has the revisions, and that was the question.
    let lost = cloud.lost(&cards).unwrap_or_default();
    let mut boxes = Vec::new();
    for (name, card) in files.into_iter().filter(|(_, card)| lost.contains(card)) {
        match cloud.send(project, &[card]) {
            Ok((bytes, arrived)) => {
                pushed.bytes += bytes;
                pushed.again.push(name);
                boxes.extend(arrived);
            }
            Err(e) if e.kind() == Kind::NotFound => {} // it is not on this computer either
            Err(e) => return Err(e),
        }
    }
    if !boxes.is_empty() {
        project.store().sent(boxes)?;
    }
    Ok(())
}

fn send(
    project: &Project,
    url: &Url,
    api: &Api,
    updates: &[Update],
    pushed: &mut Pushed,
) -> Result<()> {
    let state = project.state(url);
    let tips: Vec<Oid> = updates.iter().filter_map(|u| u.new).collect();
    let mut known: Vec<Oid> = state
        .refs
        .values()
        .filter_map(|id| Oid::from_str(id).ok())
        .collect();
    known.extend(updates.iter().filter_map(|u| u.old));
    // The contents of large files go first: the project takes no revision that names what it does not have.
    let cloud = Cloud::new(api, url);
    let mut boxes = Vec::new();
    let mut large = |cards: &[Card], pushed: &mut Pushed| -> Result<()> {
        if !cards.is_empty() {
            let (bytes, arrived) = cloud.send(project, cards)?;
            pushed.bytes += bytes;
            boxes.extend(arrived);
        }
        Ok(())
    };
    large(&project.new_cards(&tips, &known)?, pushed)?;
    let (mut thin, mut lacking) = (true, false);
    let answer = loop {
        let pack = project.pack(&tips, &known, thin, api.task);
        let pack = match pack {
            Err(e) if e.code() == Some(IN_HISTORY) => {
                return Err(project.too_large_for_history(&tips, &known)?)
            }
            pack => pack?,
        };
        pushed.bytes += pack.as_ref().map_or(0, |pack| pack.size);
        let answer = match &pack {
            None => request(url, api, updates, state.cursor, None, None, &[])?,
            Some(pack) => match &pack.data {
                Data::Memory(bytes) => request(
                    url,
                    api,
                    updates,
                    state.cursor,
                    Some(&pack.sha256),
                    None,
                    bytes,
                )?,
                Data::File(path, _) => {
                    upload::push(project, url, api, updates, state.cursor, pack, path)?
                }
            },
        };
        // The project lacks something this copy believed it had. Ask what it has, and send complete files.
        if answer.status == 422 && answer.code().as_deref() == Some("invalid_pack") && thin {
            let Look::Now(now) = look(api, url, u64::from(u32::MAX), None, state.types_version)?
            else {
                return Err(answer.error());
            };
            known = now
                .refs
                .values()
                .filter_map(|id| Oid::from_str(id).ok())
                .filter(|id| project.repo.find_object(*id, None).is_ok())
                .collect();
            thin = false;
            continue;
        }
        // It lost some since, or they came here in another way.
        if answer.status == 422 && answer.code().as_deref() == Some("missing_files") && !lacking {
            large(&answer.list::<Vec<Card>>("missing"), pushed)?;
            lacking = true;
            continue;
        }
        break answer;
    };
    #[derive(Deserialize)]
    struct Accepted {
        version: u64,
        cursor: u64,
        #[serde(default)]
        commits: usize,
        web_url: Option<String>,
    }
    let accepted: Option<Accepted> = match answer.status {
        200 => Some(answer.json()?),
        404 if answer.code().is_none() => {
            legacy::push(project, url, api.session, updates, api.task)?;
            None
        }
        _ => return Err(explain(&answer, updates)),
    };

    if !boxes.is_empty() {
        project.store().sent(boxes)?;
        if let Ok(_lock) = project.lock_if_free() {
            project.tidy_store()?;
        }
    }
    let _lock = project.sync_lock()?;
    let mut now = project.state(url);
    for update in updates {
        let short = |prefix: &str| update.reference.strip_prefix(prefix).map(str::to_owned);
        match update.new {
            Some(id) => now.refs.insert(update.reference.clone(), id.to_string()),
            None => now.refs.remove(&update.reference),
        };
        if let Some(name) = short(HEADS) {
            let shared = format!("{SHARED}{name}");
            match update.new {
                Some(id) => {
                    project.repo.reference(&shared, id, true, "trunk push")?;
                    if update.old.is_none() {
                        pushed.created.push(name.clone());
                    }
                    pushed.branches.push(name);
                    if accepted.is_none() {
                        pushed.commits += project.missing_from(id, &known)?;
                    }
                }
                None => {
                    project
                        .repo
                        .find_reference(&shared)
                        .and_then(|mut r| r.delete())
                        .ok();
                    pushed.deleted.push(name);
                }
            }
        } else if let Some(name) = short(TAGS) {
            pushed.tags.push(name);
        }
    }
    if let Some(accepted) = accepted {
        // Past this push when nothing came in between, and where this copy was otherwise.
        now.cursor = now.cursor.max(accepted.cursor);
        if accepted.version == now.version + 1 {
            (now.version, now.checked_at) = (accepted.version, time::now());
        }
        pushed.commits += accepted.commits;
        pushed.web_url = accepted.web_url.or(pushed.web_url.take());
    }
    project.save_state(&now)
}

pub(crate) fn request(
    url: &Url,
    api: &Api,
    updates: &[Update],
    cursor: u64,
    sha256: Option<&str>,
    upload: Option<&str>,
    pack: &[u8],
) -> Result<Answer> {
    let id = |id: Option<Oid>| id.unwrap_or(Oid::ZERO_SHA1).to_string();
    let list: Vec<_> = updates
        .iter()
        .map(
            |u| json!({ "ref": u.reference, "old": id(u.old), "new": id(u.new), "force": u.force }),
        )
        .collect();
    let words =
        json!({ "updates": list, "cursor": cursor, "pack_sha256": sha256, "upload": upload })
            .to_string();
    let head = [&(words.len() as u32).to_be_bytes()[..], words.as_bytes()].concat();
    let address = url
        .join("trunk/push")
        .map_err(|_| "Eng Academi's address is not valid.")?;
    timed("send the pack", || {
        api.send(Method::POST, &address, &[], Payload::Push(&head, pack))
    })
}

fn before_you(name: &str) -> String {
    format!("Someone pushed to {name} before you. Run trunk pull, then trunk push.")
}

/// Say in one sentence why the project did not take a push, and what to run next.
fn explain(answer: &Answer, updates: &[Update]) -> Error {
    let error = refusal(answer);
    let Some(name) = updates.iter().find_map(|u| u.reference.strip_prefix(HEADS)) else {
        return error;
    };
    let forced = updates.iter().any(|u| u.force);
    match error.code() {
        Some("stale_ref") if forced => error.with_message(format!(
            "{name} moved on the project since you last looked. Run trunk fetch and trunk compare {name} trunk/{name}, then decide again whether to replace it."
        )),
        Some("stale_ref" | "not_fast_forward") if updates.iter().any(|u| u.old.is_none()) => error.with_message(format!(
            "The project already has a branch called {name} that you have not looked at. Run trunk pull first, or push under another name."
        )),
        Some("stale_ref" | "not_fast_forward") => error.with_message(before_you(name)),
        _ => error,
    }
}

/// Bring the project's version of the current branch into the working copy. With `merge`, branches that both moved
/// on are combined. Without it, the answer says what would happen.
pub fn pull(project: &Project, session: &Session, merge: bool, task: &Task) -> Result<Pulled> {
    let branch = project.on_branch()?;
    let fetched = fetch(project, session, task)?;
    follow(project, task)?;
    let shared = project.tip(&format!("{SHARED}{branch}"));
    let here = project.head()?.map(|c| c.id());
    let Some(there) = shared else {
        return Err(Error::new(
            Kind::NotFound,
            match here {
                Some(_) => format!("The project has no branch called {branch} yet. Share yours with trunk push."),
                None if fetched.archived => ARCHIVED.into(),
                None if fetched.default_branch.is_empty() || fetched.default_branch == branch => "The project has no revisions yet. Save your first one and push it.".into(),
                None => format!("The project has no branch called {branch}. Its main branch is {0}: run trunk branch {0} trunk/{0} and trunk switch {0}.", fetched.default_branch),
            },
        ));
    };
    let mut pulled = Pulled {
        project: fetched.project,
        branch: branch.clone(),
        result: Merged::UpToDate,
        commits: Vec::new(),
        files: Vec::new(),
    };
    let (ahead, behind) = here
        .map(|here| project.distance(here, there))
        .transpose()?
        .unwrap_or((0, 1));
    if behind == 0 {
        return Ok(pulled);
    }
    if ahead > 0 && !merge {
        return Err(both_moved(
            project,
            here.expect("ahead"),
            there,
            ahead,
            behind,
        )?);
    }
    let target = project.repo.find_commit(there)?;
    let before = here
        .map(|id| project.repo.find_commit(id)?.tree())
        .transpose()?;
    // Large files arrive before anything moves. When both sides moved on, only what the other one changed is needed.
    let parted = match here.filter(|_| ahead > 0) {
        Some(here) => project.parted(&project.repo.find_commit(here)?, &target)?,
        None => None,
    };
    let known = match (&parted, ahead) {
        (Some(parted), _) => Some(parted.tree()?),
        (None, 0) => before.clone(),
        (None, _) => None,
    };
    let (url, api) = (linked(project, session)?, Api::new(session, task));
    Cloud::new(&api, &url).bring(project, known.as_ref(), &target.tree()?, task)?;
    if ahead > 0 {
        pulled.result = project.merge(&format!("trunk/{branch}"), task)?;
    } else {
        let _lock = project.lock()?;
        project.not_merging()?;
        let coming = crate::cloud::paths(project, before.as_ref(), Some(&target.tree()?))?;
        let edited = project.files(true)?;
        let mine: Vec<String> = edited
            .iter()
            .filter(|e| e.staged.is_some() || e.unstaged != Some(crate::worktree::Edit::Untracked))
            .filter(|e| coming.contains(e.design.as_ref().map_or(e.path.as_path(), Path::new)))
            .map(|e| plain(&e.path.to_string_lossy()))
            .collect();
        if !mine.is_empty() {
            return Err(Error::conflict(
                format!("You changed {} and have not committed it, and the project has a newer version. Save yours with trunk commit -m TEXT, then run trunk pull again.", name_a_few(&mine)),
                mine,
            ));
        }
        if here.is_none() {
            project.begin(&branch, &target, task)?;
        } else {
            project.advance(
                &format!("{HEADS}{branch}"),
                &target,
                "trunk pull: Fast-forward",
                task,
            )?;
        }
        pulled.result = Merged::FastForward {
            commit: there.to_string(),
        };
    }
    if let Ok(_lock) = project.lock_if_free() {
        project.tidy_store()?;
    }
    pulled.commits = project.between(here, there, 100)?;
    let after = project.head()?.expect("just moved").tree()?;
    pulled.files = project.changed_files(before.as_ref(), &after)?;
    Ok(pulled)
}

fn both_moved(
    project: &Project,
    here: Oid,
    there: Oid,
    ahead: usize,
    behind: usize,
) -> Result<Error> {
    let commits = |n: usize| format!("{n} commit{}", if n == 1 { "" } else { "s" });
    let start = format!(
        "You and the project both moved on: {} here, {} there.",
        commits(ahead),
        commits(behind)
    );
    let (ours, theirs) = (
        project.repo.find_commit(here)?,
        project.repo.find_commit(there)?,
    );
    let (both, clean) = project.changed_on_both_sides(&ours, &theirs)?;
    let names = project.names_here(&both, Some(&theirs.tree()?));
    let edited: Vec<String> = project
        .files(false)?
        .iter()
        .map(|f| plain(&f.path.to_string_lossy()))
        .collect();
    if !edited.is_empty() {
        let words = format!("{start} Save your changes in {} with trunk commit -m TEXT, then run trunk pull --merge.", name_a_few(&edited));
        return Ok(Error::conflict(words, names));
    }
    let rest = match (names.is_empty(), clean) {
        (true, _) => "No file was changed on both sides, so trunk pull --merge combines them.".to_owned(),
        (false, true) => format!("{} changed on both sides, in different places, so trunk pull --merge combines them.", name_a_few(&names)),
        (false, false) => format!("{} changed on both sides. Run trunk pull --merge: it combines everything else and asks you about that.", name_a_few(&names)),
    };
    Ok(Error::conflict(format!("{start} {rest}"), names))
}

/// Pull, then push what the project does not have.
pub fn sync(
    project: &Project,
    session: &Session,
    merge: bool,
    task: &Task,
) -> Result<(Option<Pulled>, Option<Pushed>)> {
    let branch = project.on_branch()?;
    let pulled = match pull(project, session, merge, task) {
        Ok(pulled) => Some(pulled),
        // The project does not have this branch yet, and this push brings it.
        Err(e) if e.kind() == Kind::NotFound && e.code().is_none() && project.head()?.is_some() => {
            None
        }
        Err(e) => return Err(e),
    };
    let here = project.head()?.map(|c| c.id());
    if here.is_none() || here == project.tip(&format!("{SHARED}{branch}")) {
        return Ok((pulled, None));
    }
    let pushed = push(project, session, What::Branch(None), false, task)?;
    Ok((pulled, Some(pushed)))
}

#[derive(Clone, Debug, Serialize)]
pub struct Cloned {
    pub project: String,
    #[serde(serialize_with = "crate::worktree::lossy")]
    pub path: PathBuf,
    /// None when the project has no revisions yet.
    pub branch: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub archived: bool,
    /// Large files that stayed in the cloud.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub away: Vec<Away>,
}

/// Make a working copy in a new folder. The folder appears when it is complete. A clone that was cut off
/// continues from what it already has when the same clone is started again.
pub fn clone(
    session: &Session,
    slug: &str,
    destination: &Path,
    branch: Option<&str>,
    task: &Task,
) -> Result<Cloned> {
    clone_with(session, slug, destination, branch, false, task)
}

/// The same, and with `without_large` the large files stay in the cloud until somebody asks for them.
pub fn clone_with(
    session: &Session,
    slug: &str,
    destination: &Path,
    branch: Option<&str>,
    without_large: bool,
    task: &Task,
) -> Result<Cloned> {
    let url = address(session.base(), slug)?;
    branch.map(valid_branch).transpose()?;
    let destination = std::path::absolute(destination)?;
    let (Some(parent), Some(name)) = (destination.parent(), destination.file_name()) else {
        return Err(Error::usage(
            "Give a new folder for the copy, as in trunk clone motor-study motor-study.",
        ));
    };
    if destination.symlink_metadata().is_ok() {
        return Err(format!(
            "{} already exists. Choose a new folder.",
            destination.display()
        )
        .into());
    }
    let mut hidden = std::ffi::OsString::from(".trunk-clone-");
    hidden.push(name);
    let part = parent.join(hidden);
    let usable = Project::open(&part)
        .ok()
        .filter(|p| p.link().ok().flatten().as_ref() == Some(&url));
    let project = match usable {
        Some(project) => project,
        None => {
            if part.exists() {
                discard(&part)?;
            }
            fs::create_dir(&part)
                .map_err(|e| format!("Cannot write in {}: {e}.", parent.display()))?;
            let project = Project::init(&part)?;
            project.set_link(&url)?;
            project
        }
    };
    if without_large {
        project.leave_large_in_cloud()?;
    }
    let chosen = fill(&project, &url, &Api::new(session, task), branch);
    let away = project.away()?;
    drop(project);
    let (chosen, archived) = match chosen {
        Ok(chosen) => chosen,
        Err(e) => {
            // What arrived is worth keeping only when trying again can finish it.
            if !matches!(e.kind(), Kind::Offline | Kind::Busy | Kind::Cancelled) {
                discard(&part).ok();
            }
            return Err(e);
        }
    };
    publish(&part, &destination)?;
    Ok(Cloned {
        project: slug.to_owned(),
        path: destination,
        branch: chosen,
        archived,
        away,
    })
}

/// Returns the branch that is checked out, and whether the project is archived.
fn fill(
    project: &Project,
    url: &Url,
    api: &Api,
    branch: Option<&str>,
) -> Result<(Option<String>, bool)> {
    let _only = project.lock()?;
    let fetched = fetch_from(project, url, api)?;
    let names = project.names(SHARED)?;
    let Some((first, _)) = names.first() else {
        return match branch {
            Some(name) if name != "main" => Err(Error::new(
                Kind::NotFound,
                format!("The project has no revisions yet, so it has no branch called {name}."),
            )),
            _ => Ok((None, fetched.archived)),
        };
    };
    let has = |name: &str| {
        names
            .iter()
            .any(|(reference, _)| &reference[SHARED.len()..] == name)
    };
    let chosen = match branch {
        Some(name) if has(name) => name.to_owned(),
        Some(name) => {
            let list: Vec<String> = names
                .iter()
                .map(|(r, _)| plain(&r[SHARED.len()..]))
                .collect();
            return Err(Error::new(
                Kind::NotFound,
                format!(
                    "The project has no branch called {name}. It has {}.",
                    name_a_few(&list)
                ),
            ));
        }
        None if has(&fetched.default_branch) => fetched.default_branch,
        None => first[SHARED.len()..].to_owned(),
    };
    let target = project
        .tip(&format!("{SHARED}{chosen}"))
        .ok_or("The project's branch does not point to a revision.")?;
    let target = project.repo.find_commit(target)?;
    Cloud::new(api, url).bring(project, None, &target.tree()?, api.task)?;
    project.advance(
        &format!("{HEADS}{chosen}"),
        &target,
        "trunk clone",
        api.task,
    )?;
    project.tidy_store()?;
    Ok((Some(chosen), fetched.archived))
}

/// On Windows, a virus scanner may hold new files for a moment.
fn publish(part: &Path, destination: &Path) -> Result<()> {
    for attempt in 0.. {
        match fs::rename(part, destination) {
            Ok(()) => return Ok(()),
            Err(e)
                if cfg!(windows)
                    && attempt < 40
                    && e.kind() == std::io::ErrorKind::PermissionDenied =>
            {
                std::thread::sleep(std::time::Duration::from_millis(50))
            }
            Err(e) => {
                return Err(format!(
                "The copy is complete but could not be named {}: {e}. Run the same command again.",
                destination.display()
            )
                .into())
            }
        }
    }
    unreachable!()
}
