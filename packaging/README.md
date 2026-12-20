# Trunk for Windows

Extract the ZIP. Install Git for Windows with Git on PATH. The x64 desktop application uses the Microsoft Visual C++ runtime and an OpenGL-capable graphics driver. This preview ZIP is unsigned. [Git for Windows](https://git-scm.com/install/windows/) · [Visual C++ runtime](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist)

## Desktop

Launch **trunk-gui.exe** and sign in to Eng Academi. My projects shows the projects linked to your website account. Choose **Open sample project** to orbit a flange, compare a circuit, and focus a change in Overlay. Use **Branches** to explore project history and select a source for comparison. Choose a difference to inspect the change and click blank canvas space to restore your previous view. Select a CSV or TSV result for paired worksheets and configurable plots. The digital timing sample opens as paired VCD waveforms. **Save revision…** exports the selected file for its original tool. The terminal command `trunk formats` lists the website catalog. The account menu sits at the bottom left. Select a branch and a changed file to read the committed artifacts from both revisions. The Windows app and terminal share the saved account through Windows Credential Manager. Git author identity belongs to each working copy.

## Terminal

From PowerShell in the extracted folder, run the installer below. It copies both programs into a versioned folder under your Windows profile, adds it to your user PATH and creates the **Eng Academi Trunk** Start menu shortcut. An earlier running version can stay open during installation. Open a fresh terminal to use `trunk`. If another program already owns that command, you can invoke this client with its full path.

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

Use `python packaging/mockups.py OUTPUT_FOLDER` to export all desktop flows, the website proposal and the review ZIP. The package builder creates a two-branch comparison project in `examples/Mounting flange 0.5`. Run `python packaging/demo.py NEW_FOLDER` to reproduce it independently. [Workspace organization](layout.md)
