use crate::{local, remote};
use std::{
    ffi::{OsStr, OsString},
    fs,
    io::Read,
    path::Path,
    process::{Command, Stdio},
};

fn output(command: &mut Command) -> Result<String, String> {
    let result = command.output().map_err(|error| error.to_string())?;
    if !result.status.success() {
        return Err(String::from_utf8_lossy(&result.stderr).trim().to_owned());
    }
    Ok(String::from_utf8_lossy(&result.stdout).into_owned())
}

pub(crate) fn clone_project(
    cwd: &Path,
    args: &[OsString],
    session: &remote::SessionCredential,
    allow_first_branch: bool,
) -> Result<String, String> {
    let usage = "Usage: trunk clone [--branch NAME] PROJECT_SLUG NEW_DIRECTORY";
    let (branch, slug, dest) = match args {
        [slug, dest] => (OsStr::new("main"), slug, dest),
        [flag, name, slug, dest] if flag == "--branch" => (name.as_os_str(), slug, dest),
        _ => return Err(usage.into()),
    };
    let branch = branch.to_str().ok_or("Branch name must be UTF-8")?;
    let dest = cwd.join(dest);
    let parent = dest.parent().ok_or(usage)?;
    if dest.file_name().is_none() || dest.try_exists().map_err(|e| e.to_string())? {
        return Err("Choose a new directory for the clone.".into());
    }
    let temp = tempfile::Builder::new()
        .prefix(".trunk-clone-")
        .tempdir_in(parent)
        .map_err(|e| e.to_string())?;
    let work = temp.path();
    local::execute(work, &["init".into()])?;
    // Reject special switch syntax and invalid branch names before transport.
    if branch.is_empty()
        || branch.starts_with('-')
        || branch.eq_ignore_ascii_case("HEAD")
        || branch == "@"
    {
        return Err("Invalid branch name.".into());
    }
    output(local::git_command(work).args(["check-ref-format", &format!("refs/heads/{branch}")]))?;
    remote::execute(
        work,
        &["link".into(), session.base().as_str().into(), slug.clone()],
        session,
    )?;
    remote::execute(work, &["fetch".into()], session)?;
    let refs = output(local::git_command(work).args([
        "for-each-ref",
        "--format=%(refname)",
        "refs/remotes/trunk",
    ]))?;
    if !refs.is_empty() {
        let branch = if allow_first_branch && !refs.lines().any(|r| r == "refs/remotes/trunk/main")
        {
            refs.lines()
                .find_map(|r| r.strip_prefix("refs/remotes/trunk/"))
                .ok_or("Missing project branch.")?
        } else {
            branch
        };
        let tracking = format!("refs/remotes/trunk/{branch}");
        if !refs.lines().any(|r| r == tracking) {
            return Err(format!(
                "Project has no {branch} branch. Available refs:\n{refs}"
            ));
        }
        output(local::git_command(work).args([
            "switch",
            "--no-overwrite-ignore",
            "-c",
            branch,
            "--",
            &tracking,
        ]))?;
    } else if branch != "main" {
        return Err("The project is empty. Clone its initial main branch.".into());
    }
    if dest.try_exists().map_err(|e| e.to_string())? {
        return Err("The clone destination already exists.".into());
    }
    fs::rename(work, &dest).map_err(|e| e.to_string())?;
    // Disarm the temporary directory guard after publishing, so it cannot
    // touch a directory another process later creates at the old path.
    let _ = temp.keep();
    Ok(format!(
        "Cloned {} into {}.\n",
        slug.to_string_lossy(),
        dest.display()
    ))
}

fn in_merge(root: &Path) -> Result<bool, String> {
    let result = local::git_command(root)
        .args(["rev-parse", "--verify", "--quiet", "MERGE_HEAD"])
        .output()
        .map_err(|e| e.to_string())?;
    match result.status.code() {
        Some(0) => Ok(true),
        Some(1) => Ok(false),
        _ => Err("Could not check merge state.".into()),
    }
}

fn stage(cwd: &Path, paths: &[OsString], unstage: bool) -> Result<String, String> {
    let paths = if paths.first().is_some_and(|p| p == "--") {
        &paths[1..]
    } else {
        paths
    };
    if paths.is_empty() {
        return Err("Select at least one path, or use . for the current directory.".into());
    }
    let root = local::project_root(cwd)?;
    let _lock = local::operation_lock(&root)?;
    if in_merge(&root)? {
        return Err("Use trunk resolve for files in an active merge.".into());
    }
    let mut git = local::git_command(cwd);
    if unstage {
        git.args(["reset", "--quiet", "--"]);
    } else {
        git.args(["add", "--"]);
    }
    output(git.args(paths))?;
    Ok(if unstage {
        "Unstaged selected changes.\n"
    } else {
        "Staged selected changes.\n"
    }
    .into())
}

fn commit_staged(cwd: &Path, message: &OsStr) -> Result<String, String> {
    let root = local::project_root(cwd)?;
    let _lock = local::operation_lock(&root)?;
    if message.to_string_lossy().trim().is_empty() {
        return Err("Enter a commit message.".into());
    }
    if in_merge(&root)? {
        return Err("Finish the merge with trunk merge --continue.".into());
    }
    output(
        local::git_command(&root)
            .args(["commit", "-m"])
            .arg(message),
    )
}

fn diff(cwd: &Path, staged: bool) -> Result<String, String> {
    let root = local::project_root(cwd)?;
    let mut git = local::git_command(&root);
    git.args(["diff", "--no-ext-diff", "--no-textconv", "--no-color"]);
    if staged {
        git.arg("--cached");
    }
    let mut child = git
        .arg("--")
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .map_err(|e| e.to_string())?;
    const MAX: usize = 512 * 1024;
    let mut bytes = Vec::new();
    let read = child
        .stdout
        .take()
        .unwrap()
        .take(MAX as u64 + 1)
        .read_to_end(&mut bytes);
    let clipped = bytes.len() > MAX;
    if read.is_err() || clipped {
        let _ = child.kill();
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    read.map_err(|e| e.to_string())?;
    if !clipped && !status.success() {
        return Err("Git could not compare the selected changes.".into());
    }
    bytes.truncate(MAX);
    let mut text = String::from_utf8_lossy(&bytes).into_owned();
    if clipped {
        text.push_str("\n… Diff output limited to 512 KiB.\n");
    }
    Ok(text)
}

pub(crate) fn dispatch(
    cwd: &Path,
    args: &[OsString],
    session: &remote::SessionCredential,
) -> Option<Result<String, String>> {
    let (cmd, rest) = args.split_first()?;
    Some(match cmd.to_str()? {
        "clone" => clone_project(cwd, rest, session, false),
        "add" => stage(cwd, rest, false),
        "restore" if rest.first().is_some_and(|s| s == "--staged") => stage(cwd, &rest[1..], true),
        "commit" if rest.first().is_some_and(|s| s == "--staged") => match rest {
            [_, flag, message] if flag == "-m" => commit_staged(cwd, message),
            _ => Err("Usage: trunk commit --staged -m MESSAGE".into()),
        },
        "diff" if rest.is_empty() => diff(cwd, false),
        "diff" if rest == [OsStr::new("--staged")] => diff(cwd, true),
        _ => return None,
    })
}
