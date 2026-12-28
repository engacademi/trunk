//! Large files in push, pull and clone, and what people ask for by name: bringing a file, or leaving it in the cloud.
use super::{
    cloud::Cloud,
    folder::{key, path_from},
    *,
};
use crate::{api::Api, session::Session, sync::linked, worktree::lossy};

/// Set in a copy whose large files stay in the cloud until somebody asks for them.
const IN_CLOUD: &str = "trunk.leaveLargeInCloud";

/// A large file of the revision that is checked out, and not in the folder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Away {
    #[serde(serialize_with = "lossy")]
    pub path: PathBuf,
    pub size: u64,
    /// It should be here and could not be had, for example without a connection. The others were left in the cloud on
    /// purpose.
    pub wanted: bool,
}

impl Project {
    /// The large files that are only in the cloud.
    pub fn away(&self) -> Result<Vec<Away>> {
        let record = self.large_record();
        let held = self.held(&self.repo.index()?)?;
        let mut away = Vec::new();
        for (path, held) in held {
            let shown = record.shown(&path);
            let file = path_from(&path);
            // The text of a card that stock Git wrote is no file either.
            let full = self.root().join(&file).symlink_metadata();
            let here =
                full.is_ok_and(|meta| !meta.is_file() || self.card_on_disk(&file, &meta).is_none());
            if !here && shown.is_none_or(|shown| shown.here.is_none()) {
                away.push(Away {
                    path: file,
                    size: held.card.size,
                    wanted: shown.is_none_or(|shown| shown.wanted),
                });
            }
        }
        Ok(away)
    }

    pub(crate) fn leave_large_in_cloud(&self) -> Result<()> {
        let mut config = self.repo.config()?.open_level(git2::ConfigLevel::Local)?;
        Ok(config.set_bool(IN_CLOUD, true)?)
    }

    pub(super) fn leaves_large_in_cloud(&self) -> bool {
        self.repo
            .config()
            .and_then(|config| config.get_bool(IN_CLOUD))
            .unwrap_or(false)
    }

    /// The large files that the folder needs when it moves from one revision to another, and lacks.
    fn needed(&self, from: Option<&Tree>, to: &Tree) -> Result<Vec<(PathBuf, Card)>> {
        let record = self.large_record();
        let leave = self.leaves_large_in_cloud();
        let mut paths: Vec<PathBuf> = crate::cloud::paths(self, from, Some(to))?
            .into_iter()
            .collect();
        let mut needed = Vec::new();
        for (path, held) in self.large_among(&mut paths, None, Some(to)) {
            let Some(held) = held else { continue };
            let wanted = match record.shown(&key(&path)) {
                Some(shown) => shown.here.is_some() || shown.wanted,
                None => !leave,
            };
            if wanted && !self.folder_has(&path, held.card, &record)? {
                needed.push((path, held.card));
            }
        }
        for path in record.cards() {
            let path = path_from(path);
            let shown = record.shown(&key(&path)).copied().unwrap_or_default();
            let same =
                shown.wanted && shown.card.is_some() && shown.card == self.card_in(to, &path);
            if same && needed.iter().all(|(other, _)| *other != path) {
                needed.push((path, shown.card.expect("just seen")));
            }
        }
        Ok(needed)
    }

    fn folder_has(&self, path: &Path, card: Card, record: &Record) -> Result<bool> {
        let meta = self.root().join(path).symlink_metadata();
        Ok(
            meta.is_ok_and(|meta| meta.is_file() && meta.len() == card.size)
                && self
                    .identify(path, record)?
                    .is_some_and(|seen| seen.id == card.id),
        )
    }
}

impl Cloud<'_> {
    /// Bring what the folder needs for `to`, whole and checked, into the store. Moving there is then a matter of this
    /// computer alone.
    pub fn bring(
        &self,
        project: &Project,
        from: Option<&Tree>,
        to: &Tree,
        task: &Task,
    ) -> Result<()> {
        let files = project.needed(from, to)?;
        self.bring_files(project, &files, task)
    }

    fn bring_files(&self, project: &Project, files: &[(PathBuf, Card)], task: &Task) -> Result<()> {
        if files.is_empty() {
            return Ok(());
        }
        self.expect(files);
        let cards: Vec<Card> = files.iter().map(|(_, card)| *card).collect();
        project.gather(&project.large_record(), &cards, Some(self), task)
    }
}

/// Bring large files that are only in the cloud into the folder: those at these paths, or all of them.
pub fn get(
    project: &Project,
    session: &Session,
    paths: &[PathBuf],
    task: &Task,
) -> Result<Vec<Away>> {
    let mut away = project.away()?;
    if !paths.is_empty() {
        away.retain(|file| paths.iter().any(|path| file.path.starts_with(path)));
    }
    if away.is_empty() {
        return Ok(away);
    }
    let (url, api) = (linked(project, session)?, Api::new(session, task));
    let index = project.repo.index()?;
    let held = project.held(&index)?;
    let files: Vec<(PathBuf, Card)> = away
        .iter()
        .filter_map(|file| Some((file.path.clone(), held.get(&key(&file.path))?.card)))
        .collect();
    Cloud::new(&api, &url).bring_files(project, &files, task)?;
    let _lock = project.lock()?;
    project.put_back(
        &files.into_iter().map(|(path, _)| path).collect::<Vec<_>>(),
        task,
    )?;
    project.tidy_store()?;
    Ok(away)
}

/// Bring the contents that a revision, or the index without one, has at these paths. They wait beside the folder, so that
/// restoring or exporting them is a matter of this computer alone.
pub fn bring(
    project: &Project,
    session: &Session,
    revision: Option<&str>,
    paths: &[PathBuf],
    task: &Task,
) -> Result<()> {
    let tree = revision
        .map(|name| Ok::<_, Error>(project.revision(name)?.tree()?))
        .transpose()?;
    let held = project.held_at(tree.as_ref(), paths)?;
    let files: Vec<(PathBuf, Card)> = held
        .into_iter()
        .map(|(path, held)| (path, held.card))
        .collect();
    let (url, api) = (linked(project, session)?, Api::new(session, task));
    Cloud::new(&api, &url).bring_files(project, &files, task)
}

/// Remove large files from the folder, once the project has said that it has them. They stay a part of every revision.
/// Returns the ones that left.
pub fn offload(
    project: &Project,
    session: &Session,
    paths: &[PathBuf],
    task: &Task,
) -> Result<Vec<Away>> {
    let held = project.held_at(None, paths)?;
    let mut files = Vec::new();
    for path in paths {
        if !held.keys().any(|file| file.starts_with(path)) {
            let name = plain(&path.to_string_lossy());
            let there = project.root().join(path).symlink_metadata().is_ok();
            return Err(Error::new(Kind::NotFound, match there {
                true => format!("{name} is not a large file of the last revision, so there is nothing to leave in the cloud. Files of {} or more are, once they are committed.", size(LARGE)),
                false => format!("There is no file called {name}."),
            }));
        }
    }
    let changed: Vec<String> = project
        .files(true)?
        .iter()
        .filter(|file| held.contains_key(&file.path))
        .map(|file| plain(&file.path.to_string_lossy()))
        .collect();
    if !changed.is_empty() {
        return Err(Error::conflict(format!("You changed {} since the last revision, and only this computer has that. Save it with trunk commit -m TEXT and share it with trunk push first.", name_a_few(&changed)), changed));
    }
    for (path, held) in held {
        if project.root().join(&path).symlink_metadata().is_ok() {
            files.push((path, held));
        }
    }
    let (url, api) = (linked(project, session)?, Api::new(session, task));
    let cards: Vec<Card> = files.iter().map(|(_, held)| held.card).collect();
    let there = Cloud::new(&api, &url).has(&cards)?;
    let missing: Vec<String> = files
        .iter()
        .filter(|(_, held)| !there.contains(&held.card.id))
        .map(|(path, _)| plain(&path.to_string_lossy()))
        .collect();
    if !missing.is_empty() {
        return Err(Error::conflict(
            format!(
                "The cloud does not have {} yet. Share it with trunk push first.",
                name_a_few(&missing)
            ),
            missing,
        ));
    }
    let _lock = project.lock()?;
    project.leave_in_cloud(files)
}
