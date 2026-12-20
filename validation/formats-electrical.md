# Electrical workspace file coverage

Website source reference `engacademi/engacademi_web@e390874ef6c7e52fb87c7860b51f39c2a9bcdeec`. Paths below are relative to `_front/engacademy-fe`. On baseline `a7fc414`, EASIM had a dedicated schematic preview and ordinary UTF-8 files had a 100-line excerpt. Binary formats had an object summary. Before changing format detection, require independently specified structural fields from uploaded/exported website files, including an added/changed/deleted field in representative electrical, PCB and firmware revisions. Preserve the working EASIM capacitor control, byte-for-byte retrieval, source-only HDL, explicit unsupported-format reporting, and the 8 MiB GUI cutoff. Record latency for successful inspection separately from the number of correctly identified files. Do not execute imported code or follow external references.

## Website entry points and revision views

The import list lives in [industry-files.ts](https://github.com/engacademi/engacademi_web/blob/e390874ef6c7e52fb87c7860b51f39c2a9bcdeec/_front/engacademy-fe/lib/simulation/industry-files.ts). The rows below identify additional readers, writers and their relevant desktop views. `components/` in the table denotes `app/components/simulation/`.

| Website space or artifact | Website reader or writer | Trunk revision comparison |
| --- | --- | --- |
| Analog schematic, digital schematic | `components/DigitalCanvasWorkspace.tsx`, `components/SpaceWorkspace.tsx` | Existing native EASIM circuit comparison. A standalone `engacademi.logic` version 2 checkpoint also opens its actual nodes and wires with focus, pan/zoom and overlay. |
| SPICE deck, LTspice drawing or model | `lib/simulation/industry-files.ts` | `.cir .sp .spc .net .sub` and identified model `.lib .inc .mod` show instance/statement text by subcircuit, with continuations. LTspice `.asc .asy` show drawing, pin and attribute records. LTspice `.raw` shows declared variables and plot metadata when its header is recognizable. |
| FPGA sources and constraints | `components/SpaceWorkspace.tsx`, `lib/simulation/industry-files.ts` | Verilog/SystemVerilog and VHDL, including generated `.vo .vho`, show named module/entity/package declarations when present and source excerpts. `.sdf .sdo .sdc .qsf .qpf .qip .do .tcl .f` expose source text. |
| Recorded waveforms | `lib/community/saved-waveform.ts`, `lib/simulation/industry-files.ts` | `.vcd` resolves hierarchical declarations, changes, aliases and vector values. Scalar timeline lanes retain the recorded ticks, declared timescale and all four logic states. The `.eawave.json` reader recognizes `engacademi.waveform.v1`, reads its digital capture and shows branch, source run, design and source revision when provided. |
| Memory, MCU and firmware | `components/DigitalRunConditions.tsx`, `components/MCUFirmwareEditor.tsx`, `lib/simulation/mcu-firmware-profiles.json` | `.mif .coe .mem` and text `.hex` preserve source and declared memory settings. Intel HEX records verify lengths, address bases and checksums. ELF exposes class, byte order, machine, entry address and table counts. UF2 exposes validated block numbers, addresses, lengths and optional target family. `.bin` is opaque. Firmware/source snapshots can be retrieved intact. |
| PCB project, schematic, footprint and symbols | `lib/simulation/space/pcb-project-files.ts`, `components/KiCadInterchange.tsx`, `components/NativeProjectEditor.tsx`, `components/FootprintDraftCanvas.tsx` | Standalone `.kicad_pcb` and native board source inside `.eapcb.json` share a layout and stable property tree. KiCad `.kicad_sch .kicad_mod .kicad_sym .kicad_dru` expose keyed structure. `.kicad_pro` exposes project settings. Wrapped rules and settings remain attached. Legacy board JSON exposes its stored project fields. |
| Manufacturing | `components/NativePCBManufacturing.tsx`, `lib/simulation/space/gerber-archive.ts` | Gerber `.gbr .ger .gerber .gtl .gbl .gts .gbs .gto .gbo .gtp .gbp .gko .gmN .gN` shows units, aperture definitions, file attributes and bounded commands. Excellon `.drl .xln .xnc` shows declared units, tool definitions and drill commands. The manufacturing-manifest JSON exposes its fields. |
| System/control, signals and state machines | `components/SpaceWorkspace.tsx`, `components/SystemsModelLibrary.tsx`, `components/SignalWorkbench.tsx`, `components/SequentialDesigner.tsx` | SpaceDesign v2 properties, `ea.sequential-graph.v1` and `ea.shared-model.v1` are compared by ID/name where available. Signal `.csv .tsv` use the paired sheets/chart. Text signals use the text view. |

Legacy WLF/FST waveforms, proprietary binary project/library formats, external CAD models, documentation, packaging and generic source use the other registered desktop adapters or file-level comparison/export. An ELF or UF2 firmware body can change with identical displayed headers. The desktop continues to report a changed revision in that case. SPICE models, simulator libraries, embedded scripts and board references are data during inspection.

### Board and waveform limits

The board viewport displays front copper centerlines, front-visible through vias, the perimeter of rectangular, round, oval and rounded-rectangle pads, and straight, rectangular or circular Edge.Cuts features. KiCad positions and dimensions are in millimeters. Footprint rotation transforms each pad center. The pad's stored board angle orients its perimeter. The viewport can show 1,024 objects. Back/internal copper, routed arcs, zones and unsupported edge/pad shapes remain available in the property tree or original source. The property view counts skipped modeled features. Artwork, layer labels, drill bores and assemblies are outside the drawing. Native UUIDs or timestamps supply feature identities, followed by reference/pad numbers and scoped ordinal fallbacks where needed.

KiCad inspection caps nesting at 80, syntax tokens at 240,000 and populated fields at 2,048. Other engineering JSON previews cap at 1,024 scalar fields. VCD inspection accepts up to 2,048 declarations, records up to 512 signal metadata fields and 1,024 displayed named values, and draws up to 8 scalar lanes with 4,096 real samples each. Metadata can retain a 128-bit final tick. Timeline points require a 64-bit tick. Vector values are displayed as recorded text. The website can store a 16 MiB saved waveform. The desktop's standard per-revision preview limit is 8 MiB.

## Reproduction and controls

From the Trunk checkout, run the following with the pinned website checkout in `../source` or supply `TRUNK_WEBSITE_SOURCE`.

```powershell
cargo test --release --locked --features desktop,development-api --bin trunk-gui formats_electrical -- --include-ignored --nocapture
cargo clippy --locked --all-features --all-targets -- -D warnings
```

Ten tests passed on Windows x64, including inspected copies of these five website specimens:

| File in the website repository | Independent expected reading |
| --- | --- |
| `_front/engacademy-fe/tests/fixtures/pcbjam-rlc.kicad_pcb` | 8 visible pads and 4 edges |
| `_front/engacademy-fe/tests/fixtures/pcb-block-0805.kicad_mod` | Version 20260206 |
| `_front/engacademy-fe/tests/fixtures/native-opamp.kicad_sym` | Version 20231120 |
| `backend/tests/fixtures/native-canvas-rc.kicad_sch` | Identified resistor value 12k |
| `backend/app/data/leaf_rtl/bus_mux.sv` | Module bus_mux |

Additional fixtures cover UUID-preserving board movement, pad and via dimensions, copper-layer filtering, orphan pad coordinates, duplicate anonymous objects, caps, saved-run provenance, unknown/high-impedance transitions, alias mapping, changing vector readings, malformed files, firmware byte order, damaged firmware, text/binary signature guards and raw-header detection. A 90° fixture transforms the pad's local (2, 1) to (11, 18) on the board and rotates a 4 × 2 mm perimeter to bounds (10, 16)–(12, 20). A changed revision tests two independently expected property rows.

The first structural fixture run exposed a lost Gerber aperture following a newline between consecutive extended commands. Retesting the original and fresh variants after trimming delimiters recovered the expected D10 aperture. The first strict-lint run after PCB integration requested typed chunks in three pre-existing new parser loops. All three changes passed strict lint.

Five alternated release trials of 600 successful tiny-file calls compare the baseline excerpt path reproduced verbatim from `a7fc414` to extraction of the independently asserted PCB field or VCD value. The intended improvement is in correctly extracting named fields and drawable features. The baseline excerpt contains text and produces zero such fields. After the PCB layout was attached, PCB excerpt times were 315, 287, 298, 295 and 316 ns/call. PCB semantic inspection took 10,095, 7,749, 7,811, 7,758 and 7,846 ns/call. VCD excerpt times were 1,391, 1,354, 1,360, 1,362 and 1,360 ns/call, while VCD inspection took 8,148, 7,932, 7,949, 8,038 and 7,913 ns/call. These in-process measurements exclude Git I/O and rendering. The tests exercise disclosure at object, declaration, lane and sample limits. No peak-memory or throughput claim follows from these measurements.
