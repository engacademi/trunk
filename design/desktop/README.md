# Windows desktop proposal

Open [index.html](index.html). Choose flange.png, flange.step or load.csv in the left file list. Compare a local branch or its fetched remote-tracking ref with the currently checked-out main branch. Pull and Push act on main. Review merge names the source, target and both reviewed revisions.

The [design comparison](compare.png), [result comparison](results.png) and [merge review](merge.png) show a desktop concept in a Windows-style window. They are design mockups with specimen data. The existing native window is validated separately. The flange images are rendered from a parametric model. Result samples illustrate a linear load case, with maximum displacements of 0.12 mm and 0.17 mm at 2 kN. These values are design examples.

All text uses Podkova, including path labels and chart axes. The [brand assets](../../assets/brand/) contain the Eng Academi mark, font and license. The original flange renders live under [assets](assets/README.md). Preserve these relative paths when sharing the interactive source. The PNG exports have no runtime dependencies.

Capture a 1440 × 900 viewport at device scale 1. Visit `index.html#compare`, `#results`, or `#merge` from a fresh page, await `document.fonts.ready` and the flange image loads, then capture the full viewport.
