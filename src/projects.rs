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

#[derive(Deserialize)]
pub struct Workspace {
    #[serde(flatten)]
    pub project: Project,
    pub summary: String,
    pub lifecycle: String,
    pub archived: bool,
}

pub enum OpenProject {
    Local(PathBuf),
    Website(Workspace),
}

#[path = "project_branches.rs"]
mod branches;
pub use branches::{simulation_branches, SimulationBranch};

#[derive(Deserialize)]
pub struct WebsiteFile {
    pub id: u64,
    #[serde(default)]
    pub mime: String,
    pub name: String,
    pub size: u64,
    pub version: u32,
}

impl WebsiteFile {
    pub fn website_url(&self, slug: &str) -> Option<String> {
        let base = workspace_url(slug)?;
        if self.id == 0 {
            return None;
        }
        let name = self.name.to_lowercase();
        let mime = self
            .mime
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        let extension = name.rsplit_once('.').map_or("", |(_, e)| e);
        let route = if name.ends_with(".eamat.json") {
            "toolbox?stream=materials&asset="
        } else if name.ends_with(".eacad.json")
            || name.ends_with(".eadesign.json")
            || matches!(extension, "dxf" | "dwg" | "sc" | "solidcraft")
        {
            "toolbox?stream=mechanical&asset="
        } else if name.ends_with(".eapcb.json")
            || matches!(
                extension,
                "kicad_pcb" | "kicad_sch" | "asc" | "cir" | "net" | "sp" | "spc"
            )
        {
            "toolbox?stream=electrical&circuit_asset="
        } else if name.ends_with(".eawave.json") || name.ends_with(".easim.json") {
            "toolbox?asset="
        } else if matches!(
            extension,
            "pptx"
                | "xlsx"
                | "docx"
                | "pdf"
                | "png"
                | "jpg"
                | "jpeg"
                | "webp"
                | "gif"
                | "bmp"
                | "mp4"
                | "webm"
                | "mov"
                | "mkv"
                | "mp3"
                | "wav"
                | "ogg"
                | "m4a"
        ) || mime.starts_with("image/")
            || mime.starts_with("video/")
            || mime.starts_with("audio/")
            || mime == "application/pdf"
            || mime.starts_with("application/vnd.openxmlformats-officedocument")
            || mime.starts_with("application/vnd.google-apps.")
        {
            "media?asset="
        } else if matches!(
            mime.as_str(),
            "text/x-python"
                | "text/javascript"
                | "text/x-c"
                | "text/x-shellscript"
                | "application/json"
                | "application/javascript"
                | "application/xml"
        ) || matches!(
            extension,
            "js" | "jsx"
                | "ts"
                | "tsx"
                | "cjs"
                | "mjs"
                | "cts"
                | "mts"
                | "py"
                | "c"
                | "cpp"
                | "cc"
                | "h"
                | "hpp"
                | "rs"
                | "go"
                | "java"
                | "kt"
                | "rb"
                | "sh"
                | "sql"
                | "json"
                | "yaml"
                | "yml"
                | "html"
                | "htm"
                | "css"
                | "scss"
                | "md"
                | "toml"
                | "ini"
                | "sv"
                | "v"
                | "vhd"
                | "vhdl"
                | "xml"
                | "ipynb"
        ) || matches!(
            name.as_str(),
            "makefile" | "dockerfile" | "cmakelists.txt" | ".gitignore" | ".env"
        ) || name.starts_with(".env.")
        {
            "github?asset="
        } else {
            "media?asset="
        };
        Some(format!("{base}/{route}{}", self.id))
    }
}

#[derive(Deserialize)]
pub struct FilePage {
    pub items: Vec<WebsiteFile>,
    pub next_cursor: Option<u64>,
}

pub fn files(
    session: &SessionCredential,
    slug: &str,
    folder: Option<u64>,
    before: Option<u64>,
) -> Result<FilePage, String> {
    let repo = remote::endpoint(session.base().as_str(), slug)?;
    let mut url = repo.join("files").map_err(|e| e.to_string())?;
    if let Some(folder) = folder {
        url.query_pairs_mut()
            .append_pair("folder", &folder.to_string());
    }
    if let Some(cursor) = before {
        url.query_pairs_mut()
            .append_pair("before", &cursor.to_string());
    }
    let mut response = project_response(session, &url)?;
    match response.status().as_u16() {
        200 => (),
        404 | 503 => return Err("Website files are unavailable for this project.".into()),
        status => return Err(format!("Could not load website files (HTTP {status}).")),
    }
    let body = response
        .body_mut()
        .with_config()
        .limit(1024 * 1024)
        .read_to_vec()
        .map_err(|_| "Could not read website files.")?;
    let page: FilePage =
        serde_json::from_slice(&body).map_err(|_| "Unrecognized website file list.")?;
    if page.items.len() > 25
        || page
            .items
            .iter()
            .any(|f| f.id == 0 || f.name.is_empty() || f.name.chars().any(char::is_control))
        || page
            .next_cursor
            .is_some_and(|next| next == 0 || before.is_some_and(|current| next >= current))
    {
        return Err("Invalid website file page.".into());
    }
    Ok(page)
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
    if let [verb, slug] = args {
        if verb == "branches" {
            let branches =
                simulation_branches(session, slug.to_str().ok_or("Invalid project slug.")?)?;
            if branches.is_empty() {
                return Ok("No active simulation branches.\n".into());
            }
            let mut rows = String::from("Branch\tSources\tCreator\tFolder\n");
            for branch in branches {
                rows.push_str(&format!(
                    "{}\t{}\t{}\t{}\n",
                    branch.name,
                    branch.parents.join(", "),
                    branch.creator.as_deref().unwrap_or(""),
                    branch.folder
                ));
            }
            return Ok(rows);
        }
    }
    if args.first().is_some_and(|cmd| cmd == "files") {
        const USAGE: &str = "Usage: trunk project files SLUG [--folder ID] [--before CURSOR]";
        let slug = args.get(1).and_then(|s| s.to_str()).ok_or(USAGE)?;
        let mut folder = None;
        let mut cursor = None;
        let mut flags = args[2..].iter();
        while let Some(flag) = flags.next() {
            let value = flags
                .next()
                .and_then(|s| s.to_str())
                .and_then(|s| s.parse::<u64>().ok())
                .filter(|n| *n > 0)
                .ok_or(USAGE)?;
            match flag.to_str() {
                Some("--folder") if folder.is_none() => folder = Some(value),
                Some("--before") if cursor.is_none() => cursor = Some(value),
                _ => return Err(USAGE.into()),
            }
        }
        let files = files(session, slug, folder, cursor)?;
        let mut rows = String::new();
        for file in files.items {
            rows.push_str(&format!(
                "{}\tv{}\t{} B\n",
                file.name, file.version, file.size
            ));
        }
        if rows.is_empty() {
            rows.push_str("No files in this project.\n");
        }
        if let Some(next) = files.next_cursor {
            rows.push_str(&format!("Next cursor: {next}\n"));
        }
        return Ok(rows);
    }
    if let [cmd, slug] = args {
        if cmd == "open" {
            return match open_verified(session, slug.to_str().ok_or("Invalid project slug.")?)? {
                OpenProject::Local(path) => Ok(format!("{}\n", path.display())),
                OpenProject::Website(space) => Ok(format!(
                    "{} ({})\nWebsite workspace: {}\nRepository sync is unavailable for this project.\n",
                    space.project.title, space.project.role,
                    workspace_url(&space.project.slug).ok_or("Invalid workspace slug.")?
                )),
            };
        }
    }
    const USAGE: &str = "Usage: trunk project list [--search TEXT] [--archived] [--cursor CURSOR] | trunk project open SLUG | trunk project branches SLUG | trunk project files SLUG [--folder ID] [--before CURSOR]";
    if args.first().is_none_or(|s| s != "list") {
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

pub fn open(session: &SessionCredential, slug: &str) -> Result<OpenProject, String> {
    session.validate()?;
    open_verified(session, slug)
}

fn project_response(
    session: &SessionCredential,
    url: &url::Url,
) -> Result<ureq::http::Response<ureq::Body>, String> {
    if !session.is_valid() {
        return Err("Sign in to Eng Academi again.".into());
    }
    let response = account::agent(session.base())
        .get(url.as_str())
        .header("Authorization", format!("Bearer {}", session.token()))
        .call()
        .map_err(|_| "Could not reach the project. Check the connection and retry.".to_owned())?;
    match response.status().as_u16() {
        401 => {
            session.invalidate();
            Err("Your Eng Academi session expired.".into())
        }
        403 => Err("Your account does not have access to this project.".into()),
        _ => Ok(response),
    }
}

fn website_workspace(
    session: &SessionCredential,
    repo: &url::Url,
    slug: &str,
) -> Result<Workspace, String> {
    let url = repo.join("workspace").map_err(|e| e.to_string())?;
    let mut response = project_response(session, &url)?;
    match response.status().as_u16() {
        200 => (),
        404 => {
            return Err(
                "Project unavailable. Refresh My projects and check your membership.".into(),
            )
        }
        code => {
            return Err(format!(
                "Could not load the website workspace (HTTP {code})."
            ))
        }
    }
    let data = response
        .body_mut()
        .with_config()
        .limit(8 * 1024 * 1024)
        .read_to_vec()
        .map_err(|_| "Could not read the website workspace.")?;
    let mut workspace: Workspace =
        serde_json::from_slice(&data).map_err(|_| "Unrecognized website workspace.")?;
    let project = &mut workspace.project;
    if project.slug != slug
        || project.role.trim().is_empty()
        || project.role.chars().any(char::is_control)
    {
        return Err("Invalid website workspace identity.".into());
    }
    project.title.retain(|c| !c.is_control());
    if project.title.trim().is_empty() {
        project.title.clone_from(&project.slug);
    }
    if !session.is_valid() {
        return Err("Sign in to Eng Academi again.".into());
    }
    Ok(workspace)
}

fn open_verified(session: &SessionCredential, slug: &str) -> Result<OpenProject, String> {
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
    let path = parent.join(slug);
    if path.try_exists().map_err(|e| e.to_string())? {
        verify_copy(&path, &url)?;
        return Ok(OpenProject::Local(path));
    }
    let branches = url.join("trunk/branches").map_err(|e| e.to_string())?;
    match project_response(session, &branches)?.status().as_u16() {
        200 => (),
        // Some website installations host project workspaces without Git storage.
        // The independent workspace endpoint must still authorize this member.
        404 | 503 => return website_workspace(session, &url, slug).map(OpenProject::Website),
        code => {
            return Err(format!(
                "Could not open the project repository (HTTP {code}). Retry shortly."
            ))
        }
    }
    fs::create_dir_all(&parent)
        .map_err(|e| format!("Could not create {}: {e}", parent.display()))?;
    crate::porcelain::clone_project(
        &parent,
        &[slug.into(), path.clone().into_os_string()],
        session,
        true,
    )?;
    Ok(OpenProject::Local(path))
}
