# Visual branch qualification

The Trunk 0.3 baseline is a7fc414. The comparison dropdown lists ref names and tips. The website’s Simulations view arranges saved branch folders as cards connected by their recorded source names. Git records commit ancestry and refs at tips. This desktop page needs to represent those two sources accurately.

Before measuring, require every local and fetched Trunk ref to be selectable, correct reachability against independent Git ancestry queries, separate disconnected histories, both parents of a merge, no invented edge for two names at one tip, and a visible boundary when history is truncated. Preserve the ordinary branch comparison and checkout behavior. Include a linear extension, a fork with a later merge, shared tips, long names and independent roots. Measure successful end-to-end graph construction separately from correctness. No performance speedup is required or claimed for the added view.


## Results

The 0.3 branch picker represented all five fixture ref names. It exposed no parent connections. The new map represented all five, including the fetched alias and the independent root. All 50 ordered-pair reachability checks agreed with Git across the original history and an independently advanced main branch. Shared refs point to the same commit. The empty project and an additional 4,098-commit fixture passed, including retention of the branch tip beyond the history window. The desktop walks at most 4,096 recent commit records and reads at most 4 MiB of Git output per request. It caches the map for the loaded ref snapshot.

First successful Windows release builds of the two fixture graphs took 283 ms and 48 ms including Git process startup. These individual measurements characterize the new view and do not establish a speedup. The first build attempted before all active feature modules existed was excluded. Reproduce with `cargo test --locked --release --all-features --bin trunk-gui branches::checks -- --nocapture`. [Fixture and independent assertions](branch_checks.rs) · [Windows capture](native-branches.png)

## Offline interface

The [desktop mockup](../design/flows/index.html#branch-manage) presents a top-down parent graph inside Changes & history. Revisions sharing a tip occupy one card. Current and fetched refs are labeled and tab-focusable. Selecting a source updates the comparison action. At narrow widths the map scrolls within its panel.

The browser check visits all 75 registered routes. It verifies the two-parent merge and fork (five parent links between five revisions), an additional disconnected root (still five links), shared local/fetched tips, checked-out comparison suppression, keyboard selection and comparison routing. It tests a long fetched branch name at 390 px with zero viewport overflow. [Desktop capture](mockup-branch-map.png) · [Independent history](mockup-branch-map-isolated.png) · [Narrow layout](mockup-branch-map-narrow.png)

Three additional trials per variation measured listing time and the extra graph construction separately. Windows listing times were 47, 62 and 53 ms for the initial graph, then 100, 65 and 367 ms after advancing main. Additional map times were 298, 63 and 57 ms, then 71, 58 and 74 ms. Every trial completed and returned all five refs. Ubuntu WSL repeated both histories with the same independent results.

The shared native search field accepts keyboard and pointer input at 100%, 125%, 150% and 200% display scale. The independent regression types mixed-case input, checks matching and empty states, selects all, clears the field, tabs to a matching branch and presses Enter. [Keyboard test](search_interaction.rs)
