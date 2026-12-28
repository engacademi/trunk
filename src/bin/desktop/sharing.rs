//! Doing what the button says: commit, pull, settle what both sides changed, and push.
use super::words::{a_few, clean, count};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::Arc,
};
use trunk::{merge::Merged, sync, working_files::Take, Error, Kind, Project, Session, Task};

/// Everything the work needs to know, so that it does not depend on the window while it runs.
pub struct Order {
    pub root: PathBuf,
    /// None when nobody is signed in. Then only the commit happens.
    pub session: Option<Arc<Session>>,
    pub commit: Option<Commit>,
    /// What to keep of files that both sides changed.
    pub keep: BTreeMap<PathBuf, Take>,
    /// Go on when an edit gives up something that its design had.
    pub accept_losses: bool,
    /// Whether to push after pulling. A person who may only read never pushes.
    pub push: bool,
}

#[derive(Clone, Default)]
pub struct Commit {
    /// Every changed file, or only these.
    pub only: Option<Vec<PathBuf>>,
    pub message: String,
}

#[derive(Debug, Default, PartialEq)]
pub struct Done {
    pub words: String,
    /// An unfinished merge that needs the person.
    pub undecided: bool,
    /// What did not happen, because edits that are not committed would be in the way.
    pub refused: Option<Step>,
    /// Whether the cloud answered. None for work that did not need it.
    pub cloud: Option<bool>,
}

impl Done {
    pub fn said(words: impl Into<String>) -> Self {
        Self {
            words: words.into(),
            ..Self::default()
        }
    }
    fn undecided(words: impl Into<String>) -> Self {
        Self {
            undecided: true,
            ..Self::said(words)
        }
    }
}

/// Others may push between our pull and our push. After this many times something else is wrong.
const TRIES: usize = 5;

pub fn carry_out(order: &Order, task: &Task) -> Result<Done, Error> {
    let mut project = Project::open(&order.root)?;
    project.accept_losses = order.accept_losses;
    let mut said = Vec::new();
    if let Some(wanted) = &order.commit {
        let made = commit(&project, wanted)?;
        said.push(format!("Committed {}.", count(made.files, "file")));
        said.extend(made.notes);
    }
    let Some(session) = &order.session else {
        if project.is_merging() {
            if !settle(&project, &order.keep)? {
                return Ok(Done::undecided(said.join(" ")));
            }
            said.push("Combined.".into());
        }
        return Ok(Done::said(said.join(" ")));
    };
    let (mut pulled, mut pushed) = (0, 0);
    for attempt in 1.. {
        if project.is_merging() && !settle(&project, &order.keep)? {
            return Ok(Done::undecided(said.join(" ")));
        }
        let step = if order.push {
            sync::sync(&project, session, true, task)
        } else {
            sync::pull(&project, session, true, task).map(|pulled| (Some(pulled), None))
        };
        match step {
            Ok((from, to)) => {
                pulled += from.map_or(0, |p| {
                    if p.result == Merged::UpToDate {
                        0
                    } else {
                        p.commits.len()
                    }
                });
                pushed += to.map_or(0, |p| p.commits);
                break;
            }
            Err(e) if e.kind() == Kind::Conflict && project.is_merging() => {
                pulled += project.beside_cloud()?.pull
            }
            Err(e) if e.kind() == Kind::Stale && attempt < TRIES => {}
            Err(e) if e.kind() == Kind::Offline && !said.is_empty() => {
                said.push("Push when you are online again.".into());
                return Ok(Done {
                    cloud: Some(false),
                    ..Done::said(said.join(" "))
                });
            }
            Err(e) if e.kind() == Kind::Cancelled && !said.is_empty() => {
                said.push("Stopped before the push.".into());
                return Ok(Done::said(said.join(" ")));
            }
            Err(e) => return Err(e),
        }
    }
    match (pulled, pushed) {
        (0, 0) if said.is_empty() => said.push("Up to date.".into()),
        (0, 0) => {}
        (n, 0) => said.push(format!("Pulled {}.", count(n, "commit"))),
        (0, n) => said.push(format!("Pushed {}.", count(n, "commit"))),
        (a, b) => said.push(format!("Pulled {} and pushed {b}.", count(a, "commit"))),
    }
    Ok(Done {
        cloud: Some(true),
        ..Done::said(said.join(" "))
    })
}

pub fn commit(project: &Project, wanted: &Commit) -> Result<trunk::worktree::Committed, Error> {
    if project.identity().is_none() {
        return Err(Error::new(
            Kind::SignIn,
            "Sign in once, so that your commits carry your name.",
        ));
    }
    let Some(only) = &wanted.only else {
        return project.commit(&wanted.message);
    };
    // Somebody may have staged other files in a terminal. The ticks in the window are what counts here.
    let others: Vec<PathBuf> = project
        .files(true)?
        .into_iter()
        .filter(|f| f.staged.is_some() && !only.contains(&f.path))
        .map(|f| f.path)
        .collect();
    if !others.is_empty() {
        project.unstage(&others)?;
    }
    let notes = project.add(only)?;
    let mut made = project.commit_staged(&wanted.message)?;
    made.notes.extend(notes);
    Ok(made)
}

/// Go to another branch, or bring its work into this one.
pub fn change_branch(project: &Project, step: &Step, task: &Task) -> Result<Done, Error> {
    match attempt(project, step, task) {
        // A file was saved just now, and the window has not seen it yet.
        Err(e)
            if e.kind() == Kind::Conflict
                && !project.is_merging()
                && !project.files(false)?.is_empty() =>
        {
            Ok(Done {
                refused: Some(step.clone()),
                ..Done::default()
            })
        }
        done => done,
    }
}

fn attempt(project: &Project, step: &Step, task: &Task) -> Result<Done, Error> {
    match step {
        Step::Switch(name) => {
            if !project.branches()?.iter().any(|b| b.name == *name) {
                project.create_branch(name, Some(&format!("trunk/{name}")))?;
            }
            project.switch(name, task)?;
            Ok(Done::said(format!("You are on {} now.", clean(name))))
        }
        Step::Merge(source) => {
            let name = clean(source.strip_prefix("trunk/").unwrap_or(source));
            match project.merge(source, task) {
                Ok(Merged::UpToDate) => Ok(Done::said(format!(
                    "This branch has everything of {name} already."
                ))),
                Ok(_) => Ok(Done::said(format!("Merged {name}."))),
                // Both branches changed the same thing. The home page asks what to keep.
                Err(e) if e.kind() == Kind::Conflict && project.is_merging() => {
                    Ok(Done::undecided(""))
                }
                Err(e) => Err(e),
            }
        }
    }
}

/// Something that needs every change to be committed first.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    Switch(String),
    /// A branch here, or one of the cloud as `trunk/NAME`.
    Merge(String),
}

/// Settle an unfinished merge with the choices a person made. False when some are missing.
fn settle(project: &Project, keep: &BTreeMap<PathBuf, Take>) -> Result<bool, Error> {
    let mut open = false;
    for file in project.conflicts()? {
        match keep.get(&file.path) {
            Some(take) => project.resolve(&[file.path], *take)?,
            None => open = true,
        }
    }
    if !open {
        project.finish_merge()?;
    }
    Ok(!open)
}

/// What to call a commit nobody described: the change itself when Trunk can tell, or the files.
pub fn suggestion(files: &[(&Path, super::seen::State, &[String])]) -> String {
    use super::seen::State;
    let name = |path: &Path| clean(&path.file_name().unwrap_or_default().to_string_lossy());
    let verb = |state: State| match state {
        State::New => "Add",
        State::Deleted => "Delete",
        State::Edited => "Update",
    };
    match files {
        [] => String::new(),
        // "4 lines added" says less than the name of the file.
        [(path, State::Edited, [words, rest @ ..])]
            if !words.starts_with(|c: char| c.is_ascii_digit()) =>
        {
            let stem = clean(&path.file_stem().unwrap_or_default().to_string_lossy());
            let more = if rest.is_empty() {
                String::new()
            } else {
                format!(" and {} more", rest.len())
            };
            let text = format!("{stem}: {}{more}", shorter(&clean(words)));
            if text.chars().count() <= 72 {
                text
            } else {
                format!("Update {}", name(path))
            }
        }
        [(path, state, _)] => format!("{} {}", verb(*state), name(path)),
        many => {
            let same = many.iter().all(|f| f.1 == many[0].1);
            let names: Vec<String> = many.iter().map(|f| name(f.0)).collect();
            format!(
                "{} {}",
                if same { verb(many[0].1) } else { "Update" },
                a_few(&names)
            )
        }
    }
}

/// "R1 · Resistor: resistance 100 Ω → 47 Ω, −53 Ω (−53%)" as a message says it: "R1 resistance 100 Ω → 47 Ω".
fn shorter(words: &str) -> String {
    let parts = words
        .split_once(" · ")
        .and_then(|(thing, rest)| Some((thing, rest.split_once(": ")?.1)));
    let Some((thing, what)) = parts else {
        return words.replacen(": ", " ", 1);
    };
    let step = what
        .rsplit_once(", ")
        .filter(|(_, step)| step.ends_with(')'));
    format!("{thing} {}", step.map_or(what, |(what, _)| what))
}

#[cfg(test)]
mod tests {
    use super::super::seen::State::*;
    use super::*;

    #[test]
    fn edits_in_the_way_of_another_branch_are_named_and_not_an_error() {
        let folder = tempfile::tempdir().unwrap();
        let project = Project::init(folder.path()).unwrap();
        project.set_identity("Ada", "ada@example.org").unwrap();
        let commit = |text: &str| {
            std::fs::write(folder.path().join("notes.md"), text).unwrap();
            self::commit(
                &project,
                &Commit {
                    only: None,
                    message: text.into(),
                },
            )
            .unwrap();
        };
        let go = || change_branch(&project, &Step::Switch("other".into()), &Task::quiet()).unwrap();
        commit("one");
        project.create_branch("other", None).unwrap();
        commit("two");
        std::fs::write(folder.path().join("parts.txt"), "R1").unwrap();
        assert_eq!(
            go(),
            Done {
                refused: Some(Step::Switch("other".into())),
                ..Done::default()
            }
        );
        commit("three");
        assert_eq!(go(), Done::said("You are on other now."));
    }

    #[test]
    fn a_suggested_message_says_what_changed() {
        let words = |list: &[&str]| list.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        let (one, two, long) = (
            words(&["R3: 1 kΩ to 2.2 kΩ"]),
            words(&["C5 added", "R1 removed"]),
            words(&[&"x".repeat(80)]),
        );
        let amp = Path::new("circuits/amp.kicad_sch");
        assert_eq!(suggestion(&[]), "");
        assert_eq!(suggestion(&[(amp, Edited, &one)]), "amp: R3 1 kΩ to 2.2 kΩ");
        assert_eq!(
            suggestion(&[(amp, Edited, &two)]),
            "amp: C5 added and 1 more"
        );
        assert_eq!(
            suggestion(&[(Path::new("notes.md"), Edited, &words(&["4 lines added"]))]),
            "Update notes.md"
        );
        let exact = words(&["R1 · Resistor: resistance 100 Ω → 47 Ω, −53 Ω (−53%)"]);
        assert_eq!(
            suggestion(&[(amp, Edited, &exact)]),
            "amp: R1 resistance 100 Ω → 47 Ω"
        );
        assert_eq!(suggestion(&[(amp, Edited, &long)]), "Update amp.kicad_sch");
        assert_eq!(suggestion(&[(amp, New, &one)]), "Add amp.kicad_sch");
        let (a, b, c) = (Path::new("a.md"), Path::new("b.md"), Path::new("c.md"));
        assert_eq!(
            suggestion(&[(a, Deleted, &[]), (b, Deleted, &[])]),
            "Delete a.md and b.md"
        );
        assert_eq!(
            suggestion(&[(a, New, &[]), (b, Edited, &[]), (c, New, &[])]),
            "Update a.md, b.md and 1 more"
        );
    }
}
