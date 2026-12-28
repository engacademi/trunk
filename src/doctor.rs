//! `trunk doctor`: what this computer has, what is wrong, and what to do about it.
use crate::{
    account,
    api::{self, Api},
    engine::megabytes,
    error::{Kind, Result},
    git,
    project::Project,
    session::{Session, Vault},
    sync,
    task::Task,
    time,
};
use serde::Serialize;
use std::{
    path::Path,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Good,
    /// Works, with something worth knowing.
    Note,
    /// Needs the person.
    Problem,
}

#[derive(Clone, Debug, Serialize)]
pub struct Check {
    pub about: &'static str,
    pub state: State,
    pub words: String,
}

/// A clock that is wrong by more than this makes certificates and sessions look expired.
const TOLERATED: i64 = 300;

/// Look at everything Trunk depends on. Changes nothing but the last known state of the cloud.
pub fn examine(cwd: &Path, task: &Task) -> Vec<Check> {
    let mut checks = Vec::new();
    let mut say = |about, state, words: String| {
        checks.push(Check {
            about,
            state,
            words,
        })
    };
    say(
        "trunk",
        State::Good,
        format!("Trunk {} on {}", env!("CARGO_PKG_VERSION"), api::system()),
    );
    match git::version() {
        Some(version) => say("git", State::Good, format!("Git {version}, for hooks, filters, signing and shelving")),
        None => say("git", State::Note, format!("Git is not installed. Trunk works without it, except for hooks, filters, signing and shelving. Get it from {}", git::DOWNLOADS)),
    }
    let base = match account::api_base() {
        Ok(base) => base,
        Err(e) => {
            say("network", State::Problem, e.to_string());
            return checks;
        }
    };
    let session = Session::restore();
    let place = Vault::of(&base).place();
    match &session {
        Ok(session) if !session.is_saved() => say("account", State::Good, "Signed in with TRUNK_TOKEN, which is not stored".into()),
        Ok(session) if session.renews() => say("account", State::Good, format!("Signed in as {}, kept in {place}", session.username())),
        Ok(session) => say("account", State::Note, format!("Signed in as {}. This session cannot renew itself: run trunk auth login for one that does", session.username())),
        Err(e) => say("account", if e.kind() == Kind::SignIn { State::Note } else { State::Problem }, format!("Not signed in. {e}")),
    }

    let started = Instant::now();
    match api::ask_once(&base, "auth/me", Duration::from_secs(8)) {
        Ok(answer) => {
            say(
                "network",
                State::Good,
                format!(
                    "Eng Academi answered in {} ms{}",
                    started.elapsed().as_millis(),
                    api::through(&base)
                ),
            );
            // The service tells the time with every answer.
            let off = answer
                .date
                .as_deref()
                .and_then(time::from_http)
                .map(|there| time::now() - there);
            match off {
                Some(off) if off.abs() > TOLERATED => {
                    let direction = if off > 0 { "ahead" } else { "behind" };
                    say("clock", State::Problem, format!("This computer's clock is {} {direction}. Set it to the right time, or signing in and secure connections can fail", time::span(off.abs())));
                }
                Some(_) => say("clock", State::Good, "The clock is right".into()),
                None => {}
            }
        }
        Err(e) => {
            let way = match api::through(&base) {
                way if way.is_empty() => way,
                way => format!(" Trunk asked{way}."),
            };
            say("network", State::Problem, format!("{e}{way}"));
        }
    }

    let project = match Project::open(cwd) {
        Ok(project) => project,
        Err(e) if e.kind() == Kind::NotFound => {
            say("project", State::Note, format!("No project here. {e}"));
            return checks;
        }
        Err(e) => {
            say("project", State::Problem, e.to_string());
            return checks;
        }
    };
    if project.author("author").is_err() {
        say(
            "identity",
            State::Problem,
            "Nobody is named on your revisions yet. Sign in with trunk auth login, or run trunk identity NAME EMAIL".into(),
        );
    }
    match about_project(&project, session.as_ref().ok(), task) {
        Ok((state, words)) => say("project", state, words),
        Err(e) => say("project", State::Problem, e.to_string()),
    }
    if let Ok(Some(waiting)) = project.waiting_models() {
        say("converter", State::Note, format!("3D models are SolidCraft files (.sc) here until the 3D converter is on this computer. trunk formats engine gets it ({}, once)", megabytes(waiting.size)));
    }
    checks
}

fn about_project(
    project: &Project,
    session: Option<&Session>,
    task: &Task,
) -> Result<(State, String)> {
    let root = project.root().display();
    let Some(slug) = project.linked_project()? else {
        return Ok((
            State::Good,
            format!(
                "{root}, only on this computer. Share it with trunk link PROJECT and trunk push"
            ),
        ));
    };
    let status = project
        .sync_status()?
        .map(|sync| sync.words())
        .unwrap_or_default();
    let Some(session) = session else {
        return Ok((
            State::Good,
            format!("{root}, connected to {slug}. {status}"),
        ));
    };
    match sync::is_current(project, session, &Api::new(session, task).impatient())? {
        true => Ok((State::Good, format!("{root}, connected to {slug}. {status}"))),
        false => Ok((State::Note, format!("{root}, connected to {slug}. This server is from before Trunk 1.0, so sharing needs Git"))),
    }
}
