# Windows 0.3 qualification

The production x64 package passed CRC and SHA-256 checks. Both extracted and installed executables matched the Cargo release artifacts byte for byte. Installing beside a running 0.2 instance produced a versioned executable, updated the user PATH and registered the Eng Academi Trunk Start menu shortcut. The installed production CLI successfully listed member projects using the account already signed in on this machine. Its first page returned 16 project rows. These checks made no writes to website projects.

## Functional controls

- Release-profile Rust tests passed on Windows, including native and CLI commands, merge recovery, shelf/restore, release tags, export, repository verification and project discovery. Production-origin checks passed. Windows native account, comparison, staged commit and history scenarios used an isolated credential and disposable projects. [Project menu](native-workspace-account.png) · [Comparison and merge](interfaces.md) · [Changes and history](../src/bin/desktop/README.md)
- Seven cross-repository integration cases passed using the real website routes, SQLite, authenticated loopback requests, the compiled client and temporary Git projects. Discovery excluded private projects for a second user. Opening then reopening a project preserved local uncommitted work. The suite verified branch bytes independently.
- Both packaged EASIM designs passed the website's own native file importer, which read C1 at 1 µF and 2.2 µF. Both OBJ files passed the paired directed-edge check in the fixture generator. [Input data](../examples/compare/README.md)
- The exported browser mockups exercised all 75 links in five shared workspaces, account gating, project search, camera motion, linked focus and overlay. The standalone app and offline examples have separate data sources. [Flow inventory](../design/USER_FLOWS.md)
- The registered renderer qualification evaluated correct visibility, successful completion, latency and work bounds separately. [Comparison and retained trials](native-canvas.md)

## First outcomes

The first shelving check found that Git for Windows 2.42 stored the contents of an untracked file with spaces but left it behind after `stash push` when Git's global literal pathspec mode was enabled. The same check failed again with a different extension. The client now restores Git's normal internal pathspec processing for pathless stash operations. The regression check verifies both the empty working copy after shelving and the actual bytes after restoring. A final archive comparison also detected a GUI build fingerprint change after adding a native regression-test module. The Windows package was rebuilt, reinstalled and matched to the final release binaries.
