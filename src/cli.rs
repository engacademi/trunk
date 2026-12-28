//! The words of the command line: reading arguments and saying what happened. The work is in the other modules.
use crate::{
    account, api,
    cloud::{self, Changed},
    doctor::{self, Check, State},
    engine,
    error::{Error, Kind, Result},
    formats, git, help,
    history::{ChangedFile, Revision},
    large::{self, size, Away},
    merge::{project_path, Merged},
    project::{plain, Project},
    projects,
    session::Session,
    sync::{self, Change, Fetched, Pulled, Pushed, What},
    task::Task,
    time,
    update::{self, Release},
    working_files::Take,
    worktree::{name_a_few, Committed, Edit, FileStatus},
};
use serde::Serialize;
use serde_json::{json, Value};
use std::{
    ffi::{OsStr, OsString},
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

/// What a command prints: words, or the same facts for a program.
pub struct Reply {
    pub text: String,
    pub json: Value,
    /// How the program ends. Not 0 when a check found something that needs the person.
    pub code: u8,
}

impl Reply {
    pub(crate) fn text(text: impl Into<String>) -> Self {
        let text = text.into();
        Self {
            json: json!({ "message": text.trim_end() }),
            text,
            code: 0,
        }
    }
    /// The sentence, and what a script would otherwise have to read out of it.
    fn said(text: impl Into<String>, facts: Value) -> Self {
        let mut reply = Self::text(text);
        if let (Some(all), Value::Object(facts)) = (reply.json.as_object_mut(), facts) {
            all.extend(facts);
        }
        reply
    }
    pub(crate) fn new(text: impl Into<String>, facts: &impl Serialize) -> Self {
        Self {
            text: text.into(),
            json: serde_json::to_value(facts).expect("plain data"),
            code: 0,
        }
    }
}

const DIFF_LIMIT: usize = 512 * 1024;
const GET_TRUNK: &str = "https://www.engacademi.org/trunk";

/// Work that may follow once the answer is on the screen: 3D models that a command brought may need their converter.
/// `watched` means that a person reads along, and not a script.
pub fn afterwards(cwd: &Path, args: &[OsString], reply: &Reply, watched: bool, task: &Task) {
    let words: Vec<&str> = args.iter().filter_map(|arg| arg.to_str()).collect();
    let folder = match words.as_slice() {
        ["clone", ..] => reply.json["path"].as_str().map(PathBuf::from),
        ["pull" | "sync" | "switch" | "checkout" | "merge", ..] | ["formats", "set", ..] => {
            Some(cwd.to_owned())
        }
        _ => None,
    };
    if let Some(Ok(project)) = folder.map(|folder| Project::open(&folder)) {
        engine::offer(&project, task);
    }
    let moves = [
        "switch", "checkout", "merge", "resolve", "undo", "revert", "stash", "restore", "pull",
        "sync",
    ];
    if words.first().is_some_and(|word| moves.contains(word)) {
        if let Ok(project) = Project::open(cwd) {
            bring_wanted(&project, task);
        }
    }
    // Only where a person looks on and the network was used anyway.
    let online = ["clone", "pull", "push", "sync", "fetch"];
    if watched && words.first().is_some_and(|word| online.contains(word)) {
        if let Some(release) = update::news(task) {
            task.note(format!(
                "Trunk {} is out, and you have {}. trunk update --check says more.",
                plain(&release.version),
                env!("CARGO_PKG_VERSION")
            ));
        }
    }
}

/// Commands that only touch this computer. None when the command is not one of them.
pub(crate) fn local(
    cwd: &Path,
    args: &[OsString],
    session: Option<&Session>,
    task: &Task,
) -> Option<Result<Reply>> {
    let command = args.first()?.to_str()?;
    let known = matches!(
        command,
        "init"
            | "identity"
            | "status"
            | "log"
            | "add"
            | "commit"
            | "undo"
            | "revert"
            | "open"
            | "branch"
            | "switch"
            | "checkout"
            | "compare"
            | "diff"
            | "merge"
            | "resolve"
            | "restore"
            | "stash"
            | "tag"
            | "show"
            | "archive"
            | "export-file"
            | "reflog"
            | "fsck"
            | "run"
            | "formats"
            | "convert"
    );
    known.then(|| run_local(cwd, command, &args[1..], session, task))
}

fn run_local(
    cwd: &Path,
    command: &str,
    args: &[OsString],
    session: Option<&Session>,
    task: &Task,
) -> Result<Reply> {
    match command {
        "init" if args.is_empty() => {
            let project = Project::init(cwd)?;
            let root = project.root().to_string_lossy().into_owned();
            let text = format!("Started a Trunk project in {root}\n");
            return Ok(Reply::said(text, json!({ "path": root })));
        }
        "formats" => {
            let words = args
                .iter()
                .map(|a| unicode(a))
                .collect::<Result<Vec<_>>>()?;
            return match words.as_slice() {
                [] => match Project::open(cwd) {
                    Err(e) if e.kind() == Kind::NotFound => formats::chosen(None),
                    project => formats::chosen(Some(&project?)),
                },
                ["all"] => formats::known(None).map(Reply::text),
                ["engine"] => formats::engine(&Project::open(cwd)?, task),
                ["engine", choice @ ("never" | "auto")] => formats::want_engine(*choice == "auto"),
                ["set", kind, id] | ["set", kind, id, "--everywhere"] => {
                    let project = Project::open(cwd)?;
                    let mut reply = formats::choose(&project, kind, id, words.len() == 4, task)?;
                    if look_at_cloud(&project, session, task)?.is_some() {
                        reply.text.push_str(
                            "The website cannot be told right now. The next sync does it.\n",
                        );
                    }
                    Ok(reply)
                }
                [file] => formats::known(Some(file)).map(Reply::text),
                _ => Err(help::misused("formats")),
            };
        }
        _ => {}
    }
    let mut project = Project::open(cwd)?;
    // Only these can save an edit that gives something up.
    let accepts = matches!(command, "commit" | "add" | "stash" | "resolve");
    let args = &match args.iter().position(|a| accepts && a == "--accept") {
        Some(at) => {
            project.accept_losses = true;
            [&args[..at], &args[at + 1..]].concat()
        }
        None => args.to_vec(),
    }[..];
    let paths = |given: &[OsString]| -> Result<Vec<PathBuf>> {
        let given = given
            .strip_prefix(&[OsString::from("--")][..])
            .unwrap_or(given);
        if given.is_empty() {
            return Err(Error::usage(
                "Name at least one file, or use . for this folder.",
            ));
        }
        given
            .iter()
            .map(|p| project.path_from(cwd, Path::new(p)))
            .collect()
    };
    match (command, args) {
        ("run", [dash, program, rest @ ..]) if dash == "--" => {
            return simulate(&project, program, rest)
        }
        ("resolve", words) => {
            let (mut take, mut files, mut names_only) = (Take::AsItIs, Vec::new(), false);
            for word in words {
                match word.to_str() {
                    Some("--") if !names_only => names_only = true,
                    Some("--mine") if !names_only => take = Take::Mine,
                    Some("--cloud" | "--other") if !names_only => take = Take::Cloud,
                    Some("--both") if !names_only => take = Take::Both,
                    Some(option) if !names_only && option.starts_with("--") => {
                        return Err(help::misused(command))
                    }
                    _ => files.push(project_path(Path::new(word))),
                }
            }
            if files.is_empty() {
                return Err(Error::usage("Name the files to settle: trunk resolve FILE, with --mine, --cloud or --both to choose a version."));
            }
            project.resolve_with(&files, take, task)?;
            let left = project.conflicts()?.len();
            return Ok(Reply::text(match left {
                0 => "Resolved. Run trunk merge --continue to save the merge.\n".into(),
                1 => "Resolved. 1 file is left.\n".to_owned(),
                n => format!("Resolved. {n} files are left.\n"),
            }));
        }
        ("add", [flag, files @ ..]) if flag == "--plain" => {
            project.add_as_is(&paths(files)?, task)?;
            return Ok(Reply::text(
                "Staged as it is. The design it came from stays, under another name.\n",
            ));
        }
        ("add", files) => {
            let notes = project.add_with(&paths(files)?, task)?;
            return Ok(Reply::new(
                with_notes("Staged.\n".into(), &notes),
                &json!({ "message": "Staged.", "notes": notes }),
            ));
        }
        ("restore", [flag, files @ ..]) if flag == "--staged" => {
            project.unstage(&paths(files)?)?;
            return Ok(Reply::text("Unstaged. The files keep their changes.\n"));
        }
        ("restore", [flag, dash, files @ ..]) if flag == "--worktree" && dash == "--" => {
            let files = paths(files)?;
            with_contents(&project, session, None, &files, task, || {
                project.restore_with(None, &files, task)
            })?;
            return Ok(Reply::text("Restored.\n"));
        }
        ("restore", [flag, revision, dash, files @ ..]) if flag == "--source" && dash == "--" => {
            let (source, files) = (Some(unicode(revision)?), paths(files)?);
            with_contents(&project, session, source, &files, task, || {
                project.restore_with(source, &files, task)
            })?;
            return Ok(Reply::text("Restored.\n"));
        }
        ("export-file", [revision, source, flag, file])
            if flag == "--output" && !file.is_empty() =>
        {
            let destination = cwd.join(file);
            let revision = unicode(revision)?;
            let file = [project_path(Path::new(source))];
            with_contents(&project, session, Some(revision), &file, task, || {
                project.export_file(revision, Path::new(source), &destination)
            })?;
            let text = format!("Saved {}\n", destination.display());
            return Ok(Reply::said(
                text,
                json!({ "path": destination.to_string_lossy() }),
            ));
        }
        ("archive", [revision, flag, file]) if flag == "--output" && !file.is_empty() => {
            let destination = cwd.join(file);
            let revision = unicode(revision)?;
            let everything = [PathBuf::new()];
            let id = with_contents(&project, session, Some(revision), &everything, task, || {
                project.archive_with(revision, &destination, task)
            })?;
            let text = format!(
                "Exported {} to {}\n",
                project.short(&id),
                destination.display()
            );
            let facts = json!({ "commit": id, "path": destination.to_string_lossy() });
            return Ok(Reply::said(text, facts));
        }
        _ => {}
    }
    let words = args
        .iter()
        .map(|a| unicode(a))
        .collect::<Result<Vec<_>>>()?;
    match (command, words.as_slice()) {
        ("identity", [name, email]) => {
            project.set_identity(name, email)?;
            Ok(Reply::text(format!(
                "Revisions in this project are now credited to {} <{}>.\n",
                name.trim(),
                email.trim()
            )))
        }
        ("status", []) => status(&project),
        ("log", options) => log(&project, options),
        ("commit", ["-m", message]) => {
            Ok(committed(&project, &project.commit_with(message, task)?))
        }
        ("commit", ["--staged", "-m", message]) => {
            Ok(committed(&project, &project.commit_staged(message)?))
        }
        ("open", path @ ([] | [_])) => {
            let path = path
                .first()
                .map(|path| project.path_from(cwd, Path::new(path)));
            let page = project.web_page(path.transpose()?.as_deref())?;
            let opened = api::open_page(&page);
            let text = if opened {
                format!("Opened {page}\n")
            } else {
                format!("Open this page in a browser:\n{page}\n")
            };
            Ok(Reply {
                text,
                json: json!({ "url": page, "opened": opened }),
                code: 0,
            })
        }
        ("convert", []) => {
            let done = project.convert_history(task)?;
            let text = format!(
                "Made {} anew, on {}. {} no longer a part of the history: {}, {} in all versions.\n",
                match done.commits {
                    1 => "1 revision".to_owned(),
                    n => format!("{n} revisions"),
                },
                name_a_few(&done.branches),
                if done.files.len() == 1 { "One large file is" } else { "Large files are" },
                name_a_few(&done.files),
                size(done.bytes)
            );
            Ok(Reply::new(text, &done))
        }
        ("undo", []) => {
            let undone = project.undo(task)?;
            let what = format!(
                "{} “{}”",
                project.short(&undone.commit),
                plain(&undone.subject)
            );
            let text = if undone.kept {
                format!("Took back {what}. Its changes are in your files and not committed.\n")
            } else {
                format!("Took back the merge {what}. Your files are as they were before it.\n")
            };
            Ok(Reply::new(text, &undone))
        }
        ("revert", [revision]) => {
            let done = project.revert(revision, task)?;
            let mut text = format!(
                "Reversed {} “{}” with the new revision {}.\n",
                project.short(&done.reversed),
                plain(&done.subject),
                project.short(&done.commit)
            );
            text.push_str(&some_files(&done.files));
            Ok(Reply::new(text, &done))
        }
        ("branch", []) => {
            let branches = project.branches()?;
            let mut text = String::new();
            for branch in &branches {
                text.push_str(&format!(
                    "{} {}\n",
                    if branch.current { '*' } else { ' ' },
                    plain(&branch.name)
                ));
            }
            if project.current_branch()?.is_none() {
                text.insert_str(0, "* (no branch, one revision is checked out)\n");
            }
            Ok(Reply::new(
                text,
                &json!({ "branches": branches, "project_branches": project.shared_branches()? }),
            ))
        }
        ("branch", ["-m", old, new]) => {
            project.rename_branch(old, new)?;
            let text = format!("Renamed {old} to {new}.\n");
            Ok(Reply::said(text, json!({ "branch": new, "before": old })))
        }
        ("branch", ["-d", name]) => {
            project.delete_branch(name)?;
            let text = format!("Deleted {name} from this copy.\n");
            Ok(Reply::said(text, json!({ "branch": name })))
        }
        ("branch", [name, start @ ..]) if start.len() <= 1 => {
            project.create_branch(name, start.first().copied())?;
            let text = format!("Created branch {name}. Move to it with trunk switch {name}.\n");
            Ok(Reply::said(text, json!({ "branch": name })))
        }
        ("switch" | "checkout", [name]) => {
            project.switch(name, task)?;
            let commit = project.head()?.map(|commit| commit.id().to_string());
            let facts = json!({ "branch": name, "commit": commit });
            Ok(Reply::said(format!("Switched to {name}.\n"), facts))
        }
        ("compare" | "diff", ["cloud", rest @ ..]) if cloud::means_cloud(&project, "cloud") => {
            let rest = rest.strip_prefix(&["--"][..]).unwrap_or(rest);
            let only = rest
                .iter()
                .map(|p| project.path_from(cwd, Path::new(p)))
                .collect::<Result<Vec<_>>>()?;
            let late = look_at_cloud(&project, session, task)?;
            let mut reply = printed(project.diff_cloud(&only, DIFF_LIMIT)?);
            if reply.text.is_empty() {
                reply.text = "The same here and in the cloud.\n".into();
            }
            if let Some(why) = late {
                task.note(why);
            }
            Ok(reply)
        }
        ("compare", []) => {
            let late = look_at_cloud(&project, session, task)?;
            beside(&project, late)
        }
        ("compare" | "diff", [base, head]) if !base.starts_with('-') => {
            let comparison = project.compare(base, head)?;
            Ok(Reply::new(changes(&comparison.files), &comparison))
        }
        ("diff", []) => patch(&project, false),
        ("diff", ["--staged"]) => patch(&project, true),
        ("show", [revision]) => show(&project, revision),
        ("tag", []) => {
            let tags = project.tags()?;
            let text = tags
                .iter()
                .map(|t| format!("{}\n", plain(&t.name)))
                .collect::<String>();
            Ok(Reply::new(text, &json!({ "tags": tags })))
        }
        ("tag", ["-a", name, "-m", message, revision @ ..]) if revision.len() <= 1 => {
            project.create_tag(name, message, revision.first().copied().unwrap_or("HEAD"))?;
            Ok(Reply::text(format!(
                "Tagged {name}. Share it with trunk push --tags.\n"
            )))
        }
        ("reflog", []) => {
            let moves = project.reflog(50)?;
            let line = |(id, day, what): &(String, String, String)| {
                format!("{} {day} {}\n", project.short(id), plain(what))
            };
            let facts = |(id, day, what): &(String, String, String)| json!({ "commit": id, "date": day, "what": what });
            let list: Vec<Value> = moves.iter().map(facts).collect();
            let text: String = moves.iter().map(line).collect();
            Ok(Reply::new(text, &json!({ "moves": list })))
        }
        ("fsck", []) => {
            let out = git::text(git::run(
                project.root(),
                "Checking every stored file",
                ["fsck", "--full"],
            )?);
            Ok(Reply::text(if out.trim().is_empty() {
                "Every revision is complete.\n".into()
            } else {
                out
            }))
        }
        ("stash", ["list"]) => {
            let out = git::run(project.root(), "Shelving changes", ["stash", "list", "-50"])?;
            let text = git::text(out);
            let list: Vec<&str> = text.lines().collect();
            Ok(Reply::new(text.clone(), &json!({ "shelved": list })))
        }
        ("stash", ["push", "-m", message]) if !message.trim().is_empty() => {
            project.shelve(message)?;
            Ok(Reply::text(
                "Shelved your changes. Bring them back with trunk stash pop.\n",
            ))
        }
        ("stash", ["pop"]) => {
            project.unshelve()?;
            Ok(Reply::text("Your shelved changes are back.\n"))
        }
        ("merge", ["--abort"]) => {
            project.abort_merge()?;
            Ok(Reply::text("Went back to the revision before the merge.\n"))
        }
        ("merge", ["--continue"]) => Ok(merged(&project, &project.finish_merge()?)),
        ("merge", ["--reviewed", target, target_id, source, source_id]) => Ok(merged(
            &project,
            &project.merge_reviewed(target, target_id, source, source_id, task)?,
        )),
        ("merge", [name]) if !name.starts_with('-') => {
            Ok(merged(&project, &project.merge(name, task)?))
        }
        _ => Err(help::misused(command)),
    }
}

pub(crate) fn unicode(arg: &OsStr) -> Result<&str> {
    arg.to_str()
        .ok_or_else(|| Error::usage("This command needs readable text."))
}

fn status(project: &Project) -> Result<Reply> {
    let status = project.status()?;
    let mut text = match (&status.branch, &status.commit) {
        (Some(branch), Some(_)) => format!("On {}", plain(branch)),
        (Some(branch), None) => format!("On {}, before the first revision", plain(branch)),
        (None, id) => format!(
            "On revision {}, outside any branch",
            project.short(id.as_deref().unwrap_or_default())
        ),
    };
    text.push('\n');
    if status.merging {
        let open = status.files.iter().filter(|f| f.conflict.is_some()).count();
        text.push_str(&match open {
            0 => "Unfinished merge, with every file resolved. Run trunk merge --continue.\n"
                .to_owned(),
            n => format!(
                "Unfinished merge: {n} {} you. Edit, then run trunk resolve -- FILE.\n",
                if n == 1 { "file needs" } else { "files need" }
            ),
        });
    }
    text.extend(status.files.iter().map(line));
    text = with_notes(text, &status.notes);
    if !status.away.is_empty() {
        text.push_str(&format!("{}\n", only_in_cloud(&status.away)));
    }
    if let Some(sync) = &status.sync {
        text.push_str(&format!("{}\n", sync.words()));
    }
    Ok(Reply::new(text, &status))
}

/// `Only in the cloud: model.step, 3.2 GB. trunk get model.step brings it.`
fn only_in_cloud(away: &[Away]) -> String {
    let names: Vec<String> = away
        .iter()
        .map(|file| plain(&file.path.to_string_lossy()))
        .collect();
    let total = size(away.iter().map(|file| file.size).sum());
    let how = match names.as_slice() {
        [name] if !name.contains(' ') => format!("trunk get {name} brings it."),
        [_] => "trunk get brings it.".to_owned(),
        _ => "trunk get brings them.".to_owned(),
    };
    format!("Only in the cloud: {}, {total}. {how}", name_a_few(&names))
}

/// The session that was given, or the one that is kept on this computer.
fn some_session<T>(
    session: Option<&Session>,
    work: impl FnOnce(&Session) -> Result<T>,
) -> Result<T> {
    match session {
        Some(session) => work(session),
        None => work(&Session::restore()?),
    }
}

/// Do something that may need the contents of large files, and get them from the cloud when it says so.
fn with_contents<T>(
    project: &Project,
    session: Option<&Session>,
    revision: Option<&str>,
    paths: &[PathBuf],
    task: &Task,
    work: impl Fn() -> Result<T>,
) -> Result<T> {
    match work() {
        Err(e) if e.code() == Some(large::ONLY_IN_CLOUD) && project.linked_project()?.is_some() => {
            some_session(session, |session| {
                large::bring(project, session, revision, paths, task)
            })?;
            work()
        }
        done => done,
    }
}

/// Large files that a command could not put into the folder, because their contents are only in the cloud. Whatever comes of
/// it, the command has done its work.
fn bring_wanted(project: &Project, task: &Task) {
    let mut wanted = project.away().unwrap_or_default();
    wanted.retain(|file| file.wanted);
    if wanted.is_empty() {
        return;
    }
    let paths: Vec<PathBuf> = wanted.iter().map(|file| file.path.clone()).collect();
    let brought = some_session(None, |session| large::get(project, session, &paths, task));
    if let Err(e) = brought {
        task.note(format!("{e} {}", only_in_cloud(&wanted)));
    }
}

fn with_notes(mut text: String, notes: &[String]) -> String {
    notes
        .iter()
        .for_each(|note| text.push_str(&format!("{}\n", plain(note))));
    text
}

fn line(file: &FileStatus) -> String {
    let [staged, unstaged] = file.code();
    let name = |path: &Path| plain(&path.to_string_lossy());
    match &file.old_path {
        Some(old) => format!("{staged}{unstaged} {} -> {}\n", name(old), name(&file.path)),
        None => format!("{staged}{unstaged} {}\n", name(&file.path)),
    }
}

fn log(project: &Project, options: &[&str]) -> Result<Reply> {
    let (mut full, mut limit, mut start) = (false, 50, None);
    let mut options = options.iter();
    while let Some(option) = options.next() {
        match *option {
            "--full-id" => full = true,
            "-n" => {
                let number = options
                    .next()
                    .and_then(|n| n.parse().ok())
                    .filter(|n| *n > 0);
                limit =
                    number.ok_or_else(|| Error::usage("Give a number, as in trunk log -n 20."))?;
            }
            name if start.is_none() && !name.starts_with('-') => start = Some(name),
            _ => return Err(help::misused("log")),
        }
    }
    let revisions = project.log(start, limit)?;
    let mut text = String::new();
    for r in &revisions {
        let id = if full {
            r.commit.clone()
        } else {
            project.short(&r.commit)
        };
        text.push_str(&format!("{id} {} {}\n", r.day, plain(&r.subject)));
    }
    if revisions.is_empty() {
        text.push_str("No revisions yet. Save the first one with trunk commit -m TEXT.\n");
    }
    Ok(Reply::new(text, &json!({ "revisions": revisions })))
}

pub(crate) fn committed(project: &Project, done: &Committed) -> Reply {
    let count =
        |n: usize, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
    let mut text = format!(
        "[{} {}] {}\n {}",
        plain(done.branch.as_deref().unwrap_or("no branch")),
        project.short(&done.commit),
        plain(&done.subject),
        count(done.files, "file changed", "files changed"),
    );
    if done.insertions > 0 {
        text.push_str(&format!(
            ", {}",
            count(done.insertions, "insertion(+)", "insertions(+)")
        ));
    }
    if done.deletions > 0 {
        text.push_str(&format!(
            ", {}",
            count(done.deletions, "deletion(-)", "deletions(-)")
        ));
    }
    text.push('\n');
    text = with_notes(text, &done.notes);
    for file in &done.large {
        text.push_str(&format!(
            "{}: {}\n",
            plain(&file.path.to_string_lossy()),
            file.words()
        ));
    }
    for folder in &done.nested {
        text.push_str(&format!(
            "{} is a Git repository of its own, so only its revision was saved, not its files. Delete the .git folder inside it to save them.\n",
            plain(&folder.to_string_lossy())
        ));
    }
    Reply::new(text, done)
}

pub(crate) fn merged(project: &Project, result: &Merged) -> Reply {
    let text = match result {
        Merged::UpToDate => "Already up to date.\n".to_owned(),
        Merged::FastForward { commit } => format!(
            "Moved to {}. This branch had nothing of its own to combine.\n",
            project.short(commit)
        ),
        Merged::Combined { commit } => format!("Merged as {}.\n", project.short(commit)),
    };
    Reply::new(text, result)
}

fn changes(files: &[ChangedFile]) -> String {
    if files.is_empty() {
        return "No changed files.\n".into();
    }
    let name = |path: &Path| plain(&path.to_string_lossy());
    let (mut names, mut counts) = (String::new(), String::from("\nAdded\tDeleted\tFile\n"));
    for f in files {
        let label = match &f.old_path {
            Some(old) => format!("{} -> {}", name(old), name(&f.path)),
            None => name(&f.path),
        };
        names.push_str(&format!("{}\t{label}\n", f.status));
        if f.binary {
            counts.push_str(&format!("-\t-\t{label}\n"));
        } else {
            counts.push_str(&format!("{}\t{}\t{label}\n", f.additions, f.deletions));
        }
    }
    let mut text = names + &counts;
    for f in files.iter().filter(|f| !f.changes.is_empty()) {
        text.push_str(&format!("\n{}\n", name(&f.path)));
        f.changes
            .iter()
            .for_each(|line| text.push_str(&format!("  {line}\n")));
    }
    text
}

/// Look at the cloud first when that works right now. Otherwise say how old the last known state is.
fn look_at_cloud(
    project: &Project,
    session: Option<&Session>,
    task: &Task,
) -> Result<Option<String>> {
    let restored = if session.is_none() {
        Some(Session::restore())
    } else {
        None
    };
    let session = match (&session, &restored) {
        (Some(session), _) => Ok(*session),
        (None, Some(Ok(session))) => Ok(session),
        (None, Some(Err(e))) => Err(e.clone()),
        (None, None) => unreachable!("one of them is set"),
    };
    let why = cloud::refresh(project, session, task)?;
    Ok(why.map(|e| match e.kind() {
        Kind::SignIn => "This is the last known state of the cloud. Sign in with trunk auth login to look again.".to_owned(),
        Kind::Busy => "Eng Academi is busy, so this is the last known state of the cloud.".to_owned(),
        _ => "You are offline, so this is the last known state of the cloud.".to_owned(),
    }))
}

fn beside(project: &Project, late: Option<String>) -> Result<Reply> {
    let c = project.beside_cloud()?;
    let ago = |date: &str| time::ago(time::from_iso(date).unwrap_or_default(), time::now());
    let checked = if c.checked > 0 {
        format!("checked {}", time::ago(c.checked, time::now()))
    } else {
        "never checked".into()
    };
    let mut text = match &c.cloud_branch {
        Some(cloud) if *cloud == c.branch => {
            format!("{} here and in the cloud, {checked}\n", plain(&c.branch))
        }
        Some(cloud) => format!(
            "{} is not in the cloud yet. Compared with {} there, {checked}\n",
            plain(&c.branch),
            plain(cloud)
        ),
        None => format!(
            "The cloud has no revisions of {} yet, {checked}\n",
            plain(&c.project)
        ),
    };
    if let Some(why) = &late {
        text.push_str(&format!("{why}\n"));
    }
    let edited = c.files.iter().filter(|f| f.uncommitted).count();
    if c.files.is_empty() && c.push + c.pull == 0 {
        text.push_str("The same on both sides.\n");
        return Ok(Reply::new(text, &c));
    }
    let list = |text: &mut String, title: String, revisions: &[Revision], total: usize| {
        if total > 0 {
            text.push_str(&format!("\n{title}\n"));
            for r in revisions.iter().take(10) {
                text.push_str(&format!(
                    "  {} {}, {}: {}\n",
                    project.short(&r.commit),
                    plain(&r.author),
                    ago(&r.date),
                    plain(&r.subject)
                ));
            }
            if total > 10 {
                text.push_str(&format!("  and {} more\n", total - 10));
            }
        }
    };
    list(
        &mut text,
        format!("You would push {}", commits(c.push)),
        &c.to_push,
        c.push,
    );
    list(
        &mut text,
        format!("You would pull {}", commits(c.pull)),
        &c.to_pull,
        c.pull,
    );
    for (side, title) in [
        (Changed::Here, "Changed here"),
        (Changed::Cloud, "Changed in the cloud"),
        (Changed::Both, "Changed on both sides"),
    ] {
        let files: Vec<_> = c.files.iter().filter(|f| f.changed == side).collect();
        if files.is_empty() {
            continue;
        }
        text.push_str(&format!("\n{title}\n"));
        for f in files.iter().take(40) {
            let what = match (&f.working, &f.cloud) {
                (Some(_), None) if side == Changed::Here => "new",
                (Some(_), None) => "deleted in the cloud",
                (None, Some(_)) if side == Changed::Cloud => "new",
                (None, Some(_)) => "deleted here",
                _ => "changed",
            };
            let mut notes = vec![what.to_owned()];
            if f.uncommitted {
                notes.push("not committed".into());
            }
            if let (Some(author), Some(date)) = (&f.cloud_author, &f.cloud_date) {
                notes.push(format!("{} in the cloud {}", plain(author), ago(date)));
            }
            text.push_str(&format!(
                "  {}  ({})\n",
                plain(&f.path.to_string_lossy()),
                notes.join(", ")
            ));
            for (side, changes) in [("here", &f.changes_here), ("cloud", &f.changes_cloud)] {
                for line in changes.iter().take(8) {
                    text.push_str(&format!(
                        "      {}{line}\n",
                        if f.changed == Changed::Both {
                            format!("{side}: ")
                        } else {
                            String::new()
                        }
                    ));
                }
                if changes.len() > 8 {
                    text.push_str(&format!("      and {} more\n", changes.len() - 8));
                }
            }
        }
        if files.len() > 40 {
            text.push_str(&format!("  and {} more\n", files.len() - 40));
        }
    }
    let next = match (edited > 0, c.push > 0, c.pull > 0) {
        (true, _, _) => "trunk commit -m TEXT saves your changes, then trunk sync shares them.",
        (false, true, true) => "trunk sync --merge combines both sides.",
        (false, true, false) => "trunk push shares your revisions.",
        (false, false, _) => "trunk pull brings the cloud's version here.",
    };
    text.push_str(&format!(
        "\nSee what changed in a file with trunk compare cloud FILE. {next}\n"
    ));
    Ok(Reply::new(text, &c))
}

fn patch(project: &Project, staged: bool) -> Result<Reply> {
    Ok(printed(project.diff(staged, DIFF_LIMIT)?))
}

fn printed((mut text, clipped): (String, bool)) -> Reply {
    if clipped {
        text.push_str(
            "\nThe rest is not shown. Only the first 512 KiB of a difference are printed.\n",
        );
    }
    Reply {
        json: json!({ "patch": text, "truncated": clipped }),
        text,
        code: 0,
    }
}

fn show(project: &Project, name: &str) -> Result<Reply> {
    let (revision, files) = project.show(name)?;
    let mut text = format!("commit {}\n", revision.commit);
    if !revision.refs.is_empty() {
        text.push_str(&format!("On:     {}\n", plain(&revision.refs.join(", "))));
    }
    if revision.parents.len() > 1 {
        let parents: Vec<String> = revision.parents.iter().map(|p| project.short(p)).collect();
        text.push_str(&format!("Merge:  {}\n", parents.join(" ")));
    }
    text.push_str(&format!(
        "Author: {} <{}>\nDate:   {}\n\n    {}\n",
        plain(&revision.author),
        plain(&revision.email),
        project.full_date(&revision.commit)?,
        plain(&revision.subject)
    ));
    for line in revision.body.lines() {
        text.push_str(&format!("    {}\n", plain(line)));
    }
    text.push_str(&format!("\n{}", changes(&files)));
    let mut facts = serde_json::to_value(&revision).expect("plain data");
    facts["files"] = serde_json::to_value(&files).expect("plain data");
    Ok(Reply {
        text,
        json: facts,
        code: 0,
    })
}

fn simulate(project: &Project, program: &OsStr, args: &[OsString]) -> Result<Reply> {
    let _lock = project.lock()?;
    let path = Path::new(program);
    if program.is_empty() {
        return Err(Error::usage("Name the simulator to run."));
    }
    #[cfg(windows)]
    if path
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("cmd") || s.eq_ignore_ascii_case("bat"))
    {
        return Err(Error::usage(
            "Name the simulator's own program, or start the script through its interpreter.",
        ));
    }
    let program = if path.is_relative() && path.components().count() > 1 {
        project.root().join(path)
    } else {
        path.to_owned()
    };
    let status = Command::new(&program)
        .env_remove("TRUNK_TOKEN")
        .args(args)
        .current_dir(project.root())
        .status()
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => Error::new(
                Kind::NotFound,
                format!("{} is not installed, or is not on PATH.", program.display()),
            ),
            _ => format!("{} could not start: {e}.", program.display()).into(),
        })?;
    if !status.success() {
        return Err(format!("{} stopped with {status}.", program.display()).into());
    }
    let new = project
        .files(true)?
        .iter()
        .filter(|f| f.unstaged.is_some_and(|e| e != Edit::Deleted))
        .count();
    Ok(Reply::text(match new {
        0 => "Finished. No project files changed.\n".to_owned(),
        1 => "Finished. 1 file is new or changed. See it with trunk status.\n".to_owned(),
        n => format!("Finished. {n} files are new or changed. See them with trunk status.\n"),
    }))
}

/// Commands that share with Eng Academi. They need a session, and nothing else in Trunk does.
fn shared(cwd: &Path, args: &[OsString], session: Option<&Session>, task: &Task) -> Result<Reply> {
    let command = args.first().and_then(|a| a.to_str()).unwrap_or_default();
    if !matches!(
        command,
        "project" | "clone" | "link" | "push" | "fetch" | "pull" | "sync" | "get" | "offload"
    ) {
        return Err(help::misused(command));
    }
    let restored;
    let session = match session {
        Some(session) => session,
        None => {
            restored = Session::restore()?;
            &restored
        }
    };
    if command == "project" {
        return projects::command(&args[1..], session, task);
    }
    if command == "clone" {
        let (mut branch, mut without_large, mut rest) = (None, false, &args[1..]);
        loop {
            rest = match rest {
                [flag, name, rest @ ..] if flag == "--branch" => {
                    branch = Some(unicode(name)?);
                    rest
                }
                [flag, rest @ ..] if flag == "--without-large" => {
                    without_large = true;
                    rest
                }
                _ => break,
            };
        }
        let (slug, folder) = match rest {
            [slug] => (unicode(slug)?, PathBuf::from(slug)),
            [slug, folder] => (unicode(slug)?, PathBuf::from(folder)),
            _ => return Err(help::misused("clone")),
        };
        let copy = sync::clone_with(
            session,
            slug,
            &cwd.join(&folder),
            branch,
            without_large,
            task,
        )?;
        let on = match &copy.branch {
            Some(branch) => format!("You are on {}.", plain(branch)),
            None if copy.archived => sync::ARCHIVED.to_owned(),
            None => "It has no revisions yet.".to_owned(),
        };
        let mut text = if folder == Path::new(slug) {
            format!("Copied {slug} into a folder of the same name. {on}\n")
        } else {
            format!("Copied {slug} to {}. {on}\n", folder.display())
        };
        if !copy.away.is_empty() {
            text.push_str(&format!("{}\n", only_in_cloud(&copy.away)));
        }
        return Ok(Reply::new(text, &copy));
    }
    if matches!(command, "get" | "offload") {
        let project = Project::open(cwd)?;
        let given = args[1..]
            .strip_prefix(&[OsString::from("--")][..])
            .unwrap_or(&args[1..]);
        let paths = given
            .iter()
            .map(|path| project.path_from(cwd, Path::new(path)))
            .collect::<Result<Vec<_>>>()?;
        return if command == "get" {
            got(&large::get(&project, session, &paths, task)?)
        } else if paths.is_empty() {
            Err(Error::usage(
                "Name the large files to leave in the cloud, as in trunk offload model.step.",
            ))
        } else {
            left(&large::offload(&project, session, &paths, task)?)
        };
    }
    let words = args[1..]
        .iter()
        .map(|a| unicode(a))
        .collect::<Result<Vec<_>>>()?;
    if command == "link" {
        let slug = match words.as_slice() {
            [slug] => slug,
            [base, slug] => {
                if url::Url::parse(base).ok().as_ref() != Some(session.base()) {
                    return Err("That is another server than the one you are signed in to.".into());
                }
                slug
            }
            _ => return Err(help::misused("link")),
        };
        let (project, connected) = sync::connect(cwd, session, slug, task)?;
        let mut text = format!("Connected to {slug}.\n");
        text.push_str(&match &connected.pulled {
            Some(pulled) => brought(&project, pulled),
            None if project.names(crate::project::SHARED)?.is_empty() => {
                match connected.fetched.archived {
                    true => format!("{}\n", sync::ARCHIVED),
                    false => "It has no files yet.\n".into(),
                }
            }
            None => arrived(&connected.fetched),
        });
        let (other, new): (Vec<_>, Vec<_>) = project
            .files(false)?
            .into_iter()
            .partition(|f| f.unstaged != Some(Edit::Untracked));
        if connected.pulled.is_some() && !other.is_empty() {
            let names: Vec<String> = other
                .iter()
                .map(|f| plain(&f.path.to_string_lossy()))
                .collect();
            text.push_str(&format!(
                "Different here, so yours stayed: {}. trunk compare shows the difference. Your next commit keeps yours, trunk restore --worktree -- FILE takes the project's.\n",
                name_a_few(&names)
            ));
        }
        if !new.is_empty() {
            text.push_str("Your own files are not in the project yet. trunk commit -m TEXT saves them, then trunk push shares them.\n");
        }
        return Ok(Reply::new(text, &connected));
    }
    let project = Project::open(cwd)?;
    match (command, words.as_slice()) {
        ("fetch", []) => {
            let fetched = sync::fetch(&project, session, task)?;
            Ok(Reply::new(arrived(&fetched), &fetched))
        }
        ("pull", options @ ([] | ["--merge"])) => {
            let pulled = sync::pull(&project, session, !options.is_empty(), task)?;
            Ok(Reply::new(brought(&project, &pulled), &pulled))
        }
        ("sync", options @ ([] | ["--merge"])) => {
            let (pulled, pushed) = sync::sync(&project, session, !options.is_empty(), task)?;
            let mut text = pulled
                .as_ref()
                .map(|p| brought(&project, p))
                .unwrap_or_default();
            text.push_str(
                &pushed
                    .as_ref()
                    .map(|pushed| sent(pushed, &[]))
                    .unwrap_or_else(|| "Nothing to push.\n".into()),
            );
            Ok(Reply::new(
                text,
                &json!({ "pulled": pulled, "pushed": pushed }),
            ))
        }
        ("push", options) => {
            let force = options.contains(&"--force");
            let rest: Vec<&str> = options
                .iter()
                .copied()
                .filter(|o| *o != "--force")
                .collect();
            let what = match rest.as_slice() {
                [] => What::Branch(None),
                ["--tags"] if !force => What::Tags,
                ["--delete", name] if !force => What::Delete(name),
                [name] if !name.starts_with('-') => What::Branch(Some(name)),
                _ => return Err(help::misused("push")),
            };
            let pushed = sync::push(&project, session, what, force, task)?;
            // Most of all when nothing was sent: whoever forgot to commit would otherwise wait for files to arrive.
            let left = if pushed.branches.is_empty() {
                Vec::new()
            } else {
                project.files(false)?
            };
            Ok(Reply::new(sent(&pushed, &left), &pushed))
        }
        _ => Err(help::misused(command)),
    }
}

fn got(files: &[Away]) -> Result<Reply> {
    let mut text: String = files
        .iter()
        .map(|file| {
            format!(
                "{}, {}\n",
                plain(&file.path.to_string_lossy()),
                size(file.size)
            )
        })
        .collect();
    if files.is_empty() {
        text.push_str("Every large file is here already.\n");
    }
    Ok(Reply::new(text, &json!({ "files": files })))
}

fn left(files: &[Away]) -> Result<Reply> {
    let total = files.iter().map(|file| file.size).sum();
    let text = match files.len() {
        0 => "These files are only in the cloud already.\n".to_owned(),
        1 => format!(
            "Left 1 file in the cloud. That frees {} here. trunk get brings it back.\n",
            size(total)
        ),
        n => format!(
            "Left {n} files in the cloud. That frees {} here. trunk get brings them back.\n",
            size(total)
        ),
    };
    Ok(Reply::new(text, &json!({ "files": files, "freed": total })))
}

fn examined(checks: &[Check]) -> Reply {
    let mark = |state| match state {
        State::Good => "ok  ",
        State::Note => "note",
        State::Problem => "!!  ",
    };
    let mut text: String = checks
        .iter()
        .map(|check| format!("{} {}\n", mark(check.state), plain(&check.words)))
        .collect();
    let problems = checks
        .iter()
        .filter(|check| check.state == State::Problem)
        .count();
    text.push_str(&match problems {
        0 => "\nEverything Trunk needs is in order.\n".to_owned(),
        1 => "\nOne thing needs you: the line with !!\n".to_owned(),
        n => format!("\n{n} things need you: the lines with !!\n"),
    });
    Reply {
        code: u8::from(problems > 0),
        ..Reply::new(text, &json!({ "problems": problems, "checks": checks }))
    }
}

fn commits(n: usize) -> String {
    format!("{n} commit{}", if n == 1 { "" } else { "s" })
}

fn arrived(fetched: &Fetched) -> String {
    let mut text = String::new();
    for branch in &fetched.branches {
        let name = plain(&branch.name);
        text.push_str(&match branch.change {
            Change::New => format!("{name}: new branch on the project\n"),
            Change::Updated => format!("{name}: {} to pull\n", commits(branch.commits)),
            Change::Rewritten => format!(
                "{name}: replaced on the project, with {} you do not have\n",
                commits(branch.commits)
            ),
            Change::Deleted => format!("{name}: deleted on the project. Your own branch stays.\n"),
        });
    }
    for tag in &fetched.tags {
        text.push_str(&format!("{}: new tag\n", plain(tag)));
    }
    if text.is_empty() {
        "Nothing new on the project.\n".into()
    } else {
        text
    }
}

fn newest(release: Release) -> Reply {
    let (version, mine) = (plain(&release.version), env!("CARGO_PKG_VERSION"));
    let newer = release.is_newer();
    let mut text = if newer {
        let date = release
            .date
            .as_deref()
            .map_or(String::new(), |date| format!(" of {}", plain(date)));
        format!("Trunk {version}{date} is out, and you have {mine}.\nGet it from {GET_TRUNK}\n")
    } else {
        format!("You have the newest Trunk, {mine}.\n")
    };
    if let Some(notes) = release.notes.as_deref().filter(|_| newer) {
        text.push_str(&format!("What is new: {}\n", plain(notes)));
    }
    Reply {
        text,
        json: json!({ "installed": mine, "newest": release, "newer": newer }),
        code: 0,
    }
}

/// `left` are the files with changes that no revision has.
fn sent(pushed: &Pushed, left: &[FileStatus]) -> String {
    let mut text = String::new();
    for name in &pushed.branches {
        let (name, new) = (plain(name), pushed.created.contains(name));
        text.push_str(&match pushed.commits {
            0 if pushed.behind > 0 => format!(
                "The project has everything on your {name}, and {} more. Run trunk pull.\n",
                commits(pushed.behind)
            ),
            _ if new && pushed.bytes == 0 => format!(
                "{name} is a new branch on the project. Its revisions were there already.\n"
            ),
            0 => format!("{name} is up to date on the project.\n"),
            n if new => format!(
                "Pushed {} to {name}, a new branch on the project.\n",
                commits(n)
            ),
            n => format!("Pushed {} to {name}.\n", commits(n)),
        });
    }
    if !pushed.again.is_empty() {
        let it = if pushed.again.len() == 1 {
            "it"
        } else {
            "them"
        };
        let names = name_a_few(&pushed.again);
        text.push_str(&format!("Sent {names} again. The project had lost {it}.\n"));
    }
    if pushed.bytes > 0 && pushed.files > 0 {
        let named = pushed.names.iter().take(3).cloned().collect::<Vec<_>>();
        let more = match pushed.files - named.len() {
            0 => String::new(),
            n => format!(" and {n} more"),
        };
        text.push_str(&format!(
            "  {}{more}, {}\n",
            named.join(", "),
            size(pushed.bytes)
        ));
    }
    if !left.is_empty() {
        let names: Vec<String> = left
            .iter()
            .map(|f| plain(&f.path.to_string_lossy()))
            .collect();
        let (are, they, them) = if left.len() == 1 {
            ("is", "it was", "it")
        } else {
            ("are", "they were", "them")
        };
        text.push_str(&format!(
            "{} {are} not committed, so {they} not sent. trunk commit -m TEXT saves {them}.\n",
            name_a_few(&names)
        ));
    }
    if !pushed.tags.is_empty() {
        text.push_str(&format!(
            "Pushed {}.\n",
            name_a_few(&pushed.tags.iter().map(|t| plain(t)).collect::<Vec<_>>())
        ));
    }
    for name in &pushed.deleted {
        text.push_str(&format!(
            "Deleted {} on the project. Your own branch stays.\n",
            plain(name)
        ));
    }
    if text.is_empty() {
        text.push_str("Every tag is on the project already.\n");
    }
    if let Some(url) = &pushed.web_url {
        text.push_str(&format!("{url}\n"));
    }
    text
}

/// The first changed files, one a line.
fn some_files(files: &[ChangedFile]) -> String {
    let shown = 20;
    let line = |file: &ChangedFile| {
        let name = plain(&file.path.to_string_lossy());
        format!("{}  {name}\n", file.status)
    };
    let mut text: String = files.iter().take(shown).map(line).collect();
    if files.len() > shown {
        text.push_str(&format!("and {} more files\n", files.len() - shown));
    }
    text
}

/// What a pull brought: who did what, and which files changed here.
fn brought(project: &Project, pulled: &Pulled) -> String {
    if pulled.commits.is_empty() {
        return format!(
            "{} is up to date with the project.\n",
            plain(&pulled.branch)
        );
    }
    let shown = 10;
    let mut text = match &pulled.result {
        Merged::Combined { commit } => format!(
            "Combined your revisions with {} from the project as {}.\n",
            commits(pulled.commits.len()),
            project.short(commit)
        ),
        _ => format!(
            "Pulled {} into {}.\n",
            commits(pulled.commits.len()),
            plain(&pulled.branch)
        ),
    };
    for r in pulled.commits.iter().take(shown) {
        text.push_str(&format!(
            "  {} {} {}: {}\n",
            project.short(&r.commit),
            r.day,
            plain(&r.author),
            plain(&r.subject)
        ));
    }
    if pulled.commits.len() > shown {
        text.push_str(&format!("  and {} more\n", pulled.commits.len() - shown));
    }
    text.push_str(&some_files(&pulled.files));
    text
}

/// Take `--json` out of a command's options. It is never taken from a message, a file list or a simulator's arguments.
pub fn wants_json(args: &mut Vec<OsString>) -> bool {
    if args.first().is_some_and(|command| command == "run") {
        return false;
    }
    let end = args.iter().position(|a| a == "--").unwrap_or(args.len());
    let found = (1..end).find(|&i| args[i] == "--json" && args[i - 1] != "-m");
    found.map(|i| args.remove(i)).is_some()
}

/// Run one command. Without a `session`, a command that shares uses the saved one.
pub fn execute(
    cwd: &Path,
    args: &[OsString],
    session: Option<&Session>,
    task: &Task,
) -> Result<Reply> {
    let command = args.first().and_then(|a| a.to_str());
    match command {
        None if args.is_empty() => return Ok(Reply::text(help::overview())),
        Some("help" | "--help" | "-h") => {
            return Ok(Reply::text(match args.get(1) {
                Some(name) => help::about(unicode(name)?)?,
                None => help::overview(),
            }))
        }
        Some(name) if args.get(1).is_some_and(|a| a == "--help" || a == "-h") => {
            return help::about(name).map(Reply::text)
        }
        Some("update") => {
            return match &args[1..] {
                [flag] if flag == "--check" => update::newest(Duration::from_secs(10)).map(newest),
                _ => Err(help::misused("update")),
            }
        }
        Some("completions") => {
            return match &args[1..] {
                [shell] => help::completions(unicode(shell)?).map(Reply::text),
                _ => Err(help::misused("completions")),
            }
        }
        Some("complete") => {
            let words = args[1..].iter().skip_while(|a| *a == "--");
            let words: Vec<&str> = words.map(|a| unicode(a)).collect::<Result<_>>()?;
            let found = help::complete(cwd, &words);
            let text = found
                .iter()
                .map(|word| format!("{}\n", plain(word)))
                .collect::<String>();
            return Ok(Reply::new(text, &found));
        }
        Some("--version" | "-V") => {
            return Ok(Reply::text(format!(
                "trunk {}\n",
                env!("CARGO_PKG_VERSION")
            )))
        }
        Some("auth") => return account::command(&args[1..], task),
        Some("doctor") if args.len() == 1 => return Ok(examined(&doctor::examine(cwd, task))),
        _ => {}
    }
    local(cwd, args, session, task).unwrap_or_else(|| shared(cwd, args, session, task))
}
