# MySQL transport verification

The test used a disposable MySQL Community Server 9.0.0 process with its own data directory, random loopback TCP port, temporary credentials, project volumes and test databases. The harness checked the connected server's data directory before creating fixtures and shut down that process after the run. InnoDB's server default was `REPEATABLE READ`. The website backend and a compiled Windows Rust client communicated over an isolated FastAPI HTTP server.

| Control | First result |
| --- | --- |
| Project authorization | Anonymous reads returned 401, a nonmember received 404, a viewer could list branches and both write advertisement and upload returned 403. |
| CLI synchronization | The compiled client passed the existing `test_roundtrip_and_stale_push` workflow, including stale push protection, binary restoration and fetching a peer's topic branch. |
| Owner capacity across projects | **Failed.** Two concurrent valid first pushes for the same non-admin owner went to separate projects. Each was below its project's limit. With a 1 MiB total owner limit both pushes succeeded and the database recorded 2 MiB of reserved capacity. Both transactions reached the actor row lock. The expected outcome was one success, one HTTP 413 and 1 MiB total. |

An explicit transaction isolation setting on the initial HTTP dependency does not survive a SQLAlchemy rollback that returns the connection to the pool. Capacity reads must observe committed reservations from the preceding holder of the owner row lock.

## Correction and retest

The locked project lookup now opens every MySQL write phase at `READ COMMITTED` before reading the expired user object. This applies after the upload's initial rollback and after the durable reservation commit. Project and actor row locks retain their existing acquisition order. The second project lock rechecks project state and membership before Git can update refs.

The full HTTP round trip, stale push handling and permission checks passed again against a fresh disposable instance. Of two concurrent Rust pushes by one owner into separate projects, one succeeded and one received HTTP 413. The database reported exactly 1,048,576 reserved bytes. The following four MySQL controls also passed. They submitted small Git protocol transactions and verified the isolation used for every project and actor lock.

| Writers | Projects | Corrected result |
| --- | --- | --- |
| Same user | Different projects | One success, one 413 at the shared owner limit, 1 MiB reserved. |
| Different users | Different projects | Both succeeded, 1 MiB charged per project. |
| Same user | Same project | Both succeeded and shared a single 1 MiB repository reservation. |
| Different users | Same project | Both authorized members succeeded and shared a single 1 MiB repository reservation. |

The SQLite transport suite passed all seven cases, including native Git, the compiled Rust CLI, and revoking membership from a second session immediately before each of the two locked phases. Both revocation checks denied the write before invoking Git.

Run `python -m pytest tests/community/test_trunk_mysql.py -q` with `TRUNK_TEST_MYSQL_URL` set to a dedicated, empty **local** database named `trunk_transport_test`. The test creates the project tables and fixtures and leaves them for inspection. Recreate the disposable database for the next run. Set `TRUNK_TEST_BIN` to the built CLI when running `tests/community/test_trunk_transport.py` to include its HTTP round trip. Other MySQL versions and distributed database topologies were outside this test.
