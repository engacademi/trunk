# CSV comparison qualification

## Registered comparison

Baseline `a7fc414` exposed a headered two-column numeric trace or a text excerpt. The primary metric is the count of correctly represented CSV fixtures in the dual-sheet review, measured against independently specified headers, rows, values, plotted coordinates and default modes. Preserve the existing headered two-column result and compatible axes. Inputs cover CRLF, escaped quotes, multiline fields, sparse records, a missing revision, reordered columns, headerless numeric measurements and nonfinite readings. Require zero cell-value mismatches and no invented numeric measurements. Measure successful parser latency separately on a repeated 1,024-row two-column control and record bounds on file bytes, retained rows, columns, cells and plotted points. No storage or transport optimization is proposed.

## Observed results

The frozen trace reader produced the expected coordinate sequence and row count on 2 of 8 inputs. The paired-sheet reader produced the expected result on all 8. Both preserved the two original ascending numeric traces. The other six fixtures exercised headerless measurements, decreasing X, three columns, quoted multiline labels, nonfinite readings and a missing value. Additional tests covered byte-for-byte retained cell contents, independently reordered and duplicate headers, added files, different axes, multiple Y series, bounded previews and real egui pointer interaction with cells, charts and menus.

In five alternating release-profile trials, reading and constructing the successful 1,024-row chart took 27, 22, 22, 25 and 37 microseconds with the baseline. Constructing the complete sheet and its chart took 139, 125, 127, 132 and 126 microseconds. Each trial used 150 iterations. A final rerun after checking truncated cells and omitted rows yielded 31/146, 22/124, 21/126, 37/129 and 28/126 µs (baseline/candidate). Both yielded the final point (1023, 3069). These figures measure processing after the blob is available. Disk reads and painting are outside the timing.

The initial Windows capture exposed a clipped chart title and row count. The viewer now sizes each region using the actual control positions. In the final captures the branch bar, controls, plot labels, row counts and merge footer are visible. [Paired sheets](native-csv-sheets.png) · [Default plot](native-csv-chart.png)

Run `cargo test --locked --release --features desktop,development-api --bin trunk-gui sheets:: -- --include-ignored --nocapture` to reproduce the value, timing and control checks. On Windows run `python validation/capture_windows.py --csv-only` for native screenshot checks.

## Working limits

Each side reads one committed UTF-8 CSV blob up to 8 MiB. The viewer retains up to 16,385 records including an optional header, 128 columns and 262,144 cells. It counts the original dimensions and reports any truncation. Numeric pairs beyond the display cap count toward default-chart detection. A cell beyond the other revision’s preview cap is treated as unverified rather than marked changed. Grids compare rows in file order and match named columns by header and occurrence, or by column position for headerless data. **First row is header** overrides header detection. Clicking a cell reveals its address and a Copy action. Charts accept one X axis and up to four numeric Y series per revision, with a maximum of 4,096 data rows per series. Empty or nonfinite measurements leave gaps. Compatible axes share bounds.
