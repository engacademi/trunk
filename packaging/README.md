# Packages

`packaging/release.sh` tests Trunk and makes every package from one commit. [How a release is made](../docs/RELEASING.md) · [How people install it](../docs/INSTALL.md)

| File | |
| --- | --- |
| `release.sh` | The one command. Runs the steps on the computer of the `Dockerfile`, or on this one |
| `steps.sh` | Each step on its own |
| `Dockerfile`, `computer.sh`, `rust-version`, `tools.py` | The computer that everything is built on: its system, its packages, its compiler, and the tools that no distribution has, each pinned by its checksum |
| `packages.py` | ZIP, installer, tarball, `.deb`, AppImage, `SHA256SUMS` and `latest.json`. The same programs give the same files |
| `notices.py`, `notices/` | Trunk's licence and those of everything in the programs. Stops when a new dependency comes without one |
| `windows/` | The installer's script and picture, the manifest and the readme of the ZIP. `build.rs` puts icon, version and manifest into the programs |
| `linux/` | Menu entry, the start of the AppImage, and what the `.deb` says of itself |
| `check/` | Trying it: what the programs need from a computer, Windows packages in Wine, Linux packages in clean systems, and a first day with Trunk |
| `engine.py` | The small archive of the 3D engine |
| `sign.sh` | Signs the Windows files with any certificate |

The programs are built with `--profile dist`. Those for Linux need glibc 2.28 and nothing else to start: Zig links them, and D-Bus, zlib and libgit2 are inside. The app loads the graphics and window libraries of the desktop when it opens, which is why the `.deb` recommends them and does not depend on them. Those for Windows need nothing that is not a part of Windows 10.
