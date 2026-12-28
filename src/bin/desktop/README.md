# The desktop app

`trunk-gui` shows one project at a time: what is on this computer beside what is in the cloud. It uses the same library as the terminal client, so both can work in the same folder.

| Page | What it does |
| --- | --- |
| Here and cloud | What you would push and what you would pull, with every change in words. One button commits, pulls, combines and pushes. A file that both sides changed is said before anybody presses it, with three choices: mine, the cloud's, both. A click on a file compares the two versions. |
| History | Every commit with its files, both versions of each, and the way back to an older one. Undo takes the last commit back while nobody else has it. |
| Branches | Create, switch, merge, rename and delete. Edits that are not committed come along to a new branch. |

## How it is made

| File | Holds |
| --- | --- |
| `app.rs` | The window: who is signed in, which project is open, what is remembered |
| `desk.rs` | One open project: looking at the folder, carrying out what the person asked for, the header |
| `home.rs`, `compare.rs`, `history.rs`, `branches.rs` | The pages |
| `seen.rs` | What the pages show of a project, read in one go and away from the interface |
| `sayings.rs` | What changed in ordinary files, in words. The library says it for designs |
| `plan.rs`, `sharing.rs` | What the one button says, and what it does |
| `watch.rs` | When to ask the cloud: the live stream while somebody looks, a question every two minutes without one |
| `versions.rs` | Two versions of one file, for [the viewer](../../../crates/viewer/README.md) |
| `session.rs`, `projects.rs`, `connecting.rs`, `file_types.rs`, `asking.rs` | Signing in, choosing a project, and the cards in front of a page |
| `background.rs` | Everything that takes longer than a frame runs in a thread: questions, of which the newest counts, and one operation at a time with progress and a way to stop |
| `driver.rs` | Lets a test use the window. Only in builds with `development-api` |

Three rules keep it quick and safe. The thread that draws never reads a file, asks the network or waits for a lock. Whatever comes from other people, such as names and messages, is cleaned by `words::clean` before it is shown. Files open in other programs only when their type is on the list in `open.rs`.

The window, the last project and the copies on this computer are remembered in `desktop.json` in Trunk's own data folder.

## Trying it out and testing it

```sh
cargo run --features desktop --bin trunk-gui -- path/to/folder
cargo test --features desktop,development-api --bin trunk-gui
cargo test --features desktop,development-api --test app -- --ignored
```

The last one needs Xvfb. It opens the real program on a screen of its own and uses it for a day: signing in with a code, cloning, comparing a circuit, a board and a 3D model, committing, pulling and pushing with one button, a conflict, a lost network, an older version from the history, a branch and its merge, other file types, the smallest window, and starting again without a network on a screen of 200 %. What it did is checked in the files and on the service. Its pictures are in `target/tmp/pictures`.

![This computer beside the cloud](../../../validation/desktop-home.png)

![A circuit, here and in the cloud](../../../validation/desktop-circuit.png)
