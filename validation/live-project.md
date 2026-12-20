# Production project verification

On 20 December 2026, the installed Windows Trunk 0.5.0 desktop app and OS terminal used separate working copies of private project 195. Both clients pulled, merged divergent branches and pushed. The website deployed revision `681577a577dd42f4d8d87cdcfe23418b7acf0077`. [Member Version Control tab](https://www.engacademi.org/community/projects/trunk-production-verification-2026-12-20-13ec6e36429b/workspace/version-control) · [Website release PR](https://github.com/engacademi/engacademi_web/pull/556) · [Trunk release PR](https://github.com/engacademi/trunk/pull/1)

| Client | Pushed merge on main | First parent (previous main) | Second parent (merged branch) | Website change from first parent |
| --- | --- | --- | --- | --- |
| Desktop | `1963fca2dc6f5dc6f35cace4f1060e26ccc89f61` | `388af65cea2b1ec1783e9844d630275934f0fec1` | `2ff328c471cc796148ef651522c0f8126c2fbdba` (desktop-geometry) | Modified `designs/plate.eacad.json` |
| Terminal | `76f118bd4780053839cb751e165429ffe0a49b46` | `1963fca2dc6f5dc6f35cace4f1060e26ccc89f61` | `27a875c57d62d7be6647d664ec3e63d4d8aa89a5` (terminal-sweep) | Added `results/frequency.csv` |

The desktop pulled the updated circuit on main, merged the plate revision using **Review merge**, and pushed. The terminal pulled that merge, merged the frequency sweep, and pushed. After each push a signed-in browser opened the project’s **Version control** tab and selected the main tip. The rendered subject, ordered parent IDs, file paths and modification statuses matched local Git. Branch and commit-detail requests returned HTTP 200. [Desktop merge on the website](live-website-desktop.png) · [Terminal merge on the website](live-website-terminal.png)

An independent fresh clone reached the terminal merge. Each file matched the expected bytes from the prepared inputs.

| Recovered file | Bytes | SHA-256 |
| --- | ---: | --- |
| `designs/filter.easim.json` | 5,794 | `a1a6862ce1bff68ee0854de3332efa8b0084be621a074aa091695af1a31cb8f8` |
| `designs/plate.eacad.json` | 1,220 | `eef67e59e4c752296c95481aca338d76368549d88ddc3b2e418c340193f3c6e8` |
| `results/frequency.csv` | 55 | `fea7af3503f2db99e7d91ff29f6204768cd268b83e041575798f33ff02c2eb53` |

During rollout, a health probe timed out around 17:09:43 UTC. Authenticated branch discovery logged 17 timeouts between 17:10:20 and 17:14:41 UTC, then succeeded at 17:14:49 UTC. These sample times bracket the observed interruption. A daily Railway volume backup is scheduled. Recovery in this run used the live repository. A backup restore was outside this test.

The 0.5.1 Windows update adds the words **Pull** and **Push** beside the original direction icons. The updated desktop pulled the terminal merge into the original desktop checkout and pushed the synchronized main branch. Independent local and hosted reads both returned `76f118bd4780053839cb751e165429ffe0a49b46`. The toolbar regression checks both icons and labels at 720 and 1,240 points. [Installed desktop](live-desktop-sync.png) · [Narrow window](native-compare-narrow.png)
