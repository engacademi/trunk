# Desktop workspace review

The original 1,240 × 720 workspace placed the merge action below the preview's variable content. The canvas hover hint covered the difference heading, the tool buttons touched the branch labels, and blank clicks left the camera focused. On Windows the decorated inner surfaces still occupied a rectangular native window.

| Space | Change | Replay |
| --- | --- | --- |
| Native frame | A 12-point window radius follows Windows DPI. A restored window uses an OS clipping and input region. Maximizing removes the region and restoring reapplies it. | The narrow-window test reads the HWND region, checks a corner and an interior point, then maximizes and restores. Built-in title-bar drag, double click and custom edge resizing remain available. |
| Project rail | Three page controls, named icon navigation when narrow, clipped file paths with full-path hints, separate account/settings actions. File counts belong to the comparison page. | Use the minimum 720 × 520 window or a 1,240 × 720 laptop window. Compare, Changes and Branches remain reachable. |
| Branch toolbar | Target and source have separate labels, branch direction and a bounded selector. Branch names, swatches and revision IDs have separate positions and truncation. | Open the packaged project and change the source. |
| Preview | Translucent panels, visible section rules, light canvases, separate zoom and fit controls. The branch legend and toolbar have their own padding. | Orbit the solids, pan the circuit and zoom in either view. The gesture hint no longer covers the difference list. |
| Differences | Selecting a row moves the camera. A primary click on canvas, panel or workspace background clears focus and restores the previous framing. Model hits and drags keep selection. Overlay stays selected. | Gesture tests replay both scene types and display modes, including shape clicks, background clicks and drags. |
| Merge | The review control has a dedicated 40-point footer with a separator. The content above it scrolls independently. | The native harness asserts the differences heading and review action are inside the viewport and do not overlap at both sizes, then completes the sample merge. |

Run `python validation/capture_windows.py --workspace-only` from an active Windows desktop. The six native frame captures use an isolated account fixture and two real Git revisions. The PNGs contain the rendered client area. The Win32 assertions verify the outer silhouette independently. [Laptop](native-compare.png) · [Minimum window](native-compare-narrow.png) · [Overlay](native-overlay.png) · [Circuit](native-circuits.png)

## Large difference lists

The original list walked every difference while a VCS comparison session was open. We registered 1, 32 and 10,000 rows, an 82-point viewport and three completed release frames per case before replacing full traversal. A successful change had to reduce the large catalog's frame latency, keep row order and retain clicks, focus and access to expanded values. The existing one-row flange and gestures were controls. Initial full-list times were 61/30/28 µs, 93/58/57 µs and 15,140/11,413/14,583 µs respectively.

The repeatable `measure_large_diff_list` test compares both traversals against identical row content and a warmed native egui context. A preliminary one-row comparison recorded 27–67 µs with full traversal and 48–55 µs with viewport virtualization. Catalogs with one or two display rows now keep the original direct path. The final paired results were as follows.

| Rows | Full traversal, µs | Visible range, µs |
| ---: | --- | --- |
| 1 | 74, 53, 32 | 53, 31, 29 |
| 32 | 124, 70, 99 | 57, 35, 34 |
| 10,000 | 12,825, 11,270, 11,096 | 44, 33, 32 |

All frames completed. The check includes paint-list construction and excludes GPU presentation and repository loading. Replay with `cargo test --release --features desktop,development-api --bin trunk-gui measure_large_diff_list -- --ignored --nocapture`. The ordinary gesture tests check all 10,000 row mappings with the first, fourth or last selection expanded and with all rows collapsed.
