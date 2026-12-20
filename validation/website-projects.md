# Website project access on Windows

The installed 0.3.0 client listed 16 projects for the signed-in account. Opening the first project exited 1 with Git's “repository … not found” message. The production API's OpenAPI document advertised the authenticated member workspace and omitted both Trunk's branch-list and Git discovery routes. The production registration page returned HTTP 200.

The updated client opened the same member workspace with exit code 0 and reported the repository's availability. Its file query returned an empty page successfully. A read of native simulation folders across the first 16 projects found one active branch with a recorded creator. Reading files in that branch's actual folder succeeded. That branch had no recorded source edge. Live checks made read-only requests, and their results are recorded here without project names or credentials.

The desktop reopens matching managed checkouts. For a new checkout it asks for the hosted Git branches before creating local files. If the service responds with 404 or 503, it retrieves the independently authorized member workspace and presents the project's role, status and summary. Members can inspect the website's active simulation branches and request a page of project or branch files, including file sizes and website versions. Branch metadata comes from the website’s member-authorized simulation folder records.

The website folder API returns 25 rows per page. The desktop follows decreasing cursors, includes active branches and keeps the source names and creator supplied by the site. It retrieves branch file rows on selection and keeps the graph in memory until refresh or navigation. The website permits 100 folders per project. The client caps folder reads at 40 pages and rejects invalid or incomplete pagination. The desktop and terminal share these endpoints. In a terminal use `trunk project branches SLUG` and `trunk project files SLUG --folder ID`.

The account and workspace review replaced the compact refresh and external link labels with named icon buttons, added padding to search and used separators between project rows and actions. Both Open and the project title open the workspace. The bottom-left account button reserves separate space for initials, username and chevron. Long usernames truncate in the available space. Sign up opens the official registration page alongside Sign in.

## Verification

- `cargo test --locked --features development-api --test projects` covered remote search, expired membership, missing repositories, invalid identities, service throttling, two folder pages, multi-parent origins, filtered merged and closed branches and folder-scoped files.
- The companion website's `tests/community/test_trunk_transport.py` passed all seven tests using the updated CLI against the local FastAPI service, including fresh managed checkouts, preservation of local edits, collision rejection and authenticated binary transfer.
- `py -3.13 validation/capture_projects.py` drove the native controls from the signed-in list to a website branch, its scoped file, all project files, a local checkout and sign-out. An early harness clicked Open while navigation was still rendering. A later run exposed a viewport that hid the selected branch's file below the fold. Moving the repository indicator into the action bar and waiting for the visible destination fixed the workflow.

[Sign in and sign up](native-welcome.png) · [Project list](native-projects.png) · [Active website branches](native-website-branches.png) · [Website project files](native-website-workspace.png)
