use std::{
    env,
    ffi::{OsStr, OsString},
    fs::File,
    path::{Component, Path, PathBuf},
    process::{Command, Output},
};

const MARKER: &str = "trunk.repositoryVersion";

/// Run Git against the selected project even when the client was started by a
/// Git hook, build system, or IDE with a different repository in its environment.
pub fn git_command(root: &Path) -> Command {
    let mut cmd = Command::new("git");
    #[cfg(windows)]
    {
        // Desktop commands capture Git's output and need no console window.
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    for (key, _) in env::vars_os() {
        if key
            .to_string_lossy()
            .to_ascii_uppercase()
            .starts_with("GIT_")
        {
            cmd.env_remove(key);
        }
    }
    cmd.current_dir(root)
        .args(["--no-pager", "--literal-pathspecs", "-c", "color.ui=false"])
        .env_remove("TRUNK_TOKEN")
        .env("GIT_TERMINAL_PROMPT", "0");
    cmd
}

fn invoke<I, S>(root: &Path, args: I) -> Result<Output, String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    git_command(root).args(args).output().map_err(|e| {
        format!(
            "could not start Git in {}: {e}. Install Git and make it available on PATH.",
            root.display()
        )
    })
}

fn checked(out: Output) -> Result<String, String> {
    if out.status.success() {
        return Ok(String::from_utf8_lossy(&out.stdout).into_owned());
    }
    let message = [out.stdout, out.stderr].concat();
    let message = String::from_utf8_lossy(&message);
    Err(if message.trim().is_empty() {
        format!("Git exited with {}", out.status)
    } else {
        message.trim_end().to_owned()
    })
}

pub(crate) fn git<I, S>(root: &Path, args: I) -> Result<String, String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    checked(invoke(root, args)?)
}

fn directory(path: &Path) -> Result<PathBuf, String> {
    let dir = path
        .canonicalize()
        .map_err(|e| format!("cannot open {}: {e}", path.display()))?;
    if !dir.is_dir() {
        return Err(format!("{} is not a directory", dir.display()));
    }
    Ok(dir)
}

fn repo_ancestor(path: &Path) -> Option<&Path> {
    path.ancestors()
        .find(|dir| dir.join(".git").symlink_metadata().is_ok())
}

/// Identify the nearest explicitly initialized Trunk project. An enclosing
/// Trunk repository never takes precedence over a nested ordinary Git checkout.
pub fn project_root(path: &Path) -> Result<PathBuf, String> {
    let dir = directory(path)?;
    let root = repo_ancestor(&dir).ok_or("open an initialized Trunk project or use trunk init")?;
    let version = invoke(root, ["config", "--local", "--get", MARKER])?;
    if !version.status.success()
        || version.stdout.split(|&c| c == b'\n').next() != Some(b"1".as_slice())
    {
        return Err("this Git repository is not a supported Trunk project".into());
    }
    if git(&dir, ["rev-parse", "--is-inside-work-tree"])?.trim() != "true" {
        return Err("open the project's working directory".into());
    }
    Ok(root.to_owned())
}

fn initialize(path: &Path) -> Result<String, String> {
    let dir = directory(path)?;
    if repo_ancestor(&dir).is_some() || invoke(&dir, ["rev-parse", "--git-dir"])?.status.success() {
        return Err("choose a directory outside an existing Git or Trunk repository".into());
    }
    git(&dir, ["init", "--initial-branch=main", "."])?;
    // Preserve exact result bytes across Windows and Unix unless a project
    // explicitly opts into text normalization in its .gitattributes file.
    git(&dir, ["config", "--local", "core.autocrlf", "false"])?;
    git(&dir, ["config", "--local", MARKER, "1"])?;
    Ok(format!("Initialized Trunk project at {}\n", dir.display()))
}

/// Cover compound operations (for example stage + commit) across the CLI
/// and desktop app. The OS releases the advisory lock when its owner exits.
pub(crate) fn operation_lock(root: &Path) -> Result<File, String> {
    let git_dir = root.join(".git");
    let common = if git_dir.is_dir() && !git_dir.join("commondir").exists() {
        git_dir
    } else {
        let output = invoke(
            root,
            ["rev-parse", "--path-format=absolute", "--git-common-dir"],
        )?;
        if !output.status.success() {
            return Err("could not locate the shared Git directory".into());
        }
        let bytes = output.stdout.strip_suffix(b"\n").unwrap_or(&output.stdout);
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStrExt;
            PathBuf::from(OsStr::from_bytes(bytes))
        }
        #[cfg(not(unix))]
        PathBuf::from(
            std::str::from_utf8(bytes)
                .map_err(|_| "invalid Git directory path")?
                .trim_end_matches('\r'),
        )
    };
    let lock = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(common.join("trunk-operation.lock"))
        .map_err(|e| format!("cannot open Trunk's operation lock: {e}"))?;
    lock.try_lock().map_err(|e| format!("cannot lock project for this operation: {e}. Retry after other Trunk operations finish."))?;
    Ok(lock)
}

fn clean(root: &Path) -> Result<(), String> {
    if !git(
        root,
        ["status", "--porcelain=v1", "--untracked-files=normal"],
    )?
    .is_empty()
    {
        return Err(
            "commit or move your local changes before switching or merging branches".into(),
        );
    }
    Ok(())
}

pub(crate) fn valid_branch(root: &Path, name: &str) -> Result<String, String> {
    if name.starts_with('-') || name.eq_ignore_ascii_case("HEAD") || name == "@" {
        return Err("invalid branch name".into());
    }
    let reference = format!("refs/heads/{name}");
    git(root, ["check-ref-format", &reference])
        .map_err(|_| format!("invalid branch name: {name}"))?;
    Ok(reference)
}

fn named_branch(root: &Path, name: &str) -> Result<String, String> {
    let reference = valid_branch(root, name)?;
    git(root, ["show-ref", "--verify", "--quiet", &reference])
        .map_err(|_| format!("no local branch named {name}"))?;
    Ok(reference)
}

pub(crate) fn revision(root: &Path, value: &str) -> Result<String, String> {
    let revision = format!("{value}^{{commit}}");
    git(
        root,
        ["rev-parse", "--verify", "--end-of-options", &revision],
    )
    .map(|s| s.trim().to_string())
    .map_err(|_| format!("unknown revision: {value}"))
}

fn merging(root: &Path) -> Result<bool, String> {
    Ok(
        invoke(root, ["rev-parse", "--verify", "--quiet", "MERGE_HEAD"])?
            .status
            .success(),
    )
}

fn require_merge(root: &Path) -> Result<(), String> {
    if !merging(root)? {
        return Err("there is no merge in progress".into());
    }
    Ok(())
}

fn commit(root: &Path, message: &str) -> Result<String, String> {
    if message.trim().is_empty() {
        return Err("a revision needs a message".into());
    }
    if merging(root)? || !git(root, ["ls-files", "--unmerged"])?.is_empty() {
        return Err("finish the current conflict resolution before committing".into());
    }
    git(root, ["add", "--all", "--", "."])?;
    git(root, ["commit", "-m", message])
}

fn source_branch(root: &Path, name: &str) -> Result<String, String> {
    if let Some(branch) = name.strip_prefix("refs/remotes/trunk/") {
        valid_branch(root, branch)?;
        git(root, ["show-ref", "--verify", "--quiet", name])
            .map_err(|_| format!("no fetched Trunk branch {branch}"))?;
        Ok(name.to_owned())
    } else {
        named_branch(root, name)
    }
}

fn merge_revision(root: &Path, source: &str) -> Result<String, String> {
    if revision(root, "HEAD").is_err() {
        return Err("Pull the initial branch or commit a baseline before merging.".into());
    }
    clean(root)?;
    match git(root, ["merge", "--no-overwrite-ignore", "--no-edit", "--", source]) {
        Err(reason) if merging(root)? => Err(format!("{reason}\nReview the conflicting files, then run trunk resolve -- FILE and trunk merge --continue. Use trunk merge --abort to return to the previous revision.")),
        result => result,
    }
}

fn merge_reviewed(
    root: &Path,
    target: &str,
    target_id: &str,
    source: &str,
    source_id: &str,
) -> Result<String, String> {
    let target_ref = named_branch(root, target)?;
    let source_ref = source_branch(root, source)?;
    let current_ref = git(root, ["symbolic-ref", "--quiet", "HEAD"])?;
    if current_ref.trim_end() != target_ref
        || revision(root, &target_ref)? != target_id
        || revision(root, &source_ref)? != source_id
    {
        return Err(
            "a reviewed branch moved or the current branch changed. Refresh and compare again"
                .into(),
        );
    }
    merge_revision(root, source_id)
}

fn merge(root: &Path, name: &str) -> Result<String, String> {
    match name {
        "--abort" => {
            require_merge(root)?;
            git(root, ["merge", "--abort"])?;
            Ok("Merge aborted.\n".into())
        }
        "--continue" => {
            require_merge(root)?;
            git(root, ["commit", "--no-edit"])
        }
        _ => merge_revision(root, &source_branch(root, name)?),
    }
}

fn resolve(root: &Path, paths: &[OsString]) -> Result<String, String> {
    require_merge(root)?;
    for path in paths {
        let path = Path::new(path);
        if path.components().next().is_none()
            || path
                .components()
                .any(|c| !matches!(c, Component::Normal(_)))
            || root.join(path).is_dir()
        {
            return Err(
                "resolve expects individual file paths relative to the project root".into(),
            );
        }
        // Verify the exact index path; a directory can still match descendants
        // after it has been deleted from the working tree.
        let out = invoke(
            root,
            [
                OsStr::new("ls-files"),
                OsStr::new("--unmerged"),
                OsStr::new("-z"),
                OsStr::new("--"),
                path.as_os_str(),
            ],
        )?;
        if !out.status.success() {
            return checked(out);
        }
        let exact = out.stdout.split(|&c| c == 0).any(|entry| {
            let Some(tab) = entry.iter().position(|&c| c == b'\t') else {
                return false;
            };
            index_path_matches(&entry[tab + 1..], path)
        });
        if !exact {
            return Err(format!("{} is not an unresolved file", path.display()));
        }
    }
    checked(
        git_command(root)
            .args(["add", "--all", "--"])
            .args(paths)
            .output()
            .map_err(|e| e.to_string())?,
    )?;
    Ok("Recorded resolution. Run trunk status to review the merge.\n".into())
}

#[cfg(unix)]
fn index_path_matches(bytes: &[u8], path: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    Path::new(OsStr::from_bytes(bytes)) == path
}

#[cfg(not(unix))]
fn index_path_matches(bytes: &[u8], path: &Path) -> bool {
    std::str::from_utf8(bytes).is_ok_and(|s| Path::new(s) == path)
}

fn run(root: &Path, program: &OsStr, args: &[OsString]) -> Result<String, String> {
    let path = Path::new(program);
    if program.is_empty() {
        return Err("supply a simulator executable".into());
    }
    #[cfg(windows)]
    if path
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("cmd") || s.eq_ignore_ascii_case("bat"))
    {
        return Err(
            "supply a native executable or invoke the desired interpreter explicitly".into(),
        );
    }
    let program = if path.is_relative() && path.components().count() > 1 {
        root.join(path)
    } else {
        path.to_owned()
    };
    let status = Command::new(&program)
        .env_remove("TRUNK_TOKEN")
        .args(args)
        .current_dir(root)
        .status()
        .map_err(|e| format!("could not run {}: {e}", program.display()))?;
    if !status.success() {
        return Err(format!("{} exited with {status}", program.display()));
    }
    Ok("Simulation command completed. Review generated files with trunk status.\n".into())
}

pub fn execute(cwd: &Path, args: &[OsString]) -> Result<String, String> {
    if args == [OsStr::new("init")] {
        return initialize(cwd);
    }
    let root = &project_root(cwd)?;
    let read_only = matches!(
        args.first().and_then(|arg| arg.to_str()),
        Some("status" | "log" | "compare")
    ) || args == [OsStr::new("branch")];
    let _lock = if read_only {
        None
    } else {
        Some(operation_lock(root)?)
    };
    if let [cmd, dash, paths @ ..] = args {
        if cmd == "resolve" && dash == "--" && !paths.is_empty() {
            return resolve(root, paths);
        }
    }
    if let [cmd, dash, program, rest @ ..] = args {
        if cmd == "run" && dash == "--" {
            return run(root, program, rest);
        }
    }
    let words: Vec<&str> = args
        .iter()
        .map(|arg| {
            arg.to_str()
                .ok_or("command arguments must be valid Unicode")
        })
        .collect::<Result<_, _>>()?;
    match words.as_slice() {
        ["identity", name, email] if !name.trim().is_empty() && !email.trim().is_empty() => {
            git(root, ["config", "--local", "user.name", name])?;
            git(root, ["config", "--local", "user.email", email])?;
            Ok("Project commit identity saved.\n".into())
        }
        ["status"] => git(root, ["status", "--short", "--branch"]),
        ["log"] => git(root, ["log", "-50", "--format=%h %ad %s", "--date=short"]),
        ["log", "--full-id"] => git(root, ["log", "-50", "--format=%H %ad %s", "--date=short"]),
        ["commit", "-m", message] => commit(root, message),
        ["branch"] => git(root, ["branch", "--list"]),
        ["branch", name, rest @ ..] if rest.len() <= 1 => {
            let reference = valid_branch(root, name)?;
            let start = revision(root, rest.first().copied().unwrap_or("HEAD"))?;
            if git(root, ["symbolic-ref", "--quiet", "HEAD"])
                .is_ok_and(|current| current.trim_end() == reference)
            {
                return Err("this is the current branch. Use trunk pull to populate it or choose a new name".into());
            }
            git(root, ["branch", "--", name, &start])?;
            Ok(format!("Created branch {name}.\n"))
        }
        ["switch", name] => {
            named_branch(root, name)?;
            clean(root)?;
            git(
                root,
                ["switch", "--no-overwrite-ignore", "--no-guess", "--", name],
            )?;
            Ok(format!("Switched to {name}.\n"))
        }
        ["compare", base, head] => {
            let base = revision(root, base)?;
            let head = revision(root, head)?;
            let paths = git(
                root,
                ["diff", "--no-ext-diff", "--name-status", &base, &head, "--"],
            )?;
            if paths.is_empty() {
                return Ok("No changed files.\n".into());
            }
            let stats = git(
                root,
                ["diff", "--no-ext-diff", "--numstat", &base, &head, "--"],
            )?;
            Ok(format!("{paths}\nAdded\tDeleted\tFile\n{stats}"))
        }
        ["merge", "--reviewed", target, target_id, source, source_id] => {
            merge_reviewed(root, target, target_id, source, source_id)
        }
        ["merge", name] => merge(root, name),
        _ => Err("unknown command or invalid arguments. Run trunk --help for usage".into()),
    }
}
