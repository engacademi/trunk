# Interactive comparison fixtures

`main/` and `wide-bore/` provide the actual source artifacts for the Windows sample. Each contains a metric Wavefront OBJ with named mesh groups and an Eng Academi EASIM circuit. The bore changes from 26 to 38 mm and capacitor C1 changes from 1 to 2.2 µF. The mesh uses the same coordinates for unchanged groups in both revisions.

Regenerate the watertight OBJ files with `python generate_mesh.py` using NumPy and mapbox-earcut 2.0.0. Their vertices use millimetres with Z up. This optional authoring step checks edge pairing and winding. Normal packaging uses the checked-in OBJs. The circuit derives from the Eng Academi website's `docs/simulation/examples/analog-rlc/series-rlc.easim.json`, and each file carries its corresponding design digest.

[Sample builder](../../packaging/demo.py)

Each branch also contains `plate.eacad.json`, a paired website CAD checkpoint. The fixtures use the website's `packDesign`, `encodeDrawing`, `drawingHash` and `parseCheckpoint` functions. The SolidCraft box uses a named width parameter and an explicit height expression. The embedded metric DXF has a line on layer Plate and a circle on layer Bore with stable entity handles. The width changes from 70 to 74 mm, the height from 6 to 8 mm and the bore diameter from 26 to 38 mm.

The VCD fixture uses a 1 ns timescale and a shared clock. The revised enable signal rises at tick 55 instead of tick 35. It exercises time-aligned logic waveforms independently of the analog filter.
