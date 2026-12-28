# What people do with Trunk, and what works

Of these 78 things, 59 work in a terminal, 4 in the desktop app and 3 on the website. 12 are planned and not started: reviews, locks, branch rules, recorded simulation runs, rebase, cherry-pick, and a few smaller ones. `trunk help COMMAND` has the details of each command, and a test checks that every command named here exists.

Each name leads to its picture in the [interactive proposal](flows/index.html#open). That proposal uses example data, and shows the planned things as if they were there.

## Projects

| | State | How |
| --- | --- | --- |
| [Open a project](flows/index.html#open) | Works | `trunk project list`, `trunk project open mounting-flange` |
| [Get a fresh copy](flows/index.html#clone) | Works | `trunk clone mounting-flange` |
| [Start a project in a folder](flows/index.html#init) | Works | `trunk init` |
| [Connect a folder to a website project](flows/index.html#link) | Works | `trunk link mounting-flange`, `trunk push` |
| [See who is signed in](flows/index.html#session) | Works | `trunk auth status` |
| [Sign in](flows/index.html#sign-in) | Works | `trunk auth login` |
| [Sign out](flows/index.html#sign-out) | Works | `trunk auth logout` |
| [Renew access](flows/index.html#expiry) | Works | By itself. After 90 days without use: `trunk auth login` |
| [Install Trunk](flows/index.html#install) | Works | Unpack the download. `trunk --version`, and `trunk update --check` for a newer one |
| [Use an ordinary terminal](flows/index.html#terminal) | Works | `trunk help`, and `trunk completions bash` for completion |

## Changes and history

| | State | How |
| --- | --- | --- |
| [See what changed](flows/index.html#status) | Works | `trunk status` |
| [Look at changes line by line](flows/index.html#worktree-diff) | Works | `trunk diff`, `trunk diff --staged` |
| [Choose files for a revision](flows/index.html#stage) | Works | `trunk add Boards/amp.kicad_pcb` |
| [Take a file out again](flows/index.html#unstage) | Works | `trunk restore --staged results/load.csv` |
| [Save only what was chosen](flows/index.html#staged-commit) | Works | `trunk commit --staged -m "Update flange"` |
| [Save every change](flows/index.html#commit) | Works | `trunk commit -m "Wider bore"`, and `trunk undo` to take it back before a push |
| [Leave out caches and settings](flows/index.html#ignore) | Works | List them in `.gitignore`. In a project from the cloud, what KiCad and simulators keep for themselves is left out already |
| [Discard edits](flows/index.html#discard) | Works | `trunk restore --worktree -- Boards/amp.kicad_pcb` |
| [Put work aside](flows/index.html#stash) | Works | `trunk stash push -m "Fixture"`, `trunk stash pop` |
| [Make a branch](flows/index.html#create-branch) | Works | `trunk branch wide-bore main` |
| [Move to a branch](flows/index.html#switch) | Works | `trunk switch wide-bore` |
| [Move with unsaved work](flows/index.html#dirty) | Works | `trunk switch main` stops and names the files. `trunk commit -m TEXT` or `trunk stash push -m TEXT` |
| [Rename or delete a branch](flows/index.html#branch-manage) | Works | `trunk branch -m wide-bore bore`, `trunk branch -d bore`, `trunk push --delete bore` |
| [Look through history](flows/index.html#log) | Works | `trunk log` |
| [Look at one revision](flows/index.html#show) | Works | `trunk show 3f2c9ab` |
| [Mark a released design](flows/index.html#tag) | Works | `trunk tag -a v1.2 -m "Approved"`, `trunk push --tags` |
| [Bring back an older file](flows/index.html#restore) | Works | `trunk restore --source v1.2 -- Boards/amp.kicad_pcb` |
| [Reverse a shared change](flows/index.html#revert) | Works | `trunk revert 3f2c9ab` |
| [Take one change from another branch](flows/index.html#pick) | Planned | Cherry-pick |
| [Move work onto a newer base](flows/index.html#rebase) | Planned | Rebase. Until then: `trunk merge main` |
| [Run a simulator](flows/index.html#run) | Works | `trunk run -- ngspice -b -r sweep.raw lowpass.cir` |
| [Save inputs and results together](flows/index.html#outputs) | Works | `trunk commit -m "AC sweep"` |
| [Repeat a failed run](flows/index.html#retry-run) | Works | `trunk run` again. When the simulator fails, `trunk run` fails too |
| [Repeat a recorded run](flows/index.html#reproduce) | Planned | Recorded simulation runs |

## Compare

| | State | How |
| --- | --- | --- |
| [3D models](flows/index.html#geometry) | Works in the desktop app | Side by side, overlaid |
| [Circuits](flows/index.html#schematic) | Works in the desktop app | Side by side, overlaid |
| [Digital waveforms](flows/index.html#digital) | Works in the desktop app | VCD files |
| [Numeric results](flows/index.html#curves) | Works in the desktop app | CSV files as tables and curves |
| [Text files](flows/index.html#text) | Works | `trunk compare main wide-bore`, `trunk diff` |
| [Results with other units](flows/index.html#units) | Planned | Views that keep incompatible units apart |
| [Files without a viewer](flows/index.html#binary) | Works | `trunk compare main wide-bore` names them. `--json` has their sizes |
| [Added and deleted files](flows/index.html#one-sided) | Works | `trunk compare main wide-bore` |
| This computer and the cloud | Works | `trunk compare`, `trunk compare cloud Boards/amp.kicad_pcb` |

## Share

| | State | How |
| --- | --- | --- |
| [Look at the cloud](flows/index.html#fetch) | Works | `trunk fetch` |
| [Bring what others did](flows/index.html#pull) | Works | `trunk pull` |
| [Send revisions](flows/index.html#push) | Works | `trunk push`, or `trunk push drop-test` for a new branch on the project |
| [Look at a colleague's branch](flows/index.html#peer) | Works | `trunk branch wide-bore trunk/wide-bore`, `trunk switch wide-bore` |
| [Both sides moved on](flows/index.html#divergence) | Works | `trunk pull` says what would happen, `trunk pull --merge` combines both |
| [Go on after a lost connection](flows/index.html#retry-sync) | Works | The same command again |
| [Send large results](flows/index.html#large-artifact) | Works | `trunk push`. Files of up to 5 GB each. Only what is new in them goes over the line, and an interrupted push goes on |
| [Keep large results elsewhere](flows/index.html#artifact-store) | Works | Files of 8 MB or more are kept beside the history by themselves. `trunk clone --without-large PROJECT` and `trunk offload results/transient.raw` leave them in the cloud, `trunk get results/transient.raw` brings them |
| [Get one large result](flows/index.html#artifact-read) | Works | `trunk export-file v1.2 results/transient.raw --output transient.raw` |
| [Ask for a review](flows/index.html#request) | Planned | Reviews |
| [Discuss a change](flows/index.html#comment) | Planned | Reviews |
| [Approve or ask for changes](flows/index.html#approve) | Planned | Reviews |
| [Combine branches](flows/index.html#merge) | Works | `trunk merge wide-bore` |
| [A branch moved meanwhile](flows/index.html#stale) | Works | `trunk push` stops and says so |
| [Settle a conflict in text](flows/index.html#conflict) | Works | Edit the file, `trunk resolve designs/filter.cir` |
| [Settle a conflict in a design](flows/index.html#binary-conflict) | Works | Both versions lie side by side. `trunk resolve Boards/amp.kicad_pcb --mine`, `--cloud` or `--both` |
| [Finish a merge](flows/index.html#continue) | Works | `trunk merge --continue` |
| [Give up a merge](flows/index.html#abort) | Works | `trunk merge --abort` |

## Project settings

| | State | How |
| --- | --- | --- |
| [Say who you are](flows/index.html#identity) | Works | `trunk identity "Ari Lin" ari@example.org` |
| [Invite people](flows/index.html#members) | On the website | The project's team settings. `trunk open` leads to the project |
| Choose file types | Works | `trunk formats`, `trunk formats set circuit cir` |
| [Protect a branch](flows/index.html#policy) | Planned | Branch rules |
| [Work without the right to write](flows/index.html#denied) | Works | `trunk pull` and `trunk compare` work. `trunk push` says that your role does not allow it |
| [Reach a storage limit](flows/index.html#quota) | Works | `trunk push` says so, and nothing is lost |
| [See who did what](flows/index.html#audit) | On the website | The project's activity |
| [Export a revision](flows/index.html#export) | Works | `trunk archive v1.2 --output flange-v1.2.zip` |
| [Find a lost branch](flows/index.html#recover) | Works | `trunk reflog`, `trunk branch found 3f2c9ab` |
| [Check that everything is there](flows/index.html#integrity) | Works | `trunk fsck` |
| [Get missing data again](flows/index.html#repair) | Planned | A repair from the project. Until then: `trunk clone` into a new folder |
| [Another command is at work](flows/index.html#busy) | Works | Trunk waits a moment, then says so |
| Something does not work | Works | `trunk doctor` |
| [Archive a project](flows/index.html#archive-project) | On the website | The project's settings |
| [Reserve a file](flows/index.html#lock) | Planned | Locks |
| [See who holds a file](flows/index.html#locked) | Planned | Locks |
| [Release a file](flows/index.html#unlock) | Planned | Locks |
