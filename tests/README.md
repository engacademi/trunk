# Tests

`cargo test --locked --all-features --workspace` runs everything. Git must be on PATH. No test needs a network, an account or a keyring: each runs the compiled command line in a home of its own.

| File | What it checks |
| --- | --- |
| `hostile.rs` | Projects that somebody prepared to do harm: names that lead elsewhere, links, words that steer a terminal. `TRUNK_NAMES=windows` gives a test build the names of Windows on any system |
| `same_as_git.rs` | Random work done with Trunk and with stock Git ends in the same files, revisions, index and status. `TRUNK_SEED` and `TRUNK_CASES` choose the sequences |
| `local_workflows.rs` | Work without an account: commits, branches, merges, shelves, exports, simulators |
| `working_copy.rs` | Hooks, filters, a computer without Git, files in the way, and commands killed half way |
| `working_files.rs` | Designs as the files of other programs: edited, saved again without a change, merged, moved by stock Git, killed half way, and shown in other types |
| `engine.rs` | 3D models without their converter, with it, and when it comes later. `-- --ignored` downloads the real one |
| `sync.rs` | Two copies of one project: lost answers, two people at once, busy and broken connections, killed clones, large pushes that go on |
| `large.rs` | Files of 8 MiB and more: small changes that travel small, conflicts, branches without a network, files that stay in the cloud, stock Git beside it, lost and damaged contents. `-- --ignored` adds one of 5 GB and 2,000 at once |
| `commands.rs` | Help, typing errors, completions, colour, `push` under a new name, `open` and `update --check`, and that every command in the documents exists |
| `undo.rs` | `undo` and `revert`, with merges, hooks and designs |
| `account.rs` | Signing in, renewal by many commands at once, signing out, and `trunk doctor` |
| `library.rs` | The library as the desktop app uses it, with progress and cancellation |
| `disk.rs` | A full disk and one that cannot be written. Linux, and only as an administrator |
| `projects.rs` | Projects, branches and files on the website |

`support/service.rs` is a small Eng Academi in the test's own process. It follows the contract in the website's `docs/trunk/ARCHITECTURE.md`, lets stock Git check every pack, and fails in the ways a test orders. `support/boxes.rs` is its storage for large files, after `docs/trunk/LARGE_FILES.md`. `support/world.rs` has copies of one project that share through it.

The desktop app has its own tests in `src/bin/desktop`. Those that need a window are ignored here and run from `validation/`.
