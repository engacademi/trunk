# Rust client

`main.rs` accepts the project directory and operating system arguments. `lib.rs` dispatches the same commands for the terminal and desktop entry points. `account.rs` verifies the website identity and manages the shared OS credential. `local.rs` runs Git and external simulators. `porcelain.rs` implements cloning, staging and working-copy diffs. `remote.rs` implements project linking and authenticated transfer. The desktop application lives in `bin`.

## Local workflow

`trunk project list` shows the signed-in account's website projects, including collaborations. Add `--search TEXT` to query project titles and summaries, `--archived` for archived projects, or `--cursor CURSOR` for the next page. `trunk project open SLUG` prints the path to the same working copy the desktop opens. It downloads the first checkout and preserves local work when reopened. For a project with unavailable repository hosting, it returns the member's website workspace URL. `trunk project files SLUG` lists current website file names, versions and byte sizes. Pass `--before CURSOR` for the next page. Use `trunk pull` to retrieve later commits from a hosted repository. An empty Trunk history starts on main. Website-native saved designs enter the repository when their files are exported and committed.

Sign in with `trunk auth login` before opening a project. The CLI and desktop use the same account and validate access through the website. See [Account and remote setup](../REMOTE.md).

1. Open a dedicated directory with the simulation files and run `trunk init`. A new Git worktree stores the design, setup, libraries, results and notes. Add scratch caches and machine-specific paths to `.gitignore`. A project can also include plots exported as PNG or JPEG.
2. Run `trunk identity "Your Name" "you@example.org"` to set the author for this project, or use your existing Git identity.
3. Run `trunk run -- PROGRAM ARG...` with an installed simulator's CLI. It inherits your environment and terminal and runs from the project root. Specify the solver's own output path inside this directory. Capturing exact solver versions, dependencies, arguments and units in a project text file makes a saved experiment easier to reproduce.
4. Inspect `trunk status`. Use `trunk commit -m "Describe the experiment"` to stage and snapshot all nonignored project files, including deletions. If Git rejects a commit, files can remain staged. Fix the reported issue and retry. External tools and untracked files outside the project stay outside the snapshot.
5. Run `trunk branch alternative` and `trunk switch alternative`, edit or rerun, then commit. Use `trunk compare main alternative` for changed paths and line counts. A dash in a numeric column marks a binary file. Use `trunk log` to identify a specific revision to compare.
6. Switch to a clean destination branch and run `trunk merge alternative`. For a conflict, inspect both revisions, edit the affected files, run `trunk resolve -- FILE...` with project-relative paths, then `trunk merge --continue`. `trunk merge --abort` discards in-progress merge resolutions and restores the pre-merge revision. For a binary conflict, choose or regenerate a complete file before marking it resolved.

All subdirectories resolve to the nearest project root. New Trunk projects write a version marker in the repository's local Git configuration. A regular Git checkout can be inspected with native Git. Use `trunk clone PROJECT_SLUG DIRECTORY` to create another Trunk checkout.

## Review another engineer's branch

Run `trunk fetch` in a linked project to refresh the available branch heads. To review a teammate's `thermal` branch, run `trunk compare main refs/remotes/trunk/thermal`. From a clean local `main`, `trunk merge refs/remotes/trunk/thermal` integrates the fetched revision. Run `trunk push` to publish the merged branch. If you want to continue editing the teammate's branch, use `trunk branch thermal refs/remotes/trunk/thermal` and `trunk switch thermal`. The matching branch name is the destination for later pushes and pulls.

## File model

Trunk serializes writes, network operations and simulator runs across its CLI and desktop app with an OS-held repository lock. Concurrent attempts report a busy project and can be retried. Direct Git commands and file edits from other programs use their own locking behavior. Trunk removes its website bearer token from the environment passed to simulators and ordinary Git operations.

Each revision versions the bytes of ordinary tracked files together. File type determines which solver or viewer can interpret a file. Native Git handles content reuse, branch history, ordinary text merging and binary conflicts. Trunk uses the local Git configuration `core.autocrlf=false` for reproducible bytes across operating systems. A project's explicit `.gitattributes` still applies. Nested repositories, Git LFS pointers and symlinks have Git's native semantics. Copy their required data into the project as ordinary files to make a self-contained revision.

## Changes and history

The Changes workspace lets you stage or unstage individual paths, inspect the staged or working diff, commit a selection, shelve work, and open a saved revision from History. Export a selected revision as a ZIP. The matching shell commands include `trunk show REV`, `trunk stash push -m TEXT`, `trunk stash pop`, `trunk restore --source REV -- FILE`, `trunk tag -a NAME -m TEXT`, `trunk archive REV --output NEW.zip`, `trunk reflog` and `trunk fsck`. Tags, shelves and branch rename/delete apply to the local project. Publishing uses branch refs.

Use `trunk project branches PROJECT` to list website simulation branches. Inside a working copy, `trunk branch` lists Git branches.

Run `trunk formats` for the website format catalog or `trunk formats FILE` for the workflow associated with a filename. `trunk export-file REV PROJECT_PATH --output NEW_FILE` streams one committed file without loading its full contents into the client. Supply the source path relative to the project root and a new destination relative to the terminal's working directory or an absolute destination. A failed export leaves the destination untouched.
