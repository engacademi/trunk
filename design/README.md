# Trunk interface proposals

## Workflow library

Browse the [full flow catalog](USER_FLOWS.md) or open its [interactive Windows desktop mockups](flows/index.html). Each entry has a direct screen link, an executable or proposed terminal equivalent, and a support label.

## Windows desktop application

Open the [interactive Windows desktop concept](desktop/index.html) or view the [design comparison](desktop/compare.png), [simulation results](desktop/results.png) and [merge confirmation](desktop/merge.png). The specimen project shows a change to a machined flange and its load response. These are proposed screens shown in desktop context. The [desktop design notes](desktop/README.md) describe the sample data and portable assets.

## Website project workspace

Open [the interactive mockup](mockup.html) in a browser. The three review states are [schematic](design.png), [saved result](results.png) and [merge confirmation](merge.png). Everything runs locally with specimen data. Pull, Push and Merge open action descriptions. Change branches reverses the comparison and updates the diagrams, result and merge destination. The mockup makes no project or filesystem writes.

## What the current workspace does

Reviewed Eng Academi website revision `b86174e928be160562605947bf471421bb610b26` from source and its committed browser captures. Production and authenticated account state were outside this review.

| Current surface | Observed behavior | Proposed placement |
| --- | --- | --- |
| Project workspace | Build navigation includes Files, Code, and Toolbox & Simulations. Code addresses the linked GitHub repository. | Add a project-wide Version control entry for simulation assets and link to it from each simulator. |
| Electrical simulator | Version control opens Simulation History, Simulation Branch, Pull Requests, Visual Review or Semantic Review. The pull-request dock already compares target and source schematics. | Move branch identity, changed files and comparison into one project view. Keep the side-by-side schematic. |
| Saved results | Visual Review can compare immutable saved graphs by branch and worksheet, overlay compatible axes and export data. Saved graphs have a branch association independent of merge history. | Keep units, series identity and revisions visible. Only package result files explicitly included in the local commit. |
| Mechanical CAD | Visual review supports linked 2D and 3D views. CAD review can apply an approved checkpoint. | Keep linked cameras for a supported model. For unsupported binaries show both filenames, revisions, sizes and download actions. |

[Project shell](https://github.com/engacademi/engacademi_web/blob/b86174e928be160562605947bf471421bb610b26/_front/engacademy-fe/app/components/community/ProjectWorkspace.tsx) · [Electrical toolbar](https://github.com/engacademi/engacademi_web/blob/b86174e928be160562605947bf471421bb610b26/_front/engacademy-fe/app/components/simulation/SimulationCanvas.tsx) · [Pull request capture](https://github.com/engacademi/engacademi_web/blob/b86174e928be160562605947bf471421bb610b26/docs/simulation/version-control-workflow/pull-request-visual.png) · [Saved graph capture](https://github.com/engacademi/engacademi_web/blob/b86174e928be160562605947bf471421bb610b26/docs/simulation/version-control-workflow/saved-graph-comparison.png) · [Graph and history workflow](https://github.com/engacademi/engacademi_web/blob/b86174e928be160562605947bf471421bb610b26/docs/simulation/version-control-workflow.md) · [CAD checkpoint workflow](https://github.com/engacademi/engacademi_web/blob/b86174e928be160562605947bf471421bb610b26/docs/mechanical-tools/cad-version-control.md)

## Read the proposal

The local branch beside Pull and Push identifies the checkout those actions would affect. The web UI would need the user's linked desktop client for these actions. The branch bar below has a separate purpose. It fixes the source and target commits being reviewed. Left and right consistently mean target and source. Pull downloads commits to the checkout. A pull request opens a review of changes proposed for a project branch.

In the example, C1 changes from 10 nF to 22 nF and R1 remains 10 kΩ. The illustrated AC data comes from the ideal single-pole response. Its cutoff falls from 1.59 kHz to 723 Hz. The shared log-frequency axis and solid/dashed traces allow comparison without identifying colors. A real client should label solver and input provenance, compare only compatible axes and units, and offer the raw files when the results cannot be overlaid.

The merge action names its destination and shows the revisions the user inspected. If either head moves, reload the comparison and require review. If the inputs conflict, preserve both snapshots and expose the existing resolution workflow. For a viewer, surface their read-only role at the action. A browser without a linked checkout should offer the CLI command for local sync.

## Edit and capture

The HTML holds the page structure, the CSS controls layout and the JavaScript draws both circuit revisions and computes the example frequency responses. All assets are local. The editable source opens without a build or package install.

To reproduce the supplied PNGs in Chromium, set a 1320 × 820 viewport at device scale 1, open `mockup.html#design`, `mockup.html#results` or `mockup.html#merge`, and capture the viewport. The layout also stacks at narrow widths. The design proposal uses HTML and canvas and ships independently of the Rust client.

## Relationship to the desktop client

The running Rust GUI uses the checked-out local branch as its merge target. It lists changed files and renders revision-specific text, PNG/JPEG previews or binary metadata. To merge into main locally, first switch the checkout to main. The proposed website view illustrates choosing a project merge target independently of the branch attached to a future desktop connection. The desktop plots two-column numeric CSV traces side by side, using shared linear ranges when the axis headers match. The schematic renderer, log-frequency overlay and web-to-desktop sync controls in the proposal extend those capabilities. Compare the desktop [preview reader](../src/bin/desktop/preview.rs) with the [existing native simulator review](https://github.com/engacademi/engacademi_web/blob/b86174e928be160562605947bf471421bb610b26/docs/simulation/version-control-workflow.md).

## Eng Academi visual system

The mockup uses the website's green lightbulb icon and literal header wordmark **ENG ACADEMi**, including the lowercase final i. Podkova sets all visible text, including paths, revision identifiers and plot labels. The logo and licensed font are bundled in [brand assets](../assets/brand/). The PNGs can be shared individually. [Website header](https://github.com/engacademi/engacademi_web/blob/b86174e928be160562605947bf471421bb610b26/_front/engacademy-fe/app/components/ExploreHeader.tsx) · [Local font files and licenses](https://github.com/engacademi/engacademi_web/blob/b86174e928be160562605947bf471421bb610b26/_front/engacademy-fe/public/font-store/README.md)

The cream project canvas carries the site's green decorative gradient. Translucent panels blur the background by 24 px. A white edge and diffuse shadow separate each glass panel from the canvas. Primary actions use green `#176B47`, headings use `#17331F`, and the wordmark uses `#10260F`. Light plotting areas use contrasting green and purple traces against a pale dotted grid. [Project surfaces](https://github.com/engacademi/engacademi_web/blob/b86174e928be160562605947bf471421bb610b26/_front/engacademy-fe/app/components/community/Projects.module.css) · [Decorative theme](https://github.com/engacademi/engacademi_web/blob/b86174e928be160562605947bf471421bb610b26/_front/engacademy-fe/app/decorative-theme.css)
