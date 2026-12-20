# Mechanical and Materials fixtures

- `block.step` is the website’s 350-entity Open CASCADE AP214 solid exchange file.
- `coupon-mesh.json` is the website’s tagged, millimetre-scale assembly mesh with 44 nodes, 60 tetrahedra and three face sets.
- `cooling.eamat.json` is the exact output of the website’s Materials `nativeText(newStudy(...), "main")`, with a fixed fixture design ID and a local catalog label.

The first two files come from [the website’s assembly evidence](https://github.com/engacademi/engacademi_web/tree/b86174e928be160562605947bf471421bb610b26/docs/materials-tools/assembly-evidence). The material writer and defaults come from [project.ts](https://github.com/engacademi/engacademi_web/blob/b86174e928be160562605947bf471421bb610b26/_front/engacademy-fe/lib/materials/project.ts) and [selection.ts](https://github.com/engacademi/engacademi_web/blob/b86174e928be160562605947bf471421bb610b26/_front/engacademy-fe/lib/materials/selection.ts).
