# Mechanical mesh comparisons

The Windows client reads both committed OBJ or STL revisions. Each changed measurement gets a selectable row under the side-by-side or overlay view. Selecting it frames the associated changed surface and highlights its outlines. Clicking the background restores the camera from before selection. [Flange](native-compare.png) · [Selected bore](native-overlay.png)

The Eng Academi website matches native CAD checkpoint items, exposes body bounds and available volume, and groups changed STL facets for review. Trunk's OBJ reader preserves object/group names. STL supplies one triangle surface per file. Both desktop readers use mesh measurements in this comparison. [Website implementation](https://github.com/engacademi/engacademi_web/blob/e390874ef6c7e52fb87c7860b51f39c2a9bcdeec/_front/engacademy-fe/app/components/mechanical/cadReviewDiff.ts)

| Measurement | Evidence used |
| --- | --- |
| Bore or circular diameter | A triangulated wall must contain repeated parallel axial edges plus a single closed ring of at least twelve distinct connected vertices. The fit checks radial error, angular gaps, winding and a full revolution. The packaged bore measures 26 and 38 mm. Elliptical sections and ambiguous wall candidates fall back to other measurements. A recognized circular wall in a named bore group receives the bore label. |
| X, Y and Z span | Object minimum and maximum on each model axis. These are world-axis extents. A rotated part can change all three. |
| X, Y and Z bounds center | Midpoint of the object's extents. Both rigid motion and an asymmetric edit can move this point. |
| Mesh surface area | Sum of triangle areas when diameter, span and center do not explain a changed mesh. An equal-area edit with different facets can still produce a tessellation change. |
| Added and removed | An object or group is present in only one revision. |

The diameter check considers up to four frequent edge directions on changed triangles and rejects ambiguous rings. It cannot recover arbitrary CAD features from unstructured STL tessellation. Identical faces compare independently of vertex ordering. A changed diagonal in a planar patch with the same boundary segments and covered area is ignored. Splitting its boundary into new segments can still produce a tessellation change.

OBJ unit comments accept common explicit declarations such as `# units: mm` and the sample's comma-delimited `millimetres`. Conflicting or absent declarations and STL files use model units. A units-only edit appears as a separate change. No mesh dimensions are inferred from a filename.

## Registered comparison

Run `python validation/mechanical_probe.py` with Rust on PATH. It compiles baseline `a7fc414` and the local reader with the same optimized Rust toolchain, generates both revisions, and starts a fresh process for each of three trials. The probe times parsing plus the comparison. The independent fixtures specify expected dimensions in advance. Correct measurement classification is the primary metric. The existing identical-file and add/remove cases must stay correct. The 32,000-triangle-per-side limit case must complete in 750 ms below 192 MiB peak working set on Windows.

| Input | Baseline | Candidate |
| --- | --- | --- |
| Packaged mounting flange | Generic surface change | Bore diameter 26 → 38 mm, 3/3 |
| Same flange on both branches | Empty | Empty, 3/3 |
| 31-sided wall tilted 34° | Generic surface change | Diameter 4 → 6 model units, 3/3 |
| Elliptical wall | Generic surface change | Width change, no claimed diameter, 3/3 |
| 6-unit rigid translation | Generic surface change | Bounds center moves 6 units, 3/3 |
| Alternate diagonal on a flat rectangle | Generic surface change | Empty, 3/3 |
| Zero-area triangle enlarged | Generic surface change | Finite X and Y measurements, 3/3 |
| Identical mesh with changed unit declaration | Empty | mm → cm, 3/3 |
| Named part added and removed | Added and removed | Added and removed, 3/3 |
| 32,000 triangles translated 4 units | Generic surface change | Bounds center Z 0 → 4 model units, 3/3 |

The first flange-only baseline trials took 1.186–1.219 ms and produced a generic surface row. The first candidate trials took 1.477–1.508 ms and produced the diameter. The first expanded probe stopped during output verification because Python decoded the UTF-8 arrow with the Windows default code page. After explicitly decoding UTF-8, all ten cases completed in all three trials. A repeat on the integrated source measured 1.203–1.254 ms baseline and 1.479–1.628 ms candidate for the flange. At the mesh limit, baseline took 32.635–34.950 ms at 18.7 MiB. The candidate took 45.394–45.741 ms at 19.8 MiB. These timings exclude the GPU, Git fetch, screenshot and window startup. Mesh extraction runs in the existing background comparison job.
