# Validation protocol

[Production project, desktop and terminal verification](live-project.md)

[Trunk 0.5 simulation file coverage and verification](formats.md)

Large files: [time and memory of each step](large_files.py), [the largest project there and back, killed on the way](there_and_back.py), and [the same on the real hosting](trial/README.md)

[The desktop app, used from sign-in to offline in a real window](../src/bin/desktop/README.md)

Website baseline `b86174e928be160562605947bf471421bb610b26`. Runtime baseline is unmodified Git for Windows 2.42.0.windows.2 on this host. Source study uses the supplied installer’s upstream series, Git v2.56.1. These are distinct revisions. Record the tested Rust client version, Git version and platform with the results.

## Comparison registered before implementation measurements

The primary metric is elapsed wall time to successfully save a changed simulation result. Compare `git add -A` and `git commit -m …` with release-mode `trunk commit -m …`. Each pair receives independently created directories with byte-identical initial designs and binary results. Initialize, set local identity, and save a baseline outside the measured region. Use deterministic variations in the result and alternate measurement order. Repeat five pairs. Disable optional signing and interactive prompts in the harness. Count subprocess startup in both measurements.

Require identical committed trees and byte-for-byte recovery of the old and new result in every pair. Record each first failure and exit code separately from successful timings. Report medians, underlying values, and object-store bytes on disk. Record unmeasured resource metrics explicitly. General speedup threshold for the user's target is Git median / Trunk median ≥ 1000, with all correctness controls passing. Withhold an algorithm recommendation if the target fails. Trunk wraps the stock engine. There is no modified Git algorithm in this release.

Separate workflow tests cover dirty worktrees, branch creation/switching, divergent merges, resolution/abort, actual local HTTP project authorization and binary round trips. A local distribution build is separate from signing and public release.

## Historical Windows measurements for version 0.1.0

| Release-mode client measured | Completed Git / Trunk trials | Median direct Git | Median Trunk | Trunk speedup (Git / Trunk) |
| --- | --- | ---: | ---: | ---: |
| [First implementation](windows-first.json) | 5 / 5 each | 184.861 ms | 337.994 ms | 0.547× |
| [Intermediate portable build](windows-package.json) | 5 / 5 each | 200.289 ms | 617.837 ms | 0.324× |
| [Release client with scoped desktop sessions and initial-merge guard](windows-final.json) | 5 / 5 each | 197.212 ms | 406.376 ms | 0.485× |
| [Executable extracted from the delivered Windows ZIP](windows-distribution.json) | 5 / 5 each | 190.810 ms | 657.331 ms | 0.290× |

The delivered-build comparison used five distinct 4 MiB result files with 4 KiB revisions. Every pair produced identical trees. Independent reads recovered the original binary, modified binary and netlist in every trial. Total loose-object file sizes ranged from 8,391,866 to 8,391,872 bytes across those ten repositories. Small differences include compressed commit metadata. The JSON preserves every trial, content fingerprint, measured executable fingerprint and host version.

The 1,000× speed target failed on this workload. The Rust command performs project discovery, locking and conflict checks before invoking Git's existing snapshot operations. These measurements include process startup. They do not measure network latency, solver execution, peak memory, CPU or storage after repacking. No Git storage, graph, diff, transport or merge algorithm was replaced or promoted for speed.

Reproduce with `python validation/compare.py PATH_TO_RELEASE_TRUNK NEW_RESULTS.json`. The harness refuses to overwrite prior results. For independent functional checks, see [simulators](simulators.md), [project transport](transport.md), [the walk through the app](../tests/app.rs) and [Linux verification](linux.md).

The first Windows archive assembly encountered a dependency notice timestamp predating ZIP's date range. Packaging now clamps archive timestamps; archive CRCs and executable bytes are checked after assembly. An early native preview test also encountered a Windows child console termination. Git now starts without creating a separate console window and the native test harness uses the console subsystem. The unchanged preview regression passed on rerun.
