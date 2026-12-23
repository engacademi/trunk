# Native Windows interface validation

The 0.3 sign-in and interactive comparison images come from the native Windows client, rendered at 1253 × 728 pixels in a Windows graphics session. The test uses the release profile, the production window constructor, the production account gate, ordinary Git revisions and eframe’s framebuffer capture. [Sign-in screen](native-welcome.png) · [Branch comparison](native-compare.png)

| Scenario | Observed result |
| --- | --- |
| Start signed out with a valid project directory passed on the command line | The client displays Eng Academi sign-in. The renderer test checks that project state, repository jobs and sample discovery remain empty before verification. |
| Start with a valid fixture bearer | The client presents it to the loopback account fixture at `/auth/me`. After verification, the project picker offers **Open sample project**. |
| Click **Open sample project** | The normal project-opening path reads the sample beside the executable. The file navigator shows four changed artifacts. The comparison selects the two committed OBJ surfaces for the 26 mm and 38 mm bores and renders both on light, interactive canvases with the branch names and real revision IDs. |
| Click **Overlay** and the **Bore** difference | Both outlines appear on the original solid and the camera focuses the changed region. [Bore overlay](native-overlay.png) |
| Select **filter.easim.json**, then **Overlay** and **C1** | The native viewer draws both committed schematics. Focusing C1 shows the value change from 1u to 2.2u. [Side by side](native-circuits.png) · [Focused overlay](native-schematic.png) |
| Click **Review merge**, then **Merge branches** | The native dialog opens and the client submits the reviewed source and target. The file differences clear. An independent `git merge-base --is-ancestor wide-bore main` check verifies the resulting history in the disposable repository. |

## Reproduce

On Windows with Git, Rust, Python 3 and a graphical session, run `python validation/capture_windows.py` from the repository. It builds the release-profile renderer test, rebuilds the packaged flange sample in a temporary directory, runs both account scenarios, and captures sign-in, mesh comparison, overlay and circuit views. The sample and fixture credential expire with the run. The fixture authenticates each bearer read. It uses the development-only loopback endpoint and exercises the same account-verification and project-opening code as the packaged application.

The screenshot test uses rendered button positions to send pointer events to the sample picker and merge dialog. The account service is a fixture. The demo geometry and analytic result CSV come from the Windows package’s sample builder. Production website sync, product mockups and renderer screenshots have separate verification paths. [Mockup catalog](../design/flows/README.md) · [Client transport validation](transport.md)

[Depth and gesture validation](native-canvas.md)
