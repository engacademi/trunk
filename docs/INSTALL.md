# Install Trunk

Get it from [engacademi.org/trunk](https://www.engacademi.org/trunk#download). Every download has both programs: the app and the `trunk` command. They need nothing else. Git is only called for hooks, filters, signing and shelving, when a project uses them.

[Windows](#windows) · [Linux](#linux) · [Mac](#mac) · [Computer labs](#computer-labs) · [Check the download](#check-the-download) · [Update](#update) · [Remove](#remove)

## Windows

For Windows 10 and 11 on x64 computers.

1. Open `trunk-1.0.0-windows-x86_64-setup.exe`. Windows warns about it, because few people have downloaded it yet: [what it says and what to do](#what-windows-says).
2. Press **Install**. It needs no administrator rights and takes a few seconds.
3. Trunk opens. Sign in with your browser. Later you find it in the Start menu.

For the command, open a new terminal (PowerShell, Command Prompt or Git Bash) and type `trunk auth login`.

**Without installing.** Extract `trunk-1.0.0-windows-x86_64.zip` where you like, also on a USB stick, and open `trunk-gui.exe`. In a terminal in that folder the command is `.\trunk`.

The installer copies the programs to `%LOCALAPPDATA%\Programs\Eng Academi\Trunk`, puts that folder at the end of your PATH and makes a shortcut in the Start menu. It changes nothing else.

## Linux

For x86-64 computers with glibc 2.28 or newer: Debian 10, Ubuntu 20.04, Fedora 29, RHEL 8 and everything after them.

**Any distribution: AppImage.** Make it executable, then open it. It is the app. With a command after its name it is the command line.

```sh
chmod +x trunk-1.0.0-linux-x86_64.AppImage
./trunk-1.0.0-linux-x86_64.AppImage                 # the app
./trunk-1.0.0-linux-x86_64.AppImage auth login      # the command
mkdir -p ~/.local/bin && ln -s "$PWD/trunk-1.0.0-linux-x86_64.AppImage" ~/.local/bin/trunk    # to type only trunk
```

If it says that it cannot mount itself, the computer has no FUSE. Set `APPIMAGE_EXTRACT_AND_RUN=1`, or take the archive.

**Debian and Ubuntu.** The package puts Trunk in the menu and in every terminal, with completions for bash, zsh and fish:

```sh
sudo apt install ./trunk_1.0.0_amd64.deb
```

On a server without a screen, `sudo apt install --no-install-recommends ./trunk_1.0.0_amd64.deb` leaves out what only the app needs.

**Without administrator rights.** The archive has the same files. This puts them in your own folder:

```sh
tar -xzf trunk-1.0.0-linux-x86_64.tar.gz
cp -r trunk-1.0.0-linux-x86_64/bin trunk-1.0.0-linux-x86_64/share ~/.local/
```

Open a new terminal, or sign out and in once, so that your system finds `~/.local/bin`.

**Where your sign-in is kept.** In the keyring of your desktop (GNOME Keyring, KWallet or KeePassXC). On a computer without one, such as a server, it is a file that only your account can read, `~/.local/share/Eng Academi/Trunk/session.json`, and Trunk says so when you sign in.

## Mac

A Mac version is planned. Until then, projects work in the browser, and `cargo run --features desktop --bin trunk-gui` starts the app from the source.

## Computer labs

**You use a lab computer and are not its administrator.** The installer works without rights, for your account. If the computer forgets everything at night, keep the ZIP or the AppImage on a USB stick or your network drive and start it from there. Before you leave a computer that others use, sign out with `trunk auth logout`. You can also end the session of a computer on the website, in your account settings. If the lab does not let you start programs of your own, your projects work in the browser.

**Your network asks for a proxy.** Trunk uses the proxy of the Windows settings. Elsewhere it takes `HTTPS_PROXY`, or Git's `http.proxy`:

```sh
export HTTPS_PROXY=http://proxy.example.edu:3128
```

If the network inspects encrypted traffic, set `SSL_CERT_FILE` to the certificate your administrator gives you. `trunk doctor` checks the connection and says what is missing.

**You manage the lab.** Both ways need no answer from anybody, and the exit code is 0 when all is well:

```bat
trunk-1.0.0-windows-x86_64-setup.exe /S /AllUsers
"%ProgramFiles%\Eng Academi\Trunk\uninstall-trunk.exe" /S
```

`/AllUsers` installs to Program Files for everybody and needs an administrator. Without it, `/S` installs for the account that runs it. `/D=D:\Tools\Trunk` at the very end, without quotes, chooses another folder. For everybody, take one that only administrators can change. The Debian package does the same with `apt install`.

The first time a project with a 3D model arrives, Trunk gets a converter of about 50 MB for that person, unless they say `trunk formats engine never`. Trunk only opens HTTPS connections, on port 443: to `engacademiweb-production.up.railway.app`, `www.engacademi.org` and the storage that these name, and to `github.com` for the converter.

## Check the download

Every download has a SHA-256 checksum on [the download page](https://www.engacademi.org/trunk#download) and in `SHA256SUMS` on [the release](https://github.com/engacademi/trunk/releases). When yours is the same, the file arrived whole and nobody changed it on the way.

```powershell
Get-FileHash .\trunk-1.0.0-windows-x86_64-setup.exe      # Windows, in PowerShell
```

```sh
sha256sum trunk-1.0.0-linux-x86_64.AppImage              # Linux
```

### What Windows says

Trunk is not signed with a certificate yet, and Windows warns about every program that it has not seen on many computers.

- **The browser** may keep the download back as "not commonly downloaded". Open the list of downloads, choose the three dots beside the file, then **Keep** and **Keep anyway**.
- **"Windows protected your PC"** appears when you open it. Compare the checksum, choose **More info**, then **Run anyway**.
- **Smart App Control**, which is on in some new Windows 11 computers, blocks programs it does not know and offers no way around for a single one. Trunk cannot run there until it is signed. Your projects work in the browser.

Linux does not warn. An AppImage only has to be made executable.

## Update

`trunk update --check` asks whether there is a newer version, and Trunk mentions one by itself once a day at most. Get it from the same page and install it over the old one. Trunk may stay open meanwhile: what is open goes on with the version it has. Your settings, your sign-in and your projects stay.

## Remove

Your projects are ordinary folders and stay where they are. If you do not use the computer any more, sign out first with `trunk auth logout`.

| | |
| --- | --- |
| Windows, installed | Settings, Apps, Trunk, Uninstall. This also removes the 3D converter. |
| Windows, ZIP | Delete the folder. |
| Debian and Ubuntu | `sudo apt remove trunk` |
| AppImage | Delete the file, and the link in `~/.local/bin` if you made one. |
| Linux archive | Delete `trunk` and `trunk-gui` in `~/.local/bin`, and the files called `trunk` below `~/.local/share`. |

Trunk's own folders stay, with your settings: `%LOCALAPPDATA%\Eng Academi\Trunk` on Windows, `~/.local/share/Eng Academi/Trunk` and `~/.cache/Eng Academi/Trunk` on Linux. You can delete them. If there is a folder `Projects` in one, look into it first: it has copies of projects that an earlier Trunk put there.
