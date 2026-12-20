# Native CAD field and drawing comparisons

Trunk reads the website's v1 and v2 `.eacad.json` checkpoints, paired `.eadesign.json` documents, SolidCraft JSON in `.sc` and `.solidcraft`, and ASCII DXF. A v1 checkpoint contains a base64 drawing. A v2 checkpoint contains a base64 paired design with an optional drawing and optional SolidCraft feature document. The reader verifies the drawing checksum with SHA-256 before using it.

The field table pairs model features by stable numeric ID, named parameters by name and DXF entities by handle. It compares stored values and expressions, including model settings. Clicking a field shows both source values. **Locate in drawing** focuses a supported entity on the synchronized, pannable drawing canvases. DXF lines, circles and arcs expose endpoints, centers, lengths, radii or diameters in the drawing's declared units. Model length expressions retain the exact spelling and units from the native document.

The native feature table reads stored design parameters. SolidCraft model regeneration, binary DWG and additional DXF entity types require the CAD editor. The drawing view identifies unsupported entities. Handleless geometry that changes appears as removed and added when its geometry identity changes. For undeclared drawing units the values are labeled “drawing units.” Input limits are 5 MiB per checkpoint, 3 MiB per embedded file, 2,048 features, 16,384 visited model fields and 1,000 displayed planar entities. Large embedded string values are represented by byte count and content digest.

## Verification

The two committed example checkpoints were generated with the website's CAD packing functions and accepted by its independent checkpoint parser. The Rust tests compare the width parameter, the box height, the line length and the bore diameter across these exports. Additional fixtures cover inch units, an unsupported entity, corrupted drawing checksums and duplicate feature identities. The first fixture assertion counted dimension rows as entities. The final test verifies both stable entity identities and their geometric bounds.

Run `cargo test --locked --all-features --bin trunk-gui cad::tests` and `py -3.13 validation/capture_windows.py --cad-only` on Windows. The captures open the shipped sample through the authenticated GUI, select its CAD checkpoint, click the bore diameter field and focus that entity in the drawing. An early test click exposed an overlapping row widget. Painting the columns inside a single named row control fixed selection and kept the comparison columns aligned.

[Feature and dimension changes](native-cad-fields.png) · [Drawing comparison](native-cad-drawing.png)
