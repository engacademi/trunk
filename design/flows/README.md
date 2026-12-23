# Trunk desktop workspaces

In Compare, **Pull** and **Push** each show a direction icon beside the action name. The same icons appear alongside the branch name when reviewing incoming or outgoing changes. The gallery checks both labels, icon spacing and click targets at widths of 390, 720 and 1,240 pixels.

[Open Your projects](index.html#open) or go directly to [3D geometry](index.html#geometry) or [circuit comparison](index.html#schematic). Five workspaces cover all [75 versioning intents](../USER_FLOWS.md). Select an action to use its inline controls. The account menu at the bottom left provides My projects, Open folder and Sign out. The preview account and website project records are local examples.

[Revision fixtures](../../examples/compare) contain the two OBJ meshes and EASIM circuits. The offline bundle embeds their bytes so this desktop preview opens from a file URL. The model canvas reads named groups and faces and uses per-pixel depth. The schematic reads node positions, device values, pin orientation and edges. Both use linked cameras, per-object differences and an outline overlay. The website RC specimen uses the same canvas with its own two small circuit revisions.

To refresh fixture bytes, run `node build-specimens.cjs` in this folder. To verify all legacy links, controls, pan/zoom/orbit, focus, overlay and the account menu, run `node capture.cjs` with Playwright installed. Set `TRUNK_PLAYWRIGHT` to an external Playwright module or `TRUNK_BROWSER_CHANNEL` to another installed Chromium channel if needed. `node capture.cjs OUTPUT_DIRECTORY --refresh-specimens` also exports desktop views plus six desktop and website specimen PNGs.

The CSV result viewer pairs revision sheets and plots on common axes. Change the axes or chart type from the toolbar. Click blank canvas space or press Escape to leave a focused difference. The sign-up link opens the Eng Academi registration page.

Open the [branch map](index.html#branch-manage) from Changes & history or the comparison source selector. Parent lines join revisions, and ref buttons identify local, fetched and checked-out branches. Use Tab or the arrow keys to select a node; **Compare with main** opens the selected example branch. The offline example includes a merge and two refs at the same tip.
