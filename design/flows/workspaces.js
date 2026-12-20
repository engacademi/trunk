// Each legacy URL resolves to an operation inside one of these persistent workspaces.
const spaces = [
  {
    id: "projects",
    title: "Projects",
    entry: "open",
    actions:
      "open clone init link session sign-in sign-out expiry install terminal",
  },
  {
    id: "changes",
    title: "Changes & history",
    entry: "status",
    actions:
      "status worktree-diff stage unstage staged-commit commit ignore discard stash create-branch switch dirty branch-manage log show tag restore revert pick rebase run outputs retry-run reproduce",
  },
  {
    id: "compare",
    title: "Compare",
    entry: "geometry",
    actions: "geometry schematic digital curves text units binary one-sided",
  },
  {
    id: "sync",
    title: "Sync & review",
    entry: "fetch",
    actions:
      "fetch pull push peer divergence retry-sync large-artifact artifact-store artifact-read request comment approve merge stale conflict binary-conflict continue abort",
  },
  {
    id: "settings",
    title: "Project settings",
    entry: "members",
    actions:
      "identity members policy denied quota audit export recover integrity repair busy archive-project lock locked unlock",
  },
].map((space) => ({ ...space, actions: space.actions.split(" ") }));
