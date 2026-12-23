# Trunk

Trunk versions an engineering design and its simulation results in one Git history. The Windows desktop client shows two branch revisions side by side. The Rust CLI works from PowerShell, Command Prompt and Unix shells. Both clients sign in to the same Eng Academi account and synchronize with the same website project.

## Open the Windows app

[Download the Windows x64 preview](preview/Trunk-0.5.1-windows-x64.zip) · [Verify the archive](preview/Trunk-0.5.1-windows-x64.zip.sha256)

Extract the x64 ZIP and launch **trunk-gui.exe**. After sign-in, My projects lists the website projects you own or collaborate on. Select **Sign up** to create an Eng Academi account. Choose a website project or **Open sample project**. If the server exposes only the website workspace, Trunk shows its files and simulation branches. The Eng Academi production site hosts project repositories for desktop and terminal sync. The account menu at the bottom left shows your username and provides project navigation and sign-out.

**Branches** shows the current branch, other local tips and fetched tips. Follow the parent connections or search by name, then select **Compare with current**. Linked projects also expose the website simulation branch graph, including recorded source branches and creators.

Choose a second branch. Select a committed OBJ or STL to rotate, pan and zoom the mesh, or select an Eng Academi EASIM schematic to pan and zoom the circuit. Click a difference to focus and highlight it. **Overlay** draws the original and changed outlines in one coordinate system. Click blank canvas space to leave the focused difference. CSV comparisons offer a worksheet for each revision and configurable charts. Two-column numeric results open as a line plot. Eng Academi CAD checkpoints also expose native feature fields and supported drawing dimensions. For native STEP or other CAD formats, commit a tessellated OBJ or STL export alongside the design. [Windows account menu](validation/native-account.png) · [Interactive overlay](validation/native-overlay.png) · [Circuit comparison](validation/native-schematic.png)

Use **Pull** to retrieve newer revisions, **Push** to share the current branch, or **Review merge** to inspect source and target before a merge. In the website project, open **Version control** and select the latest commit to see its parents and changed files. [Live production test](validation/live-project.md) · [Windows installation](packaging/README.md) · [User flows and interactive mockups](design/USER_FLOWS.md)

## Simulation file formats

Trunk keeps the exact committed bytes of every regular file. **Save revision…** in a comparison exports the selected branch’s file, including files above the desktop preview limit. Choose a new destination filename. Use the exported file with its original simulator or editor.

The desktop selects a review from the filename and file contents. Depending on the format, that can be a schematic, mesh, drawing, waveform, worksheet, property comparison, image, source excerpt or container header. The catalog distinguishes website import, export, project attachment and connected-provider routes. [Website format inventory](research/website-formats.tsv) · [Coverage and verification](validation/formats.md) · [PCB pad and trace comparison](validation/native-format-board.png) · [Digital waveform comparison](validation/native-format-vcd.png)

```sh
trunk formats
trunk formats board.kicad_pcb
trunk export-file main results/drive.vcd --output saved-drive.vcd
```

## Use the operating system terminal

After installing Git and Trunk on PATH, start in a directory that can hold a new working copy. Replace `motor-study` with a project slug you can access.

```sh
trunk auth login
trunk project list
trunk clone motor-study motor-study
cd motor-study
trunk identity "Ada Engineer" "ada@example.org"
trunk branch lower-cutoff
trunk checkout lower-cutoff
trunk run -- ngspice -b -r sweep.raw lowpass.cir
trunk status
trunk add -- lowpass.cir sweep.raw
trunk diff --staged
trunk commit --staged -m "Record the revised AC sweep"
trunk push
trunk diff main lower-cutoff
trunk switch main
trunk merge lower-cutoff
trunk push
```

Branch creation requires a first commit. The example assumes a baseline RC netlist and ngspice on PATH. To begin with your own files, open the project directory and run `trunk init`, `trunk identity`, `trunk commit -m "Baseline"`, and `trunk link motor-study`. Store tool caches and generated files to omit in `.gitignore`. Use appropriate merge attributes for CAD binaries. Independent engineering validation remains necessary after changing a model.

## Project service

The [Eng Academi website](https://github.com/engacademi/engacademi_web) owns memberships, quota, project branches and Git transport. In the project workspace, **Files → Trunk version control** lists pushed branches. Website-native solver snapshots and saved graphs can enter Trunk through their exported design and result files. [Sign-in and project sync](REMOTE.md) · [Terminal commands](src/README.md)

## Repository guide

| Directory | Contents |
| --- | --- |
| [src](src/README.md) | Shared Rust command dispatcher, authentication, local repository, remote transport and native desktop. |
| [assets](assets/README.md) | Eng Academi mark, Windows icon and Podkova font. |
| [tests](tests/README.md) | CLI and account regression checks. |
| [examples](examples/README.md) | Electrical analog, digital and mechanical input projects. |
| [design](design/README.md) | Desktop and web proposals with the complete workflow catalog. |
| [research](research/README.md) | Pinned Git source inventory and implementation analysis. |
| [packaging](packaging/README.md) | Build a portable Windows distribution, install CLI commands and export mockups. |
| [validation](validation/README.md) | Native screenshots, reproducible checks and historical performance results. |

## Build

Install stable Rust and Git. Windows uses the MSVC toolchain, macOS uses Xcode command-line tools, and Linux needs OpenSSL, D-Bus, windowing and OpenGL development libraries. CI defines the Linux build packages. Standard release builds use the Eng Academi production API. The explicit `development-api` feature enables a loopback identity service for integration tests. [CI workflow](.github/workflows/trunk.yml)

```sh
cargo build --locked --release --features desktop --bins
cargo test --locked --all-features
```
