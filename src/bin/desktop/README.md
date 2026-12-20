# Native desktop client

The Windows executable starts with Eng Academi sign-in. **My projects** lists the active account’s owned and collaborating website projects. Search by title or summary, page through results or select Archived. **Open** clones a new working copy or reopens that account’s existing copy with its pending edits. Open a local folder or choose **Open sample project** to compare the bundled flange revisions. You can also pass a project directory to `trunk-gui` when opening it from a terminal.

The sidebar lists changed designs and results between the checked-out branch and the selected source. Pick a file to compare its committed revisions on light canvases. Pull and Push apply to the checked-out branch. Review merge shows both revisions before changing the working copy. The bottom-left initials and verified username open the account menu, with My projects, Open folder and Sign out. Inside a working copy it also provides changes, history, branch and sync actions.

`theme.rs` supplies the branded title bar, colors and Podkova typography. `preview.rs` reads bounded revision data and renders supported images, text and traces. `session.rs` manages verified account sessions. The release-profile Windows renderer test captures sign-in and a populated comparison. [Interface validation](../../../validation/interfaces.md)


## Interactive review

Select a Wavefront OBJ (triangles or convex polygon faces), ASCII or binary STL, or Eng Academi v1 .easim.json schematic. The viewer reads model vertices, groups, components and wires from the two committed objects. Both views share a camera. Drag to orbit a mesh or pan a schematic. Right-drag, middle-drag or Shift-drag pans a mesh. Scroll to zoom around the pointer. **Fit** restores the full view.

Choose **Overlay** for the original surface with original and changed outlines in purple and green. Select a difference below either view to center and highlight that feature. Named OBJ groups supply stable part identities. STL has one surface, so comparison identifies changed triangles within it. Schematic component and wire IDs associate revisions and changed properties appear in the difference list. The viewer draws a connectivity schematic with orthogonal routing when the export omits explicit wire points. Separate unsupported native CAD/EDA formats can be versioned and exported to one of these preview formats. [Implementation and limits](../../../validation/native-canvas.md)

## Working-copy controls

On Windows, `python validation/capture_windows.py --history-only` tests the native Changes & history component with egui pointer and text events, a temporary Git repository and the isolated account fixture. The test clicks a full-ID history entry, stages one of two modified files, types a message and clicks Commit staged. Independent Git reads confirm the commit contents and the other file’s unstaged working bytes.

## Results and electrical changes

CSV comparisons offer paired revision sheets with changed-cell shading, editable plot axes and up to four Y series. Two-column numeric files open as line charts. [CSV controls and limits](../../../validation/sheets.md)

EASIM changes expose individual component parameters, reference designators, placement, rotation and wire endpoints. Select a row for its target/source values, centered object and highlight. [Electrical comparison fixtures](../../../validation/electrical.md)
