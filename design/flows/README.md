# Desktop workflow library

Open [index.html](index.html) in a browser. Search all flows or choose a category. Each screen has a terminal equivalent, a support label and a sample action. Actions update the current mockup using specimen data. The [bulleted flow inventory](../USER_FLOWS.md) deep-links to each screen.

The Windows shell comes from the [desktop comparison](../desktop/index.html). The library loads the bundled Eng Academi mark and Podkova font. Original specimen assets live in [desktop/assets](../desktop/assets/README.md). CAD, circuit, digital timing and results previews use light canvases. Keep the repository's `design/` and `assets/brand/` directories together when distributing editable HTML.

The [flow catalog](catalog.js) holds each scenario, command, input, success message and successor. [Atlas interactions](atlas.js) render the forms and gallery. [Figures](figures.js) draw schematic, timing and displacement comparisons. Editing the comparison HTML or JavaScript requires no build step.

## Verify and export

From this folder, use Node.js with Playwright installed and an available Edge browser. `TRUNK_PLAYWRIGHT` may name the absolute path of an existing Playwright module. `TRUNK_BROWSER_CHANNEL` selects another installed Chromium channel. To use Chrome, set it to `chrome`.

```powershell
node capture.cjs
node capture.cjs C:\Work\trunk-flow-pngs --refresh-specimens
```

The first command checks every flow and its primary action. The second additionally exports one full desktop PNG per flow and a library overview, and refreshes the six desktop and website comparison PNGs in `design/`. The Windows render uses a 1440 × 900 viewport at device scale 1. The web comparison uses 1320 × 820.
