# Project transport validation

## Signed-in client in 0.2

The standalone Rust client and the website were tested together on Windows with the explicit loopback qualification feature. The production account routes issued and checked a local test bearer in the isolated FastAPI fixture. Seven project transport cases passed, using both stock Git and compiled Trunk. The Trunk case checks an empty clone, checkout of a selected remote branch, exact artifact recovery, preservation of an existing clone destination, and cleanup after a missing-branch request. The shipping Windows build accepts the production account origin. [Reproduction](../REMOTE.md)

## Historical 0.1 controls

The fixture runs a FastAPI website project, a loopback HTTP server, Git packet services and two independent working directories on Windows. The user repository and the server volume are temporary. FastAPI verifies a test bearer with the normal active-account authentication dependency. All transfers use local test data.

| Run | Outcome |
| --- | --- |
| Initial Git/Rust interoperability | 3 passed, 1 failed. The Rust executable restored the waveform and rejected a stale push. Its old merge command did not accept the fetched remote ref for reconciliation. Added tracking-ref support and rebuilt. |
| Project and workspace regression controls | The initial 51 controls had 46 passes and 5 failures. Running the same 51 against revision `b86174e928be160562605947bf471421bb610b26` independently reproduced all 5 failures. Both fixtures lacked the `member_portfolios` table. |
| Additional first-pull control | 4 passed, 1 failed. The installed Git's unborn-branch merge overwrote an existing ignored measurement even with `--no-overwrite-ignore`. First pull now creates the branch with guarded checkout. |
| Retest including fetch and merge | 5 passed in 41.75 seconds. Git and the rebuilt Rust CLI each pushed and restored the binary waveform exactly, rejected stale pushes, and preserved the divergent worktree. Rust fetched remote branches, opened a CAD variant, merged a divergent tracking ref, and preserved an existing ignored measurement on first pull. |
| Limits and lifecycle | Viewer and nonmember write checks, HTTP input limit, branch limit, remote branch deletion denial, shared quota accounting, soft deletion, restore, and permanent purge passed in the same suite. |

Reproduce the CLI test with `TRUNK_TEST_BIN` set, as described in the [project sync guide](../REMOTE.md). Without that variable pytest skips the compiled CLI scenario. The standalone Git scenario and API tests still run. The backend tests use SQLite. Production MySQL contention, multi-replica volume access and recovery from backups were not exercised. This suite measures functional interoperability.


## Packaged Windows executable

The full HTTP suite passed all five tests in 23.09 seconds against the extracted `output/windows-x64/trunk.exe`. Its SHA-256 was `711816c329c56b225024804b1d12b3899cd9c8600ad79adfc21e36212f976a27`. The run used Python 3.13 and the command below from the website repository root.

```powershell
$env:TRUNK_TEST_BIN = (Resolve-Path '../output/windows-x64/trunk.exe').Path
& 'C:/Users/Tomi/AppData/Local/Programs/Python/Python313/python.exe' -m pytest tests/community/test_trunk_transport.py -q --tb=short
```

The final Windows distribution CLI (`d99accafaaf598b7bd68c59495898ccbe3280e3b708d58e17328e85d5b5e1763`) passed the expanded seven-case SQLite/HTTP suite in 25.17 seconds. Both stock Git and Trunk preserved the website's KiCad schematic, PCB, Verilog, STEP, DXF and materials CSV fixtures along with a binary waveform. Two additional cases checked membership revocation at the boundaries of an in-flight write. [MySQL concurrency and quota checks](mysql.md)
