//! Servers from before sync 1.0, and the cases where a 1.0 server asks for it: the installed Git over smart HTTP.
use crate::{
    error::{Error, Result},
    git,
    project::{Project, SHARED},
    session::Session,
    task::Task,
};
use std::process::Command;
use url::Url;

const WHY: &str = "Sharing with this Eng Academi server";

fn transport(project: &Project, url: &Url, session: &Session, task: &Task) -> Result<Command> {
    let token = session.token(task, std::time::Duration::from_secs(10))?;
    let mut command = git::git_command(project.root());
    command
        .env("GIT_ALLOW_PROTOCOL", url.scheme())
        // The environment keeps the token out of the list of running programs.
        .env("GIT_CONFIG_COUNT", "1")
        .env("GIT_CONFIG_KEY_0", format!("http.{url}.extraHeader"))
        .env(
            "GIT_CONFIG_VALUE_0",
            format!("Authorization: Bearer {}", token.as_str()),
        )
        .args([
            "-c",
            "http.followRedirects=false",
            "-c",
            "credential.helper=",
            "-c",
            "http.sslVerify=true",
        ]);
    Ok(command)
}

/// Bring every branch, and forget the ones the project no longer has.
pub(crate) fn fetch(
    project: &Project,
    url: &Url,
    session: &Session,
    tags: bool,
    task: &Task,
) -> Result<()> {
    let mut command = transport(project, url, session, task)?;
    command.args([
        "fetch",
        "--quiet",
        "--atomic",
        "--prune",
        "--no-tags",
        "--no-recurse-submodules",
        url.as_str(),
    ]);
    command.arg(format!("+refs/heads/*:{SHARED}*"));
    if tags {
        // Only their objects matter. Which tags this copy takes is decided with the rest of the answer.
        command.arg("+refs/tags/*:refs/trunk/tags/*");
    }
    git::finish(&mut command, WHY).map_err(explain)?;
    Ok(())
}

pub(crate) fn push(
    project: &Project,
    url: &Url,
    session: &Session,
    updates: &[crate::sync::Update],
    task: &Task,
) -> Result<()> {
    let mut command = transport(project, url, session, task)?;
    command.args([
        "push",
        "--quiet",
        "--atomic",
        "--no-follow-tags",
        "--recurse-submodules=no",
    ]);
    for update in updates {
        // Git compares the old value on the server, as the new protocol does.
        command.arg(format!(
            "--force-with-lease={}:{}",
            update.reference,
            update.old.map(|id| id.to_string()).unwrap_or_default()
        ));
    }
    command.arg(url.as_str());
    for update in updates {
        command.arg(format!(
            "{}:{}",
            update.new.map(|id| id.to_string()).unwrap_or_default(),
            update.reference
        ));
    }
    git::finish(&mut command, WHY).map_err(explain)?;
    Ok(())
}

fn explain(error: Error) -> Error {
    use crate::error::Kind::*;
    let words = error.message().to_lowercase();
    let said = |parts: &[&str]| parts.iter().any(|part| words.contains(part));
    if said(&[
        "stale info",
        "non-fast-forward",
        "fetch first",
        "cannot lock ref",
    ]) {
        return Error::new(
            Stale,
            "Someone pushed before you. Run trunk pull, then trunk push.",
        );
    }
    if said(&[
        "error: 401",
        "authentication failed",
        "could not read username",
    ]) {
        return Error::new(SignIn, "Your session has ended. Sign in again with trunk auth login. Your work on this computer is safe.");
    }
    if said(&["error: 403"]) {
        return Error::new(Forbidden, "Your role in this project does not allow this.");
    }
    if said(&["error: 404", "not found"]) {
        return Error::new(
            NotFound,
            "Eng Academi does not have this project, or your account cannot see it.",
        );
    }
    if said(&["error: 429", "error: 503", "error: 502", "error: 504"]) {
        return Error::new(Busy, "Eng Academi is busy. Try again in a moment.");
    }
    if said(&[
        "could not resolve",
        "failed to connect",
        "couldn't connect",
        "timed out",
        "connection",
    ]) {
        return Error::new(Offline, "Eng Academi cannot be reached. Check your connection. Your work is saved on this computer.");
    }
    error
}
