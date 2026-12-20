# Native desktop client

The Windows executable starts with Eng Academi sign-in. After signing in, choose a project folder, initialize a new folder or select **Open sample project** in the extracted Windows package. The sample opens the included two-branch Mounting flange repository through the same reader as your own projects. You can also pass a project directory to `trunk-gui` when opening it from a terminal.

The sidebar lists changed designs and results between the checked-out branch and the selected source. Pick a file to compare its committed revisions on light canvases. Pull and Push apply to the checked-out branch. Review merge shows both revisions before changing the working copy. The Project menu opens working changes, branch settings, simulator execution, history and account sign-out.

`theme.rs` supplies the branded title bar, colors and Podkova typography. `preview.rs` reads bounded revision data and renders supported images, text and traces. `session.rs` manages verified account sessions. The release-profile Windows renderer test captures sign-in and a populated comparison. [Interface validation](../../../validation/interfaces.md)
