# Trunk for Windows

Extract the ZIP. Install Git for Windows with Git on PATH. The x64 desktop application uses the Microsoft Visual C++ runtime and an OpenGL-capable graphics driver. This preview ZIP is unsigned. [Git for Windows](https://git-scm.com/install/windows/) · [Visual C++ runtime](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist)

## Desktop

Launch **trunk-gui.exe** and sign in to Eng Academi. Choose **Open sample project** for a two-branch flange comparison, or open your own simulation folder. Select a branch and a changed file to read the committed artifacts from both revisions. The Windows app and terminal share the saved account through Windows Credential Manager. Git author identity belongs to each working copy.

## Terminal

From PowerShell in the extracted folder, run the installer below. It copies both programs under your Windows profile and adds the application directory to your user PATH. Open a fresh terminal to use `trunk`. If another program already owns that command, you can invoke this client with its full path.

```powershell
.\Install-Trunk.ps1
trunk --version
trunk auth login
trunk clone motor-study ".\Motor study"
trunk -C ".\Motor study" status
```

You can also run `.\trunk.exe` directly from the extracted folder. Git Bash, PowerShell and Command Prompt can all invoke the same installed executable. A new local project starts with `trunk init`. Use `trunk --help` for the command list. The included examples have their own solver and input instructions. The account must be reachable to verify access. Project sharing also requires the Trunk service on the website.

## Build and export

From a standalone Trunk checkout, install stable Rust, x64 MSVC build tools and Python 3.9 or newer. Build the standard production-feature binaries and a verified ZIP with its checksum.

```powershell
.\packaging\windows.ps1 -OutputDirectory ..\output
```

Use `python packaging/mockups.py OUTPUT_FOLDER` to export all desktop flows, the website proposal and the review ZIP. The package builder creates a two-branch comparison project in `examples/Mounting flange`. Run `python packaging/demo.py NEW_FOLDER` to reproduce it independently. [Workspace organization](layout.md)
