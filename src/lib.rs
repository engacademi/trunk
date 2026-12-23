//! Shared command dispatch for the Trunk CLI and desktop client.
use std::ffi::OsString;
use std::path::Path;

pub mod account;
pub mod formats;
mod history;
pub mod local;
pub mod porcelain;
pub mod projects;
pub mod remote;
pub const SAMPLE_PROJECT: &str = "Mounting flange 0.5";

pub const HELP: &str = "Trunk • Engineering simulation version control
Usage: trunk [-C PROJECT_DIRECTORY] COMMAND [ARGS]

  formats [FILENAME]        Show website formats and their available reviews
  export-file REV PATH --output NEW_FILE
                            Save the exact bytes of one revision file
  auth login                Sign in with your Eng Academi username and password
  auth status | logout      Show your verified account or remove the saved login
  project list [--search TEXT] [--archived] [--cursor CURSOR]
                            List your Eng Academi projects
  project open SLUG         Open a working copy or find the website workspace
  project branches SLUG     List active website simulation branches and origins
  project files SLUG [--folder ID] [--before CURSOR]
                            List website file revisions and sizes
  clone [--branch NAME] PROJECT DIRECTORY
                            Download a linked project into a new directory
  add [--] PATH...          Stage selected files for the next snapshot
  restore --staged PATH...  Unstage selected files
  commit --staged -m TEXT   Snapshot staged files
  diff [--staged]           Inspect working or staged changes
  init                      Initialize an existing project directory
  identity NAME EMAIL       Set this project's commit identity
  status                    Show the branch and local file changes
  commit -m MESSAGE         Snapshot all nonignored project files
  branch [NAME [START]]     List local branches or create one at HEAD or START
  switch NAME               Switch a clean working tree to a local branch (alias: checkout)
  compare BASE HEAD         Show changed paths and line counts (alias: diff BASE HEAD)
  log                       Show the most recent 50 revisions on this branch
  show REV | reflog | fsck  Inspect a revision, recent ref changes or object integrity
  branch -m OLD NEW         Rename a local branch
  branch -d NAME            Delete a merged local branch
  stash push -m TEXT        Shelve tracked and untracked changes
  stash list | stash pop    Inspect shelves or restore the latest one
  restore --worktree -- FILE...    Discard working edits to selected paths
  restore --source REV -- FILE...  Restore selected paths from history
  tag [-a NAME -m TEXT [REV]]      List or create local release tags
  archive REV --output NEW.zip     Export an immutable revision
  merge NAME                Merge a local branch or refs/remotes/trunk/BRANCH
  merge --reviewed TARGET TARGET_ID SOURCE SOURCE_ID
                            Merge a reviewed local or fetched source revision
  resolve -- FILE...        Mark reviewed merge resolutions, including deletions
  merge --continue          Record the merge once all conflicts are resolved
  merge --abort             Restore the state before the conflicted merge
  run -- PROGRAM [ARGS...]  Run an installed simulator in the project directory
  link [API_URL] SLUG       Connect to an Eng Academi project
  push                      Publish the current branch to Eng Academi
  fetch                     Fetch project branches for comparison and list them
  pull                      Retrieve the linked project's current branch
";

pub fn execute(cwd: &Path, args: &[OsString]) -> Result<String, String> {
    execute_with_session(cwd, args, None)
}

pub fn execute_with_session(
    cwd: &Path,
    args: &[OsString],
    session: Option<&remote::SessionCredential>,
) -> Result<String, String> {
    let command = args.first().and_then(|arg| arg.to_str());
    match command {
        None if args.is_empty() => return Ok(HELP.to_owned()),
        Some("help" | "--help" | "-h") => return Ok(HELP.to_owned()),
        Some("--version" | "-V") => return Ok(format!("trunk {}\n", env!("CARGO_PKG_VERSION"))),
        Some("formats") => return formats::command(&args[1..]),
        Some("auth") => return account::command(&args[1..]),
        _ => {}
    }
    let restored;
    let credential = match session {
        Some(credential) => {
            credential.validate()?;
            credential
        }
        None => {
            restored = account::restore()?;
            &restored
        }
    };
    if let Some(result) = porcelain::dispatch(cwd, args, credential) {
        return result;
    }
    if let Some(result) = history::dispatch(cwd, args) {
        return result;
    }
    match command {
        Some("project") => projects::command(&args[1..], credential),
        Some("link" | "push" | "fetch" | "pull") => {
            let root = local::project_root(cwd)?;
            let _lock = local::operation_lock(&root)?;
            remote::execute(&root, args, credential)
        }
        Some("checkout" | "diff") => {
            let mut aliased = args.to_vec();
            aliased[0] = if command == Some("diff") {
                "compare"
            } else {
                "switch"
            }
            .into();
            local::execute(cwd, &aliased)
        }
        _ => local::execute(cwd, args),
    }
}
