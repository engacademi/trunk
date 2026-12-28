# Trunk library and command line

`lib.rs` is a library. The command line (`main.rs`, `cli.rs`) and the desktop app (`bin/`) are two faces of it. Local work happens in this process with libgit2 and needs neither an account, nor a network, nor an installed Git. The installed Git is only called for what belongs to it: hooks, filter programs, signing, shelving, ZIP exports, `fsck`, and servers from before Trunk 1.0. Without it, those say what they need.

| Module | Contents |
| --- | --- |
| `project` | One working copy: opening it, its branches, and who may change it now |
| `worktree` | Files: what changed, staging, commits, switching, and finishing a move that was interrupted |
| `working_files` | Designs as the files other programs open. The only place that knows both forms |
| `merge` | Combining branches, conflicts, and settling them |
| `history` | Lists of revisions, differences, tags and exports |
| `state`, `cloud` | What this copy knows of the project, and this computer next to the cloud |
| `sync`, `pack`, `delta`, `transfer`, `upload`, `legacy` | Push, pull, fetch, clone and link |
| `large` | Files of 8 MiB and more: their cards, the folder, the store in `.git/trunk/large`, and the cloud |
| `api`, `session`, `account`, `projects` | Requests, who is signed in, signing in, and projects on the website |
| `formats`, `engine`, `doctor` | File types, the 3D converter, and what is wrong with this computer |
| `undo` | Taking back the last revision, and reversing an earlier one |
| `help`, `screen`, `update` | The words of the command line, a terminal's colour and width, and whether there is a newer Trunk |
| `error`, `task` | Errors with a kind, progress and cancellation |

## Use it from a program

Every operation returns a typed result that serializes to the JSON of `--json`. It fails with an `Error` that has a `kind()` for a program, a `message()` for a person and, for a conflict, the `files()` it is about. Whatever can take a while takes a `Task`.

```rust
trunk::introduce("trunk-desktop");                       // once, before the first request
let task = Task::new(|progress| show(progress));         // Step { stage, done, total } | Waiting { reason, seconds } | Note(text)
let stop = task.cancel_handle();                         // stop.cancel() from any thread; the task fails with Kind::Cancelled
```

`Sending`, `Receiving`, `Saving` and `Joining` count bytes, the other stages count objects or files. `Pace::saw(stage, done, total)` tells the speed of the last seconds and the time left, as the command line shows them.

One `Session` serves several tasks at once. Open a `Project` where you need it: that takes less than a millisecond. It can move to another thread and cannot be shared by two.

**Who is signed in.** `Session::restore()` never touches the network. `Kind::SignIn` means nobody is.

```rust
let sign_in = account::SignIn::start(&task)?;            // .code, .page, .direct_page
sign_in.open_browser();
let session = sign_in.wait(&task)?;                      // until it is approved, denied, expired or cancelled
account::login(name, password, &task)?;  account::login_token(token, &task)?;
session.check(&task)?;                                   // Kind::Offline and Kind::Busy end no session
account::logout(&task)?;
```

**This computer and the cloud.**

```rust
let why = cloud::refresh(&project, Ok(&session), &task)?; // None, or why the last known state has to do
let c = project.beside_cloud()?;                          // branch, cloud_branch, push, pull, to_push, to_pull, checked_at, files
for f in &c.files {                                       // path, design, changed: Here | Cloud | Both, uncommitted,
}                                                         // changes_here, changes_cloud, cloud_author, cloud_date, cloud_subject
project.contents(&f.path, cloud::Which::Cloud)?;          // or Working, Committed: the bytes as this person has them
```

**Sharing.**

```rust
sync::sync(&project, &session, merge, &task)?;            // pull, then push: (Option<Pulled>, Option<Pushed>)
sync::pull(&project, &session, merge, &task)?;            // Pulled { result, commits, files }
sync::push(&project, &session, sync::What::Branch(None), force, &task)?;   // or Tags, Delete(name). Pushed { branches, created, commits, files, names, bytes, again, web_url }
sync::fetch(&project, &session, &task)?;  sync::connect(&folder, &session, slug, &task)?;
sync::clone(&session, slug, &folder, branch, &task)?;     // starting it again continues it
```

`Kind::Conflict` with `merge: false` says that both sides moved on, and with what. With `merge: true` it leaves an unfinished merge: `project.conflicts()`, then `project.resolve(&paths, Take::Mine | Take::Cloud | Take::Both | Take::AsItIs)`, then `project.finish_merge()` or `project.abort_merge()`. `Kind::Stale` means that somebody pushed first.

**Files.** `project.status()`, `files(true)`, `add`, `unstage`, `commit`, `commit_staged`, `restore(revision, &paths)`, `shelve`, `unshelve`, `undo(&task)`, `revert(revision, &task)`, `diff`, `switch`, `create_branch(name, Some("trunk/name"))`, `log`, `show`, `compare`, `graph`, `file_at(revision, path)`, `export_file`. Set `project.accept_losses = true` after a person agreed that an edit gives something up.

**File types.** `project.file_types()` and `project.choose_file_type(kind, id, everywhere, &task)`. `trunk_files::Kind::ALL`, `kind.label()` and `trunk_files::types(kind)` have the words for a settings card. A choice applies here at once, and the next sync tells the website. With uncommitted designs it fails with `Kind::Conflict` and changes nothing.

**Large files.** Git keeps a card for a file of 8 MiB or more, and the contents travel beside it. Everything above works on such files as on others. What takes a while with them also comes with a `Task`: `commit_with`, `add_with`, `restore_with`, `resolve_with`, `archive_with`, `clone_with`.

```rust
project.away()?;                                          // files that are only in the cloud: .path, .size, .wanted
large::get(&project, &session, &paths, &task)?;           // bring them, or all with no paths
large::offload(&project, &session, &paths, &task)?;       // remove them here, once the project has them
large::bring(&project, &session, Some("v1.2"), &paths, &task)?;   // for an error with the code large::ONLY_IN_CLOUD
sync::clone_with(&session, slug, &folder, branch, true, &task)?;  // leaves them in the cloud. Cloned { away, .. }
project.convert_history(&task)?;                          // whole files out of revisions that were never pushed
```

`switch`, `merge`, `undo`, `revert`, `unshelve` and `resolve` never touch the network. A file whose contents are not on this computer is then missing from the folder and `wanted`, and `large::get` brings it, as the command line does by itself. `restore`, `export_file` and `archive` change nothing in that case and fail with the code `large::ONLY_IN_CLOUD`. `file_at` and `contents` give the bytes of the card, which `large::Card::read` knows, and never the file itself. `ChangedFile::large` tells such a file, and `changes` has its words.

**3D models** need a converter of about 50 MB, once for a computer. Until it is there they are SolidCraft files, and everything else goes on.

```rust
if let Some(waiting) = project.waiting_models()? {        // .models, .size in bytes; None as well when trunk.engine is never
    project.fetch_engine(&task)?;                         // a task of its own: it can take minutes, and cancelling it costs nothing
}                                                         // returns the files that were converted
```

Ask after clone, pull, sync, switch and a changed file type. The command line does so by itself, and after a download that did not finish it waits a day before it tries again.

## Designs in the folder

Git holds one light file for a design, such as `amp.easim.json`. In a copy that is linked to the cloud, the folder has what other programs open, such as `amp.kicad_sch`. Every call above takes and gives those files, with the design's own file as `design`.

- `.git/trunk/files.json` records what was written for which version. An edit is noticed by it and never overwritten. A file that another program only saved again counts as unchanged.
- The index holds the light files, marked as left out of the folder on purpose. The written files are listed in `.git/info/exclude`. Stock Git stays calm, and may move branches too: the next command follows.
- A design follows its main file when that is renamed or moved in a file manager, or saved in KiCad under another name while the old file goes. Every command looks for that first, and `status` then has the design as renamed. The same bytes tell it, or the identifiers inside a schematic or board.
- Committing reads edited files back into their design. When that is impossible, nothing is saved, and the message names the file and the reason.
- Then each edited file is written again as the design gives it to everybody, unless it changed since it was read. What a person agreed to give up stays in `.git/trunk/kept`, and a note says where.
- A design can have several files, such as a schematic and firmware. `status` names the one that changed. Lists of revisions and the comparison with the cloud go by the first one, and the words in `changes` say which it was.
- The files that KiCad and other programs keep for themselves, such as `amp.kicad_prl`, are never offered. That goes for `amp.kicad_pro` too, unless a board brings it.
- Both sides of a merge are combined by contents. When that needs a person, the other version lies beside theirs as `amp (cloud).kicad_sch`.

## Large files in the folder

The contract with the website is its `docs/trunk/LARGE_FILES.md`, and `crates/large` the format.

- The index holds the card, marked as left out of the folder on purpose, with the size and time of the real file. So neither libgit2 nor stock Git reads the file, and `git add` or `git commit -a` cannot take its contents. `.git/trunk/large.json` remembers what the folder shows. When stock Git moves a branch, the next command follows.
- `status` goes by size and time. A file that was only touched is read once, and that is remembered. One with another size has changed and is not read at all.
- `.git/trunk/large/new` has the boxes that the project does not have yet. They are never deleted before a push. `sent` and `files` have what the project has too, the newest up to `trunk.largeCache`, and they go first when a disk gets full.
- A file that is on its way lies in `large/parts` under the name of its contents. Whoever continues recognizes the pieces that are there by their hashes. It moves into the folder as a whole, once all of it was compared with its card.
- A file that leaves the folder, for example when a branch changes, waits in `large/files`. Going back is a rename, and the next version takes its pieces from there.
- A transfer begins with four connections, tries more and fewer, and keeps the number that is best for the line, up to 16. On a slow line it sends fewer boxes at a time, down to one, because a box that did not arrive as a whole is sent again.
- Git compares the size and the times in the index before it moves a file away, so they are always those of the file that has the card's contents, never those of an edit. It does not trust an entry that is as old as the index, in whole seconds. That is why `commit` waits for the next second when a file was saved in this one.
- A new large file that somebody adds with stock `git add` is whole in the index until the next `trunk commit`, which gives it a card. `git commit` refuses it: a folder with large files has a `pre-commit` hook for that, unless the project has hooks of its own.

## What holds everywhere

- One command at a time changes a working copy (`.git/trunk-operation.lock`), and nobody waits for the network while holding it. A command that was stopped is finished or undone by the next one. Edits made in between are kept in `.git/trunk/kept`.
- Nothing moves before all of it has arrived and been checked. A push names the value it expects, so it can be repeated safely.
- Names, messages and contents come from other people. No name leads out of the project or through a link, and control characters never reach a terminal.
