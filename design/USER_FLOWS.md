# Trunk user flows

Each bullet opens a desktop mockup. The screens use local example data and simulate their actions. [Open the workflow library](flows/index.html) or [compare the flange in the full workspace](desktop/index.html).

**Support labels** apply to the underlying operation. **Available** means the Rust client or project server supports the operation. Qualifiers identify manual steps, terminal-only support, server checks, or a desktop preview. **Proposed** identifies a product requirement and its suggested interaction. Proposed commands describe future syntax. Each design in this atlas is an interactive specification. The website and executable have independent release cycles.

Sign into the real client with `trunk auth login` before running project commands. `→` separates consecutive steps. `trunk diff BASE HEAD` summarizes files and line counts. Revision-specific visualizations belong to the desktop viewer.

## Access & setup

- [Install Trunk](flows/index.html#install) — Extract the desktop and terminal clients and check the Git prerequisite. **Available.** `trunk --version`.
- [Sign in](flows/index.html#sign-in) — Sign into an Eng Academi account before opening a project. **Available.** `trunk auth login`.
- [Check session](flows/index.html#session) — Check which account and server authorize the current session. **Available.** `trunk auth status`.
- [Renew expired access](flows/index.html#expiry) — Reauthenticate after expiry and retry a blocked operation. **Available.** `trunk auth login`.
- [Sign out](flows/index.html#sign-out) — End the account session and return to sign-in. **Available.** `trunk auth logout`.
- [Use an OS terminal](flows/index.html#terminal) — Sign in, enter a working copy and save a revision from PowerShell, Command Prompt or a Unix shell. **Available.** `trunk status` → `trunk add -- designs/flange.step` → `trunk diff --staged` → `trunk commit --staged -m "Widen bore"`.

## Projects & working copy

- [Open a working copy](flows/index.html#open) — Open an initialized folder and inspect its active branch. **Available.** `trunk -C "C:/Work/mounting-flange" status`.
- [Initialize a project](flows/index.html#init) — Create a repository in an existing design folder. **Available.** `trunk init`.
- [Set commit author](flows/index.html#identity) — Choose the name and email recorded on this project’s commits. **Available.** `trunk identity "Ari Lin" "ari@example.org"`.
- [Link a website project](flows/index.html#link) — Associate a working copy with its Eng Academi project. **Available.** `trunk link <api-url> mounting-flange`.
- [Get a fresh checkout](flows/index.html#clone) — Create a new local directory and populate it with an existing Eng Academi project branch. **Terminal.** `trunk clone mounting-flange C:/Work/mounting-flange`.
- [Inspect local changes](flows/index.html#status) — Distinguish modified, added and deleted project files. **Available.** `trunk status`.
- [Exclude transient files](flows/index.html#ignore) — Exclude solver caches and local-only settings before a snapshot. **Available via file edit.** `Edit .gitignore, then run trunk status`.
- [Stage a selection](flows/index.html#stage) — Choose individual changed files for a revision. **Terminal.** `trunk add -- designs/flange.step`.
- [Unstage a change](flows/index.html#unstage) — Remove a staged file while keeping its local edits. **Terminal.** `trunk restore --staged -- results/load.csv`.
- [Save a revision](flows/index.html#commit) — Commit all nonignored design changes and their selected result files. **Available.** `trunk commit -m "Widen central bore"`.
- [Discard local edits](flows/index.html#discard) — Preview and explicitly discard uncommitted edits to a selected file. **Proposed.** `trunk restore --worktree designs/flange.step`.
- [Shelve and resume work](flows/index.html#stash) — Set unfinished edits aside and reapply them after switching tasks. **Proposed.** `trunk stash push -m "Fixture edits"` → `trunk stash pop`.
- [Commit staged changes](flows/index.html#staged-commit) — Inspect the staged selection and save it while retaining unstaged work. **Terminal.** `trunk commit --staged -m "Update flange model"`.
- [Inspect pending changes](flows/index.html#worktree-diff) — Inspect unstaged edits or the staged snapshot before saving a revision. **Terminal.** `trunk diff` → `trunk diff --staged`.

## Simulation runs

- [Run an installed simulator](flows/index.html#run) — Launch a solver with the project as its working directory. **Available.** `trunk run -- ngspice -b -r sweep.raw lowpass.cir`.
- [Save inputs and outputs](flows/index.html#outputs) — Review generated files and commit them with the design revision. **Available.** `trunk status` → `trunk commit -m "Capture AC sweep"`.
- [Recover a failed run](flows/index.html#retry-run) — Inspect the solver failure, correct the invocation and retry. **Available via sequence.** `trunk run -- ngspice -b -r sweep.raw lowpass.cir`.
- [Reproduce a recorded run](flows/index.html#reproduce) — Restore recorded inputs, tool version and settings; compare resulting outputs. **Proposed.** `trunk run replay <run-id>`.

## Branches & history

- [Create a branch](flows/index.html#create-branch) — Start an alternative at the current revision or an explicit start point. **Available.** `trunk branch wide-bore main`.
- [Switch branches](flows/index.html#switch) — Switch a clean checkout to another local branch. **Available.** `trunk switch wide-bore`.
- [Handle a blocked switch](flows/index.html#dirty) — Preserve dirty files and save them before changing branches. **Available.** `trunk status` → `trunk commit -m "Save working changes"` → `trunk switch main`.
- [Rename or retire a branch](flows/index.html#branch-manage) — Rename a topic branch or retire a merged branch with reviewed scope. **Proposed.** `trunk branch -m wide-bore bore-study; trunk branch -d mesh-refine`.
- [Browse history](flows/index.html#log) — Read revisions and messages on the active branch. **Available.** `trunk log`.
- [Inspect one commit](flows/index.html#show) — Inspect a commit’s parents, author, changed files and run provenance. **Proposed.** `trunk show a49d8c2`.
- [Tag a released design](flows/index.html#tag) — Create an annotated release tag at an exact approved revision. **Proposed.** `trunk tag -a v1.2 -m "Approved flange"`.
- [Restore a file revision](flows/index.html#restore) — Recover one file from history into a working copy and review the change. **Proposed.** `trunk restore --source v1.2 -- designs/flange.step`.
- [Revert a shared change](flows/index.html#revert) — Undo a published revision with a new, auditable commit. **Proposed.** `trunk revert a49d8c2`.
- [Apply a selected commit](flows/index.html#pick) — Bring one change across branches without merging the entire branch. **Proposed.** `trunk cherry-pick 681d2f4`.
- [Rebase local work](flows/index.html#rebase) — Move unpublished topic revisions onto a new base and handle stops. **Proposed.** `trunk rebase main`.

## Compare designs & results

- [Compare geometry previews](flows/index.html#geometry) — Inspect revision-specific CAD renders side by side. **Available.** `trunk diff main wide-bore`.
- [Compare design text](flows/index.html#text) — Inspect the same text artifact on both branches and review exact edits. **Available via previews.** `trunk diff main filter-tune`.
- [Compare circuit designs](flows/index.html#schematic) — Inspect changed components and wires on aligned light schematic canvases. **Proposed.** `trunk diff main filter-tune`.
- [Compare digital timing](flows/index.html#digital) — Compare signals from two VCD result sets at a shared timestamp. **Proposed.** `trunk diff --signals main gated-clock`.
- [Compare numeric results](flows/index.html#curves) — Compare compatible two-column CSV data on matching scales and units. **Available via desktop preview.** `trunk diff main wide-bore`.
- [Handle incompatible results](flows/index.html#units) — Keep incompatible units or axes in separate views and expose raw values. **Proposed.** `trunk diff --results --table main experiment`.
- [Inspect binary changes](flows/index.html#binary) — Identify an opaque artifact by revision, object identity and size. **Available.** `trunk compare main wide-bore`.
- [Review an added or deleted file](flows/index.html#one-sided) — Represent missing revisions explicitly while reviewing an addition or deletion. **Available via desktop preview.** `trunk diff main wide-bore`.

## Synchronize

- [Fetch project branches](flows/index.html#fetch) — Refresh the known remote tips while preserving the checkout. **Available.** `trunk fetch`.
- [Pull the active branch](flows/index.html#pull) — Fast-forward a checkout to a newer version of the linked branch. **Available.** `trunk pull`.
- [Push a branch](flows/index.html#push) — Publish committed designs and outputs to the linked website project. **Available.** `trunk push`.
- [Inspect a teammate’s branch](flows/index.html#peer) — Fetch, compare and create a local checkout from a remote-only topic. **Available.** `trunk fetch` → `trunk branch peer refs/remotes/trunk/wide-bore` → `trunk switch peer`.
- [Reconcile a rejected push](flows/index.html#divergence) — Fetch a newer remote tip and review divergent revisions before merging. **Available.** `trunk fetch` → `trunk compare main refs/remotes/trunk/main`.
- [Retry interrupted sync](flows/index.html#retry-sync) — Recover after a connection failure and verify the resulting remote head. **Available via retry.** `trunk fetch` → `trunk push`.
- [Transfer a large result](flows/index.html#large-artifact) — Upload large solver output in bounded resumable chunks, then verify its content. **Proposed.** `trunk artifact push results/transient.raw --resume`.
- [Publish a result through artifact storage](flows/index.html#artifact-store) — Check available project artifact capacity, upload an oversized solver result to the authorized store and commit its immutable pointer. **Proposed.** `trunk artifact publish results/transient.raw --store project`.
- [Retrieve a result by its pinned ID](flows/index.html#artifact-read) — Open a revision pointer, check project access and download or reuse the matching solver artifact. **Proposed.** `trunk artifact pull results/transient.raw`.

## Review & merge

- [Request a design review](flows/index.html#request) — Open a review with a source branch, destination, reviewer and simulation evidence. **Proposed.** `trunk pr create --base main --head wide-bore`.
- [Discuss a design change](flows/index.html#comment) — Anchor a review note to an artifact and the revision being discussed. **Proposed.** `trunk pr comment 12 --file designs/flange.step`.
- [Approve or request changes](flows/index.html#approve) — Record a reviewer decision against the exact heads they inspected. **Proposed.** `trunk pr review 12 --approve`.
- [Review and merge](flows/index.html#merge) — Verify direction and both revision IDs before merging into the checked-out target. **Available.** `trunk merge --reviewed main <target-id> wide-bore <source-id>`.
- [Recheck a moved head](flows/index.html#stale) — Stop a merge when a reviewed branch moves, then compare again. **Available.** `trunk compare main wide-bore`.
- [Resolve a text conflict](flows/index.html#conflict) — Inspect both edits, edit the file externally and mark the reviewed path resolved. **Available via manual edit.** `trunk resolve -- designs/filter.cir`.
- [Resolve a binary conflict](flows/index.html#binary-conflict) — Choose or rebuild a replacement in the authoring tool before marking it resolved. **Available via manual edit.** `trunk resolve -- designs/flange.step`.
- [Complete a resolved merge](flows/index.html#continue) — Check that all conflicts are resolved and create the merge revision. **Available.** `trunk merge --continue`.
- [Abort a conflicted merge](flows/index.html#abort) — Cancel a merge and return to the clean pre-merge checkout. **Available.** `trunk merge --abort`.

## Collaboration & recovery

- [Manage project access](flows/index.html#members) — Invite teammates and select the project roles that authorize access. **Proposed client / website flow.** `Use project team settings on the website`.
- [Protect a release branch](flows/index.html#policy) — Require review and successful checks before changes reach a protected branch. **Proposed.** `trunk policy set main --reviews 1`.
- [Handle read-only access](flows/index.html#denied) — Show a denied write, retain local work and offer a permitted read action. **Available (server enforcement).** `trunk fetch`.
- [Handle storage limits](flows/index.html#quota) — Inspect a transfer rejected by the server and retry after resolving the size or quota limit. **Available (server enforcement).** `trunk status` → `trunk push`.
- [Inspect project activity](flows/index.html#audit) — Trace who changed a shared reference and which revisions were involved. **Proposed.** `trunk audit --branch main`.
- [Export an exact revision](flows/index.html#export) — Package a fixed design revision and selected outputs for handoff. **Proposed.** `trunk archive v1.2 --output flange-v1.2.zip`.
- [Recover a lost branch](flows/index.html#recover) — Find a previous branch tip and restore a new local reference. **Proposed.** `trunk reflog` → `trunk branch recovered a49d8c2`.
- [Verify repository integrity](flows/index.html#integrity) — Check that reachable objects exist and diagnose missing artifact data. **Proposed.** `trunk fsck`.
- [Recover missing data](flows/index.html#repair) — Retrieve verified copies of missing objects from a trusted remote or backup. **Proposed.** `trunk repair --from origin`.
- [Handle a busy working copy](flows/index.html#busy) — Let the concurrent operation finish, inspect status, then retry the original command. **Available.** `trunk status`.
- [Archive and recover a project](flows/index.html#archive-project) — Freeze project writes, inspect recovery options and restore during the retention period. **Proposed client / website flow.** `Proposed website project lifecycle settings`.
- [Reserve a CAD file](flows/index.html#lock) — Acquire an exclusive edit lock for a shared binary before opening it in the CAD authoring tool. **Proposed.** `trunk lock -- designs/flange.sldprt`.
- [Inspect a held CAD lock](flows/index.html#locked) — See who is editing a locked part and request a handoff without taking ownership. **Proposed.** `trunk locks -- designs/flange.sldprt`.
- [Release a CAD lock](flows/index.html#unlock) — Verify that the revised binary was published, then release the edit reservation for the next engineer. **Proposed.** `trunk unlock -- designs/flange.sldprt`.
