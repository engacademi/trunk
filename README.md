# Trunk

Trunk keeps every version of your engineering designs and simulation results, on your computer and in your project on [Eng Academi](https://www.engacademi.org). Push, pull and compare circuits, boards, 3D models and measurements, and keep working in KiCad, SPICE, CAD or the browser.

![Trunk: what is on this computer beside what is in the cloud, with every change in words](docs/pictures/this-computer-and-the-cloud.webp)

## Get it

| | |
| --- | --- |
| **Windows 10 and 11** | [Installer or ZIP](https://www.engacademi.org/trunk#download). The installer needs no administrator rights. The ZIP runs without installing. |
| **Linux** | [AppImage, Debian and Ubuntu package, or archive](https://www.engacademi.org/trunk#download). Any distribution since 2018, on x86-64. |
| **Mac** | A version is planned. Projects work in your browser today. |

One download has the app and the `trunk` command. You need nothing else, not even Git. [Step by step for each system, in a computer lab, and how to remove it](docs/INSTALL.md)

Windows warns about programs that few people have downloaded yet, and it will warn about this one. [What it says, and how to see that your file is the right one](docs/INSTALL.md#check-the-download)

## The first five minutes

**In the app.** Open Trunk and sign in with your browser. Choose a project under **In the cloud** and press **Copy here**. From then on you see both sides: what is on this computer and what is in the cloud, with every change in words. Edit your files in your own programs. The green button always says what it will do, such as **Commit 2 files, pull 1 and push**.

**In a terminal.** Your browser opens once and asks you to approve the computer. Trunk never sees your password.

```sh
trunk auth login
trunk clone motor-study            # a project of yours, by its short name
cd motor-study                     # edit its files in your own programs
trunk status                       # what you changed
trunk commit -m "Lower cutoff"     # save it as a version
trunk push                         # your team sees it on the project page
```

**Your files are in a folder already?** Connect the folder to a project on the website:

```sh
trunk link your-project
trunk commit -m "First version"
trunk push
```

## Files your tools open

The cloud keeps one light file of each design. Your computer gets the files that your programs open, and what you change in them comes back into the design.

| Design | On your computer | Or |
| --- | --- | --- |
| Circuit | KiCad schematic, which also simulates there | SPICE netlist for ngspice and LTspice |
| Circuit board | KiCad project | |
| 2D drawing | DXF or DWG, as it was saved | |
| 3D model | STEP | SolidCraft, STL, 3MF, OBJ, glTF |
| HDL and firmware | Source files | |
| Results | CSV | VCD for digital waveforms |

`trunk formats` shows the choices, and `trunk formats set circuit cir` changes one. Everything else in the folder, from measurements to reports, is kept exactly as it is. [More about file types](REMOTE.md#file-types)

## Compare what matters

![A circuit on this computer beside the one in the cloud, with the capacitor that differs marked in both](docs/pictures/circuit-here-and-in-the-cloud.webp)

Trunk says what is different in the words of an engineer: a capacitor went from 1 µF to 4.7 µF, a bore from 26 mm to 38 mm, a track from 0.25 mm to 0.5 mm. The app draws circuits and boards as KiCad does, and turns two 3D models together. When two people changed the same design, Trunk combines what it can and asks about the rest before it does anything. Nothing is lost.

## Large files

Assemblies, meshes, point clouds and long recordings are files like any other, up to 5 GB each. Only the parts that changed are sent. To save space, `trunk clone --without-large` leaves them in the cloud until you `trunk get` one, and `trunk offload` frees their space again. [More about large files](REMOTE.md#large-files)

## Without a network

Save, compare, switch and merge as much as you like. Push when you are back. A push or a download that was interrupted goes on where it stopped.

## Questions

`trunk help` lists the commands, `trunk help push` explains one, and `trunk doctor` says what is wrong on this computer and what to do. For everything else [open an issue](https://github.com/engacademi/trunk/issues) or write to [admin@engacademi.org](mailto:admin@engacademi.org).

[Signing in, sharing, file types and scripts](REMOTE.md) · [Install and remove](docs/INSTALL.md) · [Eng Academi](https://www.engacademi.org)

## For developers

Trunk is written in Rust. The command line and the app are two faces of one library. On Linux the tests need Git and a C compiler, and the one that uses the app in a real window needs Xvfb.

```sh
cargo run --bin trunk -- help                                        # the command
cargo run --features desktop --bin trunk-gui                         # the app
cargo test --locked --workspace --all-features                       # all tests, without a network or an account
cargo test --locked --all-features --test app -- --ignored           # the app, used in a window of its own
packaging/release.sh                                                 # every package, tested: docs/RELEASING.md
```

Released programs only talk to Eng Academi. `--features development-api` makes one that can also talk to a service on your own computer. [For development](REMOTE.md#the-service)

| Directory | Contents |
| --- | --- |
| [src](src/README.md) | The library, the command line and [the desktop app](src/bin/desktop/README.md) |
| [crates/files](crates/files/README.md) | Designs as the files of other programs, and back |
| [crates/large](crates/large/README.md) | Files of several gigabytes |
| [crates/viewer](crates/viewer/README.md) | Drawing engineering files and what changed in them |
| [tests](tests/README.md) | What is tested, and how |
| [packaging](packaging/README.md), [docs](docs/RELEASING.md) | Packages for Windows and Linux, and how a release is made |
| [examples](examples/README.md) | Small designs to try it with |
| [design](design/README.md), [research](research/README.md), [validation](validation/README.md) | Drafts, studies and measurements |

The [Eng Academi website](https://github.com/engacademi/engacademi_web) owns accounts, memberships and storage, and describes the protocol in its `docs/trunk/ARCHITECTURE.md`.

## Licence

Trunk is free to use, at home and at work. You may read, change and pass on its code. One thing is not allowed: to offer it to others in a commercial product or service that competes with Trunk or with Eng Academi. Two years after a version came out it is under the Apache License 2.0 as well, without that limit.

[LICENSE.md](LICENSE.md) has the exact terms, and only they count: the Functional Source License 1.1, with Apache 2.0 as its future licence. They cover version 1.0.0 too, although its downloads do not contain them yet.

Your designs stay yours. The software of others in Trunk keeps its own licences, which are in `LICENSES.txt` beside the program.
