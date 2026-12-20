# Native interactive comparison

## Registered overlap check

Baseline `9da9ef0` had static PNG review. During development the first interactive renderer sorted each triangle by the mean depth of its vertices and painted back to front. The initial flange capture showed rear screw faces over the front plate. The comparison below isolates that ordering rule against the current per-pixel depth buffer. Both methods use the same triangle raster and color mapping. For the baseline, depth is constant across each painted face after sorting. Neither version changes Git operations.

Before running the comparison, the acceptance condition was zero incorrect interior pixels for both triangle orders across two planar controls and three crossing-surface variations. Choose 96 × 96 pixels, sample each pixel at its center, compare against an independently evaluated analytic pair of depth planes, and omit only pixels outside the triangles and analytically tied pixels. Primary metric is misclassified pixels per completed frame. Record elapsed wall time for draws separately from correctness, include 20 frames per case and retain first outcomes and retries. The check measures software rendering of two triangles without host window, GPU upload or network access.

Run `cargo test --release --locked --features desktop --bin trunk-gui -- overlap_comparison --nocapture`. The ordinary test suite also verifies per-vertex projection, depth, orbit/pan/zoom inputs, both STL encodings, and object identity across added, removed and edited objects.

## Results on Windows x64

Both implementations completed every draw. Each test order compared 4,560 independently classified interior pixels. For each of the three runs, the nearest-depth renderer made zero errors across all ten inputs. The face-average baseline made 9,998 errors across the same ten inputs. The baseline passed all four planar controls. The three fresh crossing cases produced 1,953, 2,162 and 884 wrong pixels per input order. Reversing submission order produced identical outcomes. These figures compare visibility correctness of two intersecting opaque surfaces.

For cases returning correct images, the sorted rule’s median batch time per frame was 19.83 µs (18.75–24.65 µs, planar controls only). The depth rule’s median was 19.38 µs (18.70–27.90 µs, all ten inputs). Each recorded time is a 20-frame batch divided by 20. Different success sets and CPU noise preclude a speed comparison. The harness allocates 73,728 bytes of output and depth arrays per 96 × 96 draw setup for either method. GPU upload, cache behavior and full GUI latency are outside this measurement. All 60 rows, including first outcomes and failed baseline classifications, are in [overlap-results.csv](overlap-results.csv). All assertions passed on the first evidence run and two independent reruns.

## Data and rendering controls

The packaged sample opens seven named OBJ groups from each commit and identifies the changed bore. The circuit sample reads C1 as 1u and 2.2u from the saved website documents. Gesture tests replay real egui pointer events to orbit the mesh, pan both types of design and zoom on a wheel event. A Windows framebuffer test opens the sample, toggles Overlay and focuses the difference by clicking its row, then independently verifies a reviewed merge with Git. [Geometry](native-compare.png) · [Bore overlay](native-overlay.png) · [Circuit view](native-circuits.png) · [Selected capacitor](native-schematic.png)

Each revision reader limits a blob to 8 MiB, a mesh to 32,000 triangles and a circuit to 2,048 nodes and wires. The viewport caches rasterized depth-tested surfaces by camera transform. Each color and depth array is at most 780 × 530 pixels (1,653,600 bytes each). A projected triangle bounding-box calculation reduces sampling resolution as needed to keep the per-viewport candidate-pixel budget below six million, including rounding and thin triangles. Outlines and circuit symbols are drawn in screen space. Tests cover the cap for 32,000 coincident large triangles and 32,000 subpixel slivers. Backend Git operations use the same storage and merge implementation as before.
