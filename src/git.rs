//! The installed Git, for the work that belongs to it: hooks, filter programs, signing, and rare commands.
//! Everything common runs in this process, so a person without Git misses only what this file does.
use crate::error::{Error, Kind, Result};
use std::{
    env,
    ffi::OsStr,
    io::{ErrorKind, Write},
    path::Path,
    process::{Command, Output, Stdio},
};

/// Run Git against the selected project even when Trunk was started by a Git hook, a build system or an
/// editor that has another repository in its environment.
pub fn git_command(root: &Path) -> Command {
    let mut cmd = Command::new("git");
    #[cfg(windows)]
    {
        // The desktop captures Git's output and needs no console window.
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
        .env("GIT_TERMINAL_PROMPT", "0")
        // Where Git LFS is set up, Git would ask it for the large files of a project with rules for it, at a service
        // that it does not know. It leaves their cards alone, and Trunk puts the files in their places.
        .env("GIT_LFS_SKIP_SMUDGE", "1");
    cmd
}

pub(crate) const DOWNLOADS: &str = "https://git-scm.com/downloads";

/// "2.43.0", or None when Git is not installed.
pub(crate) fn version() -> Option<String> {
    let out = git_command(Path::new(".")).arg("--version").output().ok()?;
    let text = String::from_utf8(out.stdout).ok()?;
    Some(text.trim().strip_prefix("git version ")?.to_owned())
}

pub(crate) fn missing(why: &str) -> Error {
    Error::new(
        Kind::NeedsGit,
        format!("{why} needs Git, which is not installed on this computer. Get it from {DOWNLOADS}, then try again."),
    )
}

/// Run one Git command. `why` completes the sentence "… needs Git" for a computer without it.
pub(crate) fn run<I, S>(root: &Path, why: &str, args: I) -> Result<Vec<u8>>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    finish(git_command(root).args(args), why)
}

pub(crate) fn finish(command: &mut Command, why: &str) -> Result<Vec<u8>> {
    checked(output(command, why)?)
}

/// Pass `input` to Git's standard input.
pub(crate) fn feed(command: &mut Command, why: &str, input: &[u8]) -> Result<Vec<u8>> {
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| unstarted(e, why))?;
    let mut stdin = child.stdin.take().expect("piped");
    let written = stdin.write_all(input);
    drop(stdin);
    let result = checked(child.wait_with_output()?);
    // When Git refuses its input, its own message explains more than a broken pipe.
    result.and_then(|out| written.map(|()| out).map_err(Error::from))
}

pub(crate) fn output(command: &mut Command, why: &str) -> Result<Output> {
    command.output().map_err(|e| unstarted(e, why))
}

fn unstarted(error: std::io::Error, why: &str) -> Error {
    match error.kind() {
        ErrorKind::NotFound => missing(why),
        _ => format!("Git could not start: {error}").into(),
    }
}

fn checked(out: Output) -> Result<Vec<u8>> {
    if out.status.success() {
        return Ok(out.stdout);
    }
    let words = [out.stdout, out.stderr].concat();
    let words = String::from_utf8_lossy(&words);
    Err(match words.trim_end() {
        "" => format!("Git stopped with {}.", out.status).into(),
        words => words.into(),
    })
}

pub(crate) fn text(bytes: Vec<u8>) -> String {
    String::from_utf8_lossy(&bytes).into_owned()
}
