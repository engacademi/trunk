# Website simulation file coverage in Trunk 0.5

The catalog records 311 combinations of workspace, filename pattern and website operation. Those combinations use 183 distinct patterns across 12 groups. Each row names the website source responsible for the format. The audit includes file pickers, generated outputs, project attachments and connected file providers. The reference website is main revision `b86174e928be160562605947bf471421bb610b26`. The HTTP transfer tests use the companion project-storage implementation at `e390874ef6c7e52fb87c7860b51f39c2a9bcdeec`. [Catalog](../research/website-formats.tsv) · [Source checker](website_formats.py)

| Simulation space or file family | What you can compare in Trunk |
| --- | --- |
| Analog, digital, FPGA and systems | Circuit components and wiring, netlists, HDL source, native logic diagrams, recorded digital transitions, waveform metadata and numeric traces. |
| PCB and microcontrollers | Supported front-copper KiCad pads, traces and board edges, board properties, fabrication files and firmware records. Board layout and Properties share the same comparison. |
| Mechanical | Interactive OBJ/STL geometry, supported CAD features and drawing dimensions, STEP entity records and analytic radii, solver inputs, saved results and manufacturing program values. |
| Materials and calculators | Study criteria and assignments, tagged mesh extents and counts, saved calculations, two revision worksheets and configurable charts for numeric results. |
| Shared uploads and provider files | Raster images, text and source, office and archive inventories, document and media headers, or binary metadata. The appropriate native editor can open the complete exported revision. |

Use `trunk formats` for the grouped catalog or `trunk formats filename` for the website operations and review for one name. The CLI also versions regular files outside the catalog. Every comparison offers **Save revision…** for each side that contains the selected file. For example, `trunk export-file main boards/controller.kicad_pcb --output recovered.kicad_pcb` writes a new file from the committed Git blob. Revision export streams the full file and preserves an existing destination. The desktop reads up to 8 MiB per ordinary preview. Full proprietary editing or simulation replay requires the corresponding application and any libraries it needs.

## Qualification

The HTTP check uses an isolated authenticated instance of the website's FastAPI project service and its real Git backend. It initializes a working copy from the CLI, commits 183 distinct catalog filenames and 10 authored files, pushes, clones into a fresh directory and compares each file against its original bytes. The authored set includes a site KiCad schematic and board, SystemVerilog, STEP, DXF, Materials CSV and Trunk's flange, native CAD, circuit and VCD. A second push and pull changes three designs, then exports their old revisions and verifies their contents independently. All 193 files and three historical exports passed. The largest-export regression separately covers a file above the UI preview limit, an existing destination and missing paths. These checks exercise repository transfer and revision recovery. Dedicated parser fixtures below exercise what the desktop can display.

| Independent checks | Evidence |
| --- | --- |
| File inspection and resource limits, including the baseline comparison and per-pattern routing | [Common formats](formats-common.md) |
| KiCad, schematics, traces, digital and firmware data | [Electrical formats](formats-electrical.md) · [Board](desktop-board.png) |
| Engineering units, solvers and Materials, including real website fixtures | [Engineering formats](formats-engineering.md) · [Fixture sources](engineering-fixtures/README.md) |
| Workspace controls, branch graphs, native geometry and paired sheets | [The walk through the app](../tests/app.rs) · [Native CAD](native-cad.md) · [Worksheets](sheets.md) |

From the client checkout, compare the catalog against a sibling website checkout and run the Windows HTTP regression with the site's Python test dependencies installed. The development API feature allows only the isolated test executable to use the loopback service.

```powershell
py -3.13 validation/website_formats.py --site ../source
cargo test --release --locked --workspace --all-features
cargo build --release --locked --features development-api --bin trunk
$env:TRUNK_TEST_BIN = (Resolve-Path target/release/trunk.exe).Path
$env:TRUNK_TEST_WEBSITE = (Resolve-Path ../source).Path
$env:PYTHONPATH = "$env:TRUNK_TEST_WEBSITE;$env:TRUNK_TEST_WEBSITE\tests\community"
py -3.13 -m pytest -q -s validation/format_transport.py
```

The first transfer run qualified 131 patterns and nine authored files. Extending the inventory to connected-provider patterns required generating valid Windows filenames for the `.env.*` fixture. The expanded run passed with the saved waveform and all 183 patterns. Parser checks also caught a Gerber delimiter issue and a misnamed STEP file losing its text preview. Both cases are regression controls.

When running the shipping-feature tests concurrently, copy the development CLI to a separate path before starting pytest. One combined run passed the format test and six service tests, then read the replacement shipping build during a collaborator clone. The shipping build correctly refused the test origin. With the development executable pinned, all eight HTTP tests passed. A separate concurrent local-workflow run encountered the same binary replacement while reading the reflog. The baseline probe now has its own Cargo target directory after a reused test executable attempted to read expired probe fixtures. The final Windows suite used sequential builds.


Small boards and circuits written out in [the drawing tests](../crates/viewer/src/kicad_checks.rs) check that a moved part and a wider track are differences, that a symbol moved on a sheet is not one, and that printed text keeps its lines and its side.
