# Interactive comparison fixtures

`main/` and `wide-bore/` provide the actual source artifacts for the Windows sample. Each contains a metric Wavefront OBJ with named mesh groups and an Eng Academi EASIM circuit. The bore changes from 26 to 38 mm and capacitor C1 changes from 1 to 2.2 µF. The mesh uses the same coordinates for unchanged groups in both revisions.

Regenerate the watertight OBJ files with `python generate_mesh.py` using NumPy and mapbox-earcut 2.0.0. Their vertices use millimetres with Z up. This optional authoring step checks edge pairing and winding. Normal packaging uses the checked-in OBJs. The circuit derives from the Eng Academi website's `docs/simulation/examples/analog-rlc/series-rlc.easim.json`, and each file carries its corresponding design digest.

[Sample builder](../../packaging/demo.py)
