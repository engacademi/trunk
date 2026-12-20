# Trunk desktop workspaces

[Open Your projects](index.html#open) or go directly to [3D geometry](index.html#geometry) or [circuit comparison](index.html#schematic). Five workspaces cover all [75 versioning intents](../USER_FLOWS.md). Select an action to use its inline controls. The account menu at the bottom left provides My projects, Open folder and Sign out. The preview account and website project records are local examples.

[Revision fixtures](../../examples/compare) contain the two OBJ meshes and EASIM circuits. The offline bundle embeds their bytes so this desktop preview opens from a file URL. The model canvas reads named groups and faces and uses per-pixel depth. The schematic reads node positions, device values, pin orientation and edges. Both use linked cameras, per-object differences and an outline overlay. The website RC specimen uses the same canvas with its own two small circuit revisions.

To refresh fixture bytes, run `node build-specimens.cjs` in this folder. To verify all legacy links, controls, pan/zoom/orbit, focus, overlay and the account menu, run `node capture.cjs` with Playwright installed. Set `TRUNK_PLAYWRIGHT` to an external Playwright module or `TRUNK_BROWSER_CHANNEL` to another installed Chromium channel if needed. `node capture.cjs OUTPUT_DIRECTORY --refresh-specimens` also exports desktop views plus six desktop and website specimen PNGs.
