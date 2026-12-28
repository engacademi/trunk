# Viewer

`trunk-viewer` shows engineering files and what changed between two revisions of one. It takes bytes and a file name and draws with egui. It has no file, Git, network or operating system access, so the desktop application and the website can share it.

| Module | Contents |
| --- | --- |
| `view` | One file, or two versions of it beside each other, whatever kind it is, and what changed in words. Start here |
| `preview` | Chooses a reader from the file's name and contents, within 8 MiB |
| `scene`, `solid`, `metrology` | OBJ and STL surfaces, how they are drawn, and the dimensions that changed |
| `kicad_schematic`, `kicad_board`, `sexpr`, `art` | KiCad circuits and boards, drawn as KiCad shows them |
| `schematic`, `electrical` | Eng Academi circuits, and the names and units of their values |
| `cad`, `cad_drawing`, `cad_view` | CAD designs, DXF drawings and their steps and dimensions |
| `sheets`, `sheet_plot` | Tables and their curves |
| `waves` | Digital traces of both versions on one time axis |
| `text` | Text, line by line |
| `formats*` | Facts about Gerber, STEP, firmware, archives and other files |
| `canvas`, `table` | Two drawings or models with one camera, what changed marked in both, and the list of it |
| `theme`, `icons` | Typefaces, colors, buttons and icons, as on the website |

Where a part sits on a board is a difference that matters. In a circuit it is only how it is drawn, so it stands at the end of the list.

Run `cargo test --locked -p trunk-viewer`. The checks in [`validation`](../../validation/README.md) are part of that suite.
