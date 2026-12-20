# Client workflow tests

`projects.rs` exercises website discovery through the compiled CLI, including search, archive and cursor parameters, empty results, errors and expired accounts. The desktop tests cover obsolete search responses and account initials. On Windows, run `python validation/capture_projects.py` for a framebuffer test that opens the account’s website project through its existing linked checkout and signs out from the workspace. [My projects](../validation/native-projects.png) · [Workspace account menu](../validation/native-workspace-account.png)

The reviewed merge test verifies both branch revisions, a rejected stale review and exact checkout of CSV files with mixed line endings. Additional controls exercise simultaneous writers and the environment of a simulator subprocess.

Run `cargo test --locked --features development-api` from the Trunk crate with Git on PATH. The local workflow tests launch the compiled CLI in disposable projects, including folders with spaces. They cover binary storage, branches, two-parent conflict resolution, abort, scope checks and simulator argument handling. Each test uses local files and a project-local fixture identity.

The account tests run the built CLI against a loopback HTTP service. They cover active-account verification, invalid credentials and signed-out filesystem protection. Windows also exercises password and bearer sign-in through separate processes using an isolated, temporary Credential Manager entry. On macOS or Linux, an unlocked OS keyring allows the same storage test to run with `cargo test --locked --features development-api --test account -- --include-ignored`. Production origin-policy tests run with `cargo test --locked --test account`.
