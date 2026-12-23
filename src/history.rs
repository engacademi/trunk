//! Local history commands share the same repository guard and Git index as Compare.
use crate::local::{git, operation_lock, project_root, revision, valid_branch};
use std::{
    ffi::{OsStr, OsString},
    path::Path,
    process::Stdio,
};

fn archive(cwd: &Path, root: &Path, reference: &str, filename: &OsStr) -> Result<String, String> {
    let id = revision(root, reference)?;
    let destination = cwd.join(filename);
    let parent = destination
        .parent()
        .ok_or("Choose an output ZIP filename")?;
    let temp = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
    let file = temp.reopen().map_err(|e| e.to_string())?;
    let archived = crate::local::git_command(root)
        .args(["archive", "--format=zip", &id])
        .stdout(Stdio::from(file))
        .output()
        .map_err(|e| e.to_string())?;
    if !archived.status.success() {
        return Err(String::from_utf8_lossy(&archived.stderr).into());
    }
    temp.persist_noclobber(&destination)
        .map_err(|e| format!("Could not save the archive: {}", e.error))?;
    Ok(format!("Exported {id} to {}.", destination.display()))
}

/// Stream committed bytes directly into a new file, including opaque or oversized artifacts.
fn export_file(
    cwd: &Path,
    root: &Path,
    reference: &str,
    source: &OsStr,
    output: &OsStr,
) -> Result<String, String> {
    let revision = revision(root, reference)?;
    let mut blob = OsString::from(format!("{revision}:"));
    let mut parts = 0;
    for component in Path::new(source).components() {
        match component {
            std::path::Component::CurDir => continue,
            std::path::Component::Normal(part) => {
                if parts > 0 {
                    blob.push("/");
                }
                blob.push(part);
                parts += 1;
            }
            _ => return Err("Choose a repository-relative file path.".into()),
        }
    }
    if parts == 0 {
        return Err("Choose a file in the revision.".into());
    }
    let destination = cwd.join(output);
    let parent = destination
        .parent()
        .ok_or("Choose a destination filename.")?;
    let temp = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
    let result = crate::local::git_command(root)
        .args(["cat-file", "blob"])
        .arg(blob)
        .stdin(Stdio::null())
        .stdout(Stdio::from(temp.reopen().map_err(|e| e.to_string())?))
        .output()
        .map_err(|e| e.to_string())?;
    if !result.status.success() {
        return Err("This file is unavailable at the selected revision.".into());
    }
    temp.persist_noclobber(&destination)
        .map_err(|e| format!("Choose a new output file: {}", e.error))?;
    Ok(format!("Saved {}", destination.display()))
}

fn run(cwd: &Path, args: &[OsString]) -> Result<String, String> {
    let root = project_root(cwd)?;
    let cmd = args[0].to_str().unwrap_or_default();
    let words: Vec<&str> = args
        .iter()
        .map(|s| s.to_str().unwrap_or_default())
        .collect();
    if cmd == "export-file" {
        return match args {
            [_, rev, source, flag, file] if flag == "--output" && !file.is_empty() => export_file(
                cwd,
                &root,
                rev.to_str().ok_or("Invalid revision.")?,
                source,
                file,
            ),
            _ => Err("Usage: trunk export-file REV PROJECT_PATH --output NEW_FILE".into()),
        };
    }
    if cmd == "archive" {
        return match args {
            [_, rev, flag, file] if flag == "--output" && !file.is_empty() => {
                archive(cwd, &root, rev.to_str().ok_or("Invalid revision")?, file)
            }
            _ => Err("Usage: trunk archive REV --output NEW_FILE.zip".into()),
        };
    }
    match words.as_slice() {
        ["reflog"] => return git(&root, ["reflog", "-50", "--date=short"]),
        ["show", rev] => {
            let commit = revision(&root, rev)?;
            return git(
                &root,
                [
                    "show",
                    "--stat",
                    "--no-ext-diff",
                    "--no-textconv",
                    "--format=fuller",
                    &commit,
                    "--",
                ],
            );
        }
        ["fsck"] => {
            return git(&root, ["fsck", "--full"]).map(|s| {
                if s.trim().is_empty() {
                    "Repository verified.".to_owned()
                } else {
                    s
                }
            })
        }
        ["tag"] => return git(&root, ["tag", "--list"]),
        ["stash", "list"] => return git(&root, ["stash", "list", "-50"]),
        _ => {}
    }
    let _lock = operation_lock(&root)?;
    if !git(&root, ["ls-files", "--unmerged"])?.is_empty()
        || crate::local::git_command(&root)
            .args(["rev-parse", "--verify", "--quiet", "MERGE_HEAD"])
            .output()
            .map_err(|e| e.to_string())?
            .status
            .success()
    {
        return Err("Resolve or abort the current conflict before changing history.".into());
    }
    match words.as_slice() {
        ["branch", "-m", old, new] => {
            valid_branch(&root, old)?;
            valid_branch(&root, new)?;
            git(&root, ["branch", "-m", "--", old, new])
        }
        ["branch", "-d", name] => {
            valid_branch(&root, name)?;
            git(&root, ["branch", "-d", "--", name])
        }
        ["stash", "push", "-m", message] if !message.trim().is_empty() =>
        // Stash constructs its own pathspecs for cleaning the saved untracked files.
        // This form accepts a message only; no user pathspec reaches Git.
        {
            git(
                &root,
                [
                    "--no-literal-pathspecs",
                    "stash",
                    "push",
                    "--include-untracked",
                    "-m",
                    message,
                ],
            )
        }
        ["stash", "pop"] => git(&root, ["--no-literal-pathspecs", "stash", "pop", "--index"]),
        ["tag", "-a", name, "-m", message] | ["tag", "-a", name, "-m", message, _]
            if !message.trim().is_empty() =>
        {
            if name.starts_with('-') || name.is_empty() {
                return Err("Invalid tag name.".into());
            }
            git(&root, ["check-ref-format", &format!("refs/tags/{name}")])?;
            let id = revision(&root, words.get(5).copied().unwrap_or("HEAD"))?;
            git(&root, ["tag", "-a", "-m", message, "--", name, &id])
        }
        ["restore", "--worktree", "--", _, ..] => git(cwd, args),
        ["restore", "--source", rev, "--", _, ..] => {
            let id = revision(&root, rev)?;
            let mut argv: Vec<OsString> = ["restore", "--worktree", "--source", &id, "--"]
                .iter()
                .map(OsString::from)
                .collect();
            argv.extend_from_slice(&args[4..]);
            git(cwd, argv)
        }
        _ => Err("Invalid history command. Run trunk --help for usage.".into()),
    }
}

pub(crate) fn dispatch(cwd: &Path, args: &[OsString]) -> Option<Result<String, String>> {
    match args.first()?.to_str()? {
        "show" | "stash" | "tag" | "archive" | "export-file" | "fsck" | "reflog" => {
            Some(run(cwd, args))
        }
        "branch" if args.get(1).is_some_and(|f| f == "-m" || f == "-d") => Some(run(cwd, args)),
        "restore"
            if args
                .get(1)
                .is_some_and(|f| f == "--source" || f == "--worktree") =>
        {
            Some(run(cwd, args))
        }
        _ => None,
    }
}
