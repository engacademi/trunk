# Work with an Eng Academi project

The project in the cloud and the copy on your computer are two places for the same work. A branch here and a branch of the same name on the website are one branch.

```text
trunk auth login                  approve the code in your browser
trunk clone motor-study           copy a project to this computer
trunk status                      your changes, and what is not shared yet
trunk commit -m "Wider bore"      save them as a revision
trunk sync                        bring what others did, then send yours
```

For a folder you already have: `trunk init`, `trunk link motor-study`, `trunk push`.

## Sign in

`trunk auth login` shows a short code and opens the website, where you approve it. This also works for accounts that sign in with Google. On a computer without a browser, open the address on any device. `trunk auth login --username NAME` asks for a password instead.

The session is kept in Windows Credential Manager, the macOS keychain or the Linux Secret Service, and renews itself while you use Trunk. On a Linux computer without a keyring it is a file that only your account can read (`~/.local/share/Eng Academi/Trunk/session.json`). Your devices are listed in your account settings on the website, where you can sign one out. `trunk auth logout` does it from here.

For automation, set `TRUNK_TOKEN`. It is never stored and never passed on to simulators or Git. `--password-stdin` and `--token-stdin` read from a password manager.

## This computer and the cloud

`trunk compare` shows what you would push, what you would pull, and which files differ and on which side. `trunk compare cloud FILE` shows how your file as it is now differs from the one in the cloud. Without a connection both show the last known state and say how old it is.

`trunk pull` brings the project's version of your branch and lists who changed what. When both sides moved on, it stops and says what would happen. `trunk pull --merge` combines them. When a file needs you, `trunk resolve FILE --mine`, `--cloud` or `--both` settles it, then `trunk merge --continue`. `trunk merge --abort` goes back. Changes that you have not committed are never overwritten.

A push is refused when somebody pushed first: pull, then push again. `trunk push --force` replaces the branch on the project, but only if it is still what you last saw.

`trunk push drop-test` sends your current branch under another name, and the project gets a new branch. `trunk open` shows the project on the website, and `trunk open Boards/amp.kicad_pcb` one of its files.

`trunk undo` takes back your last revision as long as you did not push it, and keeps your files as they are. For anything that others may have, `trunk revert REVISION` makes a new revision that reverses it.

## File types

The cloud keeps one light file of each design. Your copy has the files your programs open: KiCad boards, DXF, STEP, sources. `trunk formats` lists them, and `trunk formats set board light` changes one, here or with `--everywhere` in all your projects. It is the same setting as in the Version control tab. Edit the files in your own programs and commit as usual. Rename or move them as you like: the design follows. `trunk add --plain FILE` keeps a file as it is and not as a part of its design.

3D models need a converter of about 50 MB. Trunk gets it once for your computer, when a model needs it, and checks it before it runs. Until then those models are SolidCraft files (`.sc`), and nothing else waits. `trunk formats engine` gets it now. `trunk formats engine never`, or `trunk.engine = never` in Git's configuration, keeps it off a computer.

## Large files

Files of 8 MiB (8.4 MB) or more travel beside the history: assemblies, meshes, point clouds, measurements and results, up to 5 GB each. You commit, push and pull them like any other file. A small change in a large file travels small, because only the parts that are new go over the line. `trunk commit` says how much that is.

```sh
trunk clone --without-large motor-study   # large files stay in the cloud
trunk get meshes/housing.stl              # bring one, or all of them with trunk get
trunk offload results/sweep.csv           # free its space here, once it is pushed
```

`trunk status` lists the files that are only in the cloud. They stay a part of every revision, and you can work on everything else. When you and the project both changed a large file, nobody can combine the two. `trunk resolve FILE --mine`, `--cloud` or `--both` settles it.

After a push, Trunk keeps up to 2 GB of what it sent, so that going back to an older version often needs no download. `git config trunk.largeCache 500000000` sets another number of bytes, here or with `--global` for all your projects.

A large file that an older Trunk or Git saved inside the history stays there and keeps working. One of more than 100 MB stops a push. `trunk convert` then makes the revisions that you have not pushed anew, with the file beside the history.

Git works in the same folder. In the place of a large file it has a short text with its fingerprint and size, and it leaves the file itself alone. `git commit` refuses a new large file and says to save it with `trunk commit` instead: Trunk puts a `pre-commit` hook for that into a folder with large files, unless there is one already. To take a large file out of the project and keep it in the folder, Git needs `git rm --cached --sparse FILE`. For a file that is only in the cloud, `git rm FILE` is enough. The text is the one that Git LFS uses, so a project that used Git LFS can be connected as it is, and its files go to Eng Academi in all the versions that are on this computer.

## Large projects and bad connections

A push above 24 MB goes up in parts, several at a time, and so do large files. When the connection drops or the computer restarts, `trunk push` goes on where it stopped. So does an interrupted clone or pull when you start it again.

When the service is busy or out of reach, Trunk tries again for two minutes. `TRUNK_WAIT` sets another number of seconds, up to 300, for unattended use.

Proxies come from `HTTPS_PROXY`, `ALL_PROXY` and `NO_PROXY`, the system settings on Windows, or Git's `http.proxy`. If your network inspects traffic, set `SSL_CERT_FILE` to the certificate your administrator gives you. `trunk doctor` checks Git, your session, the clock, the network and the project, and says what to do.

## At the terminal

`trunk help COMMAND` has an example of each command. `trunk help completions` says how bash, zsh, fish and PowerShell complete commands, branches and changed files. Colour appears on terminals only, and `NO_COLOR=1` turns it off.

`trunk update --check` asks the website for a newer version. At a terminal, Trunk also mentions one by itself, at most once a day after a command that used the network. That question carries nothing about you or your computer, and scripts never ask it.

## For scripts

Add `--json` to a command for its answer as data. A failure prints `{"error": {"kind", "message", "code", "files"}}`.

| Exit code | Meaning |
| --- | --- |
| 0 | Done |
| 1 | Failed |
| 2 | The command was written wrong |
| 3 | Sign in first |
| 4 | A conflict, local changes in the way, or somebody pushed first |
| 5 | Offline, or the service or another Trunk command is busy |

## The service

The protocol, the limits and the way the service stores projects are in the website's `docs/trunk/ARCHITECTURE.md`. A server from before Trunk 1.0 still works through the installed Git.

Released builds only talk to Eng Academi. For development, build with `--features development-api` and set `TRUNK_API_URL` to a loopback address such as `http://127.0.0.1:8000`. That build also reads `TRUNK_CREDENTIAL_FILE`, so that tests never touch your keyring, and it opens no browser.
