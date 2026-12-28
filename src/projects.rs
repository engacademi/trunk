//! The projects of the signed-in account, as the website lists them, and this account's own working copies of them.
use crate::{
    api::{Answer, Api},
    cli::Reply,
    error::{Error, Kind, Result},
    session::{data_folder, Session},
    sync::{self, address, valid_slug},
    task::Task,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Project {
    pub title: String,
    pub slug: String,
    pub role: String,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct Page {
    pub items: Vec<Project>,
    pub next_cursor: Option<String>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct Workspace {
    #[serde(flatten)]
    pub project: Project,
    pub summary: String,
    pub lifecycle: String,
    pub archived: bool,
}

#[derive(Debug)]
pub enum OpenProject {
    Local(PathBuf),
    Website(Workspace),
}

#[path = "project_branches.rs"]
mod branches;
pub use branches::{simulation_branches, SimulationBranch};

#[derive(Debug, Deserialize, Serialize)]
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

#[derive(Debug, Deserialize, Serialize)]
pub struct FilePage {
    pub items: Vec<WebsiteFile>,
    pub next_cursor: Option<u64>,
}

/// Ask a project's own address for something. `missing` says what a 404 means here.
fn ask(session: &Session, url: &url::Url, missing: &str, task: &Task) -> Result<Answer> {
    let answer = Api::new(session, task).get(url, &[])?;
    match answer.status {
        200 => Ok(answer),
        401 => Err(Error::new(
            Kind::SignIn,
            "Your session has ended. Sign in again with trunk auth login.",
        )),
        403 => Err(Error::new(
            Kind::Forbidden,
            "Your account does not have access to this project.",
        )),
        404 => Err(Error::new(Kind::NotFound, missing)),
        _ => Err(answer.error()),
    }
}

pub fn files(
    session: &Session,
    slug: &str,
    folder: Option<u64>,
    before: Option<u64>,
    task: &Task,
) -> Result<FilePage> {
    let mut url = address(session.base(), slug)?
        .join("files")
        .map_err(|e| e.to_string())?;
    for (name, value) in [("folder", folder), ("before", before)] {
        if let Some(value) = value {
            url.query_pairs_mut().append_pair(name, &value.to_string());
        }
    }
    let page: FilePage = ask(
        session,
        &url,
        "This project has no files that your account can see.",
        task,
    )?
    .json()?;
    let damaged = page.items.len() > 25
        || page
            .items
            .iter()
            .any(|f| f.id == 0 || f.name.is_empty() || f.name.chars().any(char::is_control))
        || page
            .next_cursor
            .is_some_and(|next| next == 0 || before.is_some_and(|current| next >= current));
    if damaged {
        return Err("Eng Academi's list of files could not be read.".into());
    }
    Ok(page)
}

/// Where people see their projects and make new ones.
pub const PROJECTS_PAGE: &str = "https://www.engacademi.org/community/projects";

pub fn workspace_url(slug: &str) -> Option<String> {
    valid_slug(slug).then(|| format!("{PROJECTS_PAGE}/{slug}/workspace"))
}

pub fn page(
    session: &Session,
    query: &str,
    archived: bool,
    cursor: Option<&str>,
    task: &Task,
) -> Result<Page> {
    if query.chars().count() > 120 || cursor.is_some_and(|c| c.len() > 1000) {
        return Err(Error::usage("Search for up to 120 characters."));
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
    let mut page: Page = ask(
        session,
        &url,
        "Eng Academi has no project list for this account.",
        task,
    )?
    .json()?;
    for item in &mut page.items {
        item.title.retain(|c| !c.is_control());
        if item.title.trim().is_empty() {
            item.title.clone_from(&item.slug);
        }
    }
    let damaged = page
        .items
        .iter()
        .any(|p| !valid_slug(&p.slug) || p.role.chars().any(char::is_control))
        || page.next_cursor.as_deref().is_some_and(|next| {
            next.len() > 1000
                || next.is_empty()
                || !next.bytes().all(|c| c.is_ascii_graphic())
                || Some(next) == cursor
        });
    if damaged {
        return Err("Eng Academi's list of projects could not be read.".into());
    }
    Ok(page)
}

const USAGE: &str = "Usage: trunk project list [--search TEXT] [--archived] [--cursor CURSOR] | trunk project open PROJECT | trunk project branches PROJECT | trunk project files PROJECT [--folder ID] [--before CURSOR]";

pub(crate) fn command(args: &[OsString], session: &Session, task: &Task) -> Result<Reply> {
    let words = args
        .iter()
        .map(|a| crate::cli::unicode(a))
        .collect::<Result<Vec<_>>>()?;
    let usage = || Error::usage(USAGE);
    match words.as_slice() {
        ["branches", slug] => {
            let branches = simulation_branches(session, slug, task)?;
            let mut rows = String::from("Branch\tSources\tCreator\tFolder\n");
            for b in &branches {
                rows.push_str(&format!("{}\t{}\t{}\t{}\n", b.name, b.parents.join(", "), b.creator.as_deref().unwrap_or(""), b.folder));
            }
            if branches.is_empty() {
                rows = "No active simulation branches.\n".into();
            }
            Ok(Reply::new(rows, &json!({ "branches": branches })))
        }
        ["files", slug, flags @ ..] => {
            let (mut folder, mut before) = (None, None);
            for pair in flags.chunks(2) {
                let number = pair.get(1).and_then(|n| n.parse::<u64>().ok()).filter(|n| *n > 0).ok_or_else(usage)?;
                match pair[0] {
                    "--folder" if folder.is_none() => folder = Some(number),
                    "--before" if before.is_none() => before = Some(number),
                    _ => return Err(usage()),
                }
            }
            let page = files(session, slug, folder, before, task)?;
            let mut rows: String = page.items.iter().map(|f| format!("{}\tv{}\t{} B\n", f.name, f.version, f.size)).collect();
            if rows.is_empty() {
                rows.push_str("No files in this project.\n");
            }
            if let Some(next) = page.next_cursor {
                rows.push_str(&format!("Next cursor: {next}\n"));
            }
            Ok(Reply::new(rows, &page))
        }
        ["open", slug] => Ok(match open(session, slug, task)? {
            OpenProject::Local(path) => Reply::new(format!("{}\n", path.display()), &json!({ "path": path.to_string_lossy() })),
            OpenProject::Website(space) => Reply::new(
                format!(
                    "{} ({})\nWebsite workspace: {}\nThis project cannot be copied to a computer right now.\n",
                    space.project.title,
                    space.project.role,
                    workspace_url(&space.project.slug).unwrap_or_default()
                ),
                &space,
            ),
        }),
        ["list", flags @ ..] => {
            let (mut query, mut cursor, mut archived) = ("", None, false);
            let mut flags = flags.iter();
            while let Some(flag) = flags.next() {
                match *flag {
                    "--search" => query = flags.next().ok_or_else(usage)?,
                    "--archived" => archived = true,
                    "--cursor" => cursor = Some(*flags.next().ok_or_else(usage)?),
                    _ => return Err(usage()),
                }
            }
            let page = page(session, query, archived, cursor, task)?;
            let mut rows: String = page.items.iter().map(|p| format!("{}\t{}\t{}\n", p.slug, p.role, p.title)).collect();
            if rows.is_empty() {
                rows.push_str("No matching projects.\n");
            }
            if let Some(next) = &page.next_cursor {
                rows.push_str(&format!("Next cursor: {next}\n"));
            }
            Ok(Reply::new(rows, &page))
        }
        _ => Err(usage()),
    }
}

/// An existing folder must be a copy of the same project, with its own root there.
fn verify_copy(path: &Path, url: &url::Url) -> Result<()> {
    let copy = crate::Project::open(path).ok();
    let same = copy.is_some_and(|p| {
        p.root().canonicalize().ok() == path.canonicalize().ok()
            && p.link().ok().flatten().as_ref() == Some(url)
    });
    if !same {
        return Err(format!("Another folder is in the way at {}. Open it by itself, or move it, before you open this project.", path.display()).into());
    }
    Ok(())
}

fn website_workspace(session: &Session, slug: &str, task: &Task) -> Result<Workspace> {
    let url = address(session.base(), slug)?
        .join("workspace")
        .map_err(|e| e.to_string())?;
    let mut workspace: Workspace = ask(session, &url, "Eng Academi does not have this project, or you are not a member of it. Refresh your projects and check with its owner.", task)?.json()?;
    let project = &mut workspace.project;
    if project.slug != slug
        || project.role.trim().is_empty()
        || project.role.chars().any(char::is_control)
    {
        return Err("Eng Academi answered about another project. Try again.".into());
    }
    project.title.retain(|c| !c.is_control());
    if project.title.trim().is_empty() {
        project.title.clone_from(&project.slug);
    }
    Ok(workspace)
}

/// This account's own working copy of a project, made on first use. A project that only exists on the website is
/// described instead.
pub fn open(session: &Session, slug: &str, task: &Task) -> Result<OpenProject> {
    let url = address(session.base(), slug)?;
    let id = session.user_id(task)?;
    let account = session
        .base()
        .port()
        .map_or(id.to_string(), |port| format!("local-{port}-{id}"));
    let parent = data_folder().join("Projects").join(account);
    let path = parent.join(slug);
    if path.try_exists()? {
        verify_copy(&path, &url)?;
        return Ok(OpenProject::Local(path));
    }
    fs::create_dir_all(&parent)
        .map_err(|e| format!("Cannot write in {}: {e}.", parent.display()))?;
    let copy = sync::clone(session, slug, &path, None, task);
    if copy.is_err() {
        // Only empty folders go. Other projects, and a copy that can be continued, stay.
        parent
            .ancestors()
            .take(2)
            .take_while(|folder| fs::remove_dir(folder).is_ok())
            .for_each(drop);
    }
    match copy {
        Ok(copy) => Ok(OpenProject::Local(copy.path)),
        // The website may host a project whose history cannot be copied. Its workspace still checks membership.
        Err(e) if e.kind() == Kind::NotFound || e.code() == Some("paused") => {
            website_workspace(session, slug, task).map(OpenProject::Website)
        }
        Err(e) => Err(e),
    }
}
