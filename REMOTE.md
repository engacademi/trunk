# Connect a working copy to an Eng Academi project

Sign in with your Eng Academi account in the desktop app or run `trunk auth login` in a terminal. For a new account, choose **Sign up** in the desktop app to register in your browser, then return to Trunk and sign in. The password prompt masks your input. Both clients share the saved session through Windows Credential Manager, macOS Keychain or the Linux Secret Service. On Linux, unlock your desktop keyring before signing in. The client verifies the active account online and prompts for a fresh sign-in when a token expires.

```text
trunk auth login
trunk auth status
trunk project list
trunk project open motor-study
trunk project branches motor-study
trunk project files motor-study
```

**Open** reuses a matching managed checkout or creates one when the project has repository hosting. If hosting is unavailable, Trunk checks membership with the website and displays the project summary, role and links to its workspace, files and toolbox. The terminal returns the working directory for a checkout or a labeled website workspace URL. To clone into a directory of your choice, use `trunk clone motor-study ./motor-study`.

To connect an existing initialized directory, enter the project's workspace slug under **Link project**, or use these terminal commands from that directory.

```text
trunk link motor-study
trunk push
```

Use `trunk auth logout` or the desktop sign-out action to remove the saved session. Automation can supply a website-issued bearer via the `TRUNK_TOKEN` environment variable for the client process. It takes precedence over saved sessions and must be unset in the parent shell to end automation access. A password manager can pipe a password to `trunk auth login --username NAME --password-stdin` or an issued bearer to `trunk auth login --token-stdin`. Both commands verify the identity and save the session in the operating system credential store. Accounts using federated login require a website-issued bearer or an enabled password login.

Shipping builds use the Eng Academi production API. For local integration, compile with `--features development-api`, then set `TRUNK_API_URL` to an explicit loopback address such as `http://127.0.0.1:8000`. The local API must implement the production `POST /auth/token` and authenticated `GET /auth/me` contracts. Build distributable CLI and desktop packages without this development feature. Project sync also requires the website's Trunk routes and persistent repository storage.

A repository links once. For a different project, initialize another directory. A successful link checks membership and saves the project URL to local Git config. Branches live inside one bare repository per website project and accept every byte format Git can track, including binary outputs. Website-native per-design snapshots, graph worksheets and their pull requests keep their existing storage. A Trunk push stores Git commits and design/result files in the project repository. Conversion into editable website simulation records is a separate integration.

## Collaborate across branches

```text
trunk fetch
trunk compare main refs/remotes/trunk/thermal
trunk branch thermal refs/remotes/trunk/thermal
trunk switch thermal
trunk pull
```

Fetch downloads project branches and lists their heads. Pull fetches the checked-out branch and fast-forwards a clean working directory. Use `trunk clone PROJECT_SLUG NEW_DIRECTORY` for a new checkout of main. Commit local files before pushing. If another editor moved the branch, the server rejects a stale push. Use `trunk pull` to retrieve its latest head. After a divergence, compare `HEAD` with `refs/remotes/trunk/main`, then run `trunk merge refs/remotes/trunk/main` if that is the branch you want. Resolve any conflicts locally, test the simulation and push the resulting commit.

## Host the project transport

The normal backend Dockerfile includes Git. Set `PROJECTS_ENABLED=1` and `PROJECTS_TRUNK_ENABLED=1` on the API. Set `PROJECTS_TRUNK_ENABLED=1` on **every project storage/quota writer**, including workers, so their existing storage calculations include Trunk reservations. Leave accounting enabled while any Trunk allocations exist. Removing only the volume configuration takes transport offline while keeping accounting active.

Mount a persistent, writable filesystem at an **existing absolute directory** and set `TRUNK_REPOSITORY_ROOT` to its path on every transport and project cleanup process. All replicas must access the same data with atomic rename and Git lock-file semantics. Run under the normal unprivileged service user. Back up and restore the volume with the corresponding database. The backend's additive table creation creates `community_trunk_allocations`. Deploy the matching backend before allowing clients to link. Without this setup the project endpoint returns 503. Projects that have no pushed branches share one empty read-only repository for discovery.

Only active project members can read. Owners, maintainers, editors and members can push. Archiving pauses pushes and the existing project write switch pauses receive-pack. A fetch remains available during a write pause to members who can read the project. A deleted project is inaccessible during its recovery window. Restoring it reopens its history. After that window the existing permanent-purge worker removes its repository and releases its reserved storage. It defers deletion of projects with Trunk reservations if the volume configuration is unavailable.

| Limit | Enforcement |
| --- | --- |
| 32 MiB incoming push | Request body and Git pack input. Includes the pack protocol. A first push with a larger pack must be split across smaller pushes, with each commit small enough to transfer. |
| 2 MiB fetch negotiation | Compressed and decompressed request bytes. Outgoing packs stream through a temporary file. |
| 256 MiB per project repository | A server-owned pre-receive hook counts the stored files, pack index and quarantined objects before refs move. Project and uploader quota can reduce available capacity. |
| 30 stored Trunk branches | The receive hook accepts branch refs, verifies the resulting count and rejects deletes. Non-fast-forward updates are disabled. The site's per-design branch history has its own branch limit. |
| 4 transfers per API process | Concurrent pack services are capped. Upload reading and Git subprocess execution each have a 90-second deadline. The existing project activity throttle allows 128 nonadmin push attempts per actor per hour. |

A write reserves capacity in increments of up to 1 MiB above estimated incoming storage under the project's and actor's SQL row locks. Larger pushes may allocate several increments. The database records the reservation before Git can publish. Interrupted or rejected requests can leave reusable capacity assigned to the project. Subsequent uploads and PCB reservations include those bytes in project and actor quotas. The project's storage summary exposes `trunk_reserved_bytes`. A successful client retry reuses existing refs, objects and capacity. Pack reception uses Git's quarantine, object validation and expected-old-ref checks. The server treats repository contents as data and never checks out or runs a simulator.

The website can inspect `GET /community/projects/{slug}/trunk/branches` with its normal bearer. The response contains `items` with `name` and `commit` plus `truncated`. Git connects to `/community/projects/{slug}/trunk.git`. Access is checked on both discovery and the pack RPC. [Git smart HTTP](https://git-scm.com/docs/gitprotocol-http), [receive-pack](https://git-scm.com/docs/git-receive-pack), [upload-pack](https://git-scm.com/docs/git-upload-pack).

## Reproduce the transfer checks

In the standalone Trunk checkout, build the local test client with `cargo build --locked --features development-api --bin trunk`. In the website checkout, point `TRUNK_TEST_BIN` at that executable and run the website integration tests.

```text
python -m pytest -q tests/community/test_trunk_transport.py
```

The tests use temporary projects, SQLite, a loopback HTTP server, real Git processes and an expiring test bearer. They cover project isolation, viewer restrictions, binary round trips, duplicate and stale pushes, branch discovery, divergent histories, ref limits, storage budgets and deletion recovery. Deployment topology, the production MySQL lock implementation and backup restoration need validation on the target infrastructure.
