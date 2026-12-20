//! Account-scoped discovery and working copies for the website's My projects list.
use crate::{
    account, local,
    remote::{self, SessionCredential},
};
use serde::Deserialize;
use std::{
    env,
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Deserialize)]
pub struct Project {
    pub title: String,
    pub slug: String,
    pub role: String,
}

#[derive(Deserialize)]
pub struct Page {
    pub items: Vec<Project>,
    pub next_cursor: Option<String>,
}

pub fn workspace_url(slug: &str) -> Option<String> {
    remote::valid_slug(slug)
        .then(|| format!("https://www.engacademi.org/community/projects/{slug}/workspace"))
}

/// The website validates the bearer and active membership on each page.
pub fn page(
    session: &SessionCredential,
    query: &str,
    archived: bool,
    cursor: Option<&str>,
) -> Result<Page, String> {
    if !session.is_valid() {
        return Err("Sign in to Eng Academi again.".into());
    }
    if query.chars().count() > 120 || cursor.is_some_and(|c| c.len() > 1000) {
        return Err(
            "Search up to 120 characters and use the cursor supplied by the website.".into(),
        );
    }
    let mut url = session
        .base()
        .join("community/projects/mine")
        .map_err(|e| e.to_string())?;
    if !query.is_empty() {
        url.query_pairs_mut().append_pair("q", query);
    }
    if archived {
        url.query_pairs_mut().append_pair("archived", "true");
    }
    if let Some(cursor) = cursor {
        url.query_pairs_mut().append_pair("cursor", cursor);
    }
    let mut resp = account::agent(session.base())
        .get(url.as_str())
        .header("Authorization", format!("Bearer {}", session.token()))
        .call()
        .map_err(|_| {
            "Could not reach your website projects. Check the connection and retry.".to_owned()
        })?;
    match resp.status().as_u16() {
        200 => (),
        401 => {
            session.invalidate();
            return Err("Your Eng Academi session expired.".into());
        }
        403 => return Err("Your account does not have access to the project list.".into()),
        503 => return Err("Website projects are temporarily unavailable.".into()),
        code => return Err(format!("Could not load website projects (HTTP {code}).")),
    }
    let bytes = resp
        .body_mut()
        .with_config()
        .limit(8 * 1024 * 1024)
        .read_to_vec()
        .map_err(|_| "Could not read the website project list.".to_owned())?;
    let mut page: Page = serde_json::from_slice(&bytes)
        .map_err(|_| "Unrecognized website project list.".to_owned())?;
    for item in &mut page.items {
        item.title.retain(|c| !c.is_control());
        if item.title.trim().is_empty() {
            item.title.clone_from(&item.slug);
        }
    }
    if page
        .items
        .iter()
        .any(|p| !remote::valid_slug(&p.slug) || p.role.chars().any(char::is_control))
        || page.next_cursor.as_deref().is_some_and(|next| {
            next.len() > 1000
                || !next.bytes().all(|c| c.is_ascii_graphic())
                || Some(next) == cursor
                || next.is_empty()
        })
    {
        return Err("Invalid website project row or cursor.".into());
    }
    if !session.is_valid() {
        return Err("Sign in to Eng Academi again.".into());
    }
    Ok(page)
}

pub(crate) fn command(args: &[OsString], session: &SessionCredential) -> Result<String, String> {
    if let [cmd, slug] = args {
        if cmd == "open" {
            return open_verified(session, slug.to_str().ok_or("Invalid project slug.")?)
                .map(|p| format!("{}\n", p.display()));
        }
    }
    const USAGE: &str = "Usage: trunk project list [--search TEXT] [--archived] [--cursor CURSOR] | trunk project open SLUG";
    if !args.first().is_some_and(|s| s == "list") {
        return Err(USAGE.into());
    }
    let mut flags = args[1..].iter();
    let mut query = "";
    let mut cursor = None;
    let mut archived = false;
    while let Some(flag) = flags.next() {
        match flag.to_str() {
            Some("--search") => query = flags.next().and_then(|a| a.to_str()).ok_or(USAGE)?,
            Some("--archived") => archived = true,
            Some("--cursor") => cursor = Some(flags.next().and_then(|a| a.to_str()).ok_or(USAGE)?),
            _ => return Err(USAGE.into()),
        }
    }
    let page = page(session, query, archived, cursor)?;
    let mut output = String::new();
    for item in page.items {
        output.push_str(&format!("{}\t{}\t{}\n", item.slug, item.role, item.title));
    }
    if output.is_empty() {
        output.push_str("No matching projects.\n");
    }
    if let Some(next) = page.next_cursor {
        output.push_str(&format!("Next cursor: {next}\n"));
    }
    Ok(output)
}

fn data_dir() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        env::var_os("LOCALAPPDATA").map(PathBuf::from)
    }
    #[cfg(target_os = "macos")]
    {
        env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support"))
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
    }
}

/// Existing folders must be initialized at exactly this root and linked to the same project.
fn verify_copy(path: &Path, url: &url::Url) -> Result<(), String> {
    let root = local::project_root(path).ok();
    if root.as_deref().and_then(|p| p.canonicalize().ok())
        != Some(path.canonicalize().map_err(|e| e.to_string())?)
        || remote::linked_url(path)?.as_ref() != Some(url)
    {
        return Err(format!("Another folder occupies {}. Open it separately or move it before opening this project.",path.display()));
    }
    Ok(())
}

pub fn open(session: &SessionCredential, slug: &str) -> Result<PathBuf, String> {
    session.validate()?;
    open_verified(session, slug)
}

fn open_verified(session: &SessionCredential, slug: &str) -> Result<PathBuf, String> {
    let url = remote::endpoint(session.base().as_str(), slug)?;
    let scope = if let Some(port) = session.base().port() {
        format!("local-{port}-{}", session.user_id())
    } else {
        session.user_id().to_string()
    };
    let parent = data_dir()
        .filter(|p| p.is_absolute())
        .ok_or("Could not locate your user data folder.")?
        .join("Eng Academi/Trunk/Projects")
        .join(scope);
    fs::create_dir_all(&parent)
        .map_err(|e| format!("Could not create {}: {e}", parent.display()))?;
    let path = parent.join(slug);
    if path.try_exists().map_err(|e| e.to_string())? {
        verify_copy(&path, &url)?;
    } else {
        crate::porcelain::clone_project(
            &parent,
            &[slug.into(), path.clone().into_os_string()],
            session,
            true,
        )?;
    }
    Ok(path)
}
