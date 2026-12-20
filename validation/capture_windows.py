"""Capture the release-profile Windows client with an isolated account server and Git repository."""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from tempfile import TemporaryDirectory
import json
import os
import secrets
import shutil
import subprocess
import threading
import sys

ROOT = Path(__file__).resolve().parents[1]


def executable():
    cargo = shutil.which("cargo") or str(Path.home() / ".cargo" / "bin" / "cargo.exe")
    output = subprocess.check_output(
        [cargo, "test", "--locked", "--release", "--features", "desktop,development-api",
         "--bin", "trunk-gui", "--no-run", "--message-format=json"],
        text=True, cwd=ROOT)
    for line in output.splitlines():
        record = json.loads(line)
        if record.get("executable") and record["target"]["name"] == "trunk-gui":
            return record["executable"]
    raise RuntimeError("Could not find the Windows GUI capture test")


def make_board_project(project):
    # The real website specimen was written by KiCad 10 and has a board outline and placed RLC footprints.
    source = Path(os.environ.get("TRUNK_TEST_WEBSITE", ROOT.parent / "source"))
    specimen = source / "_front/engacademy-fe/tests/fixtures/pcbjam-rlc.kicad_pcb"
    board = specimen.read_text(encoding="utf-8").rstrip()
    placement = '(pad "1" thru_hole rect\n\t\t\t(at 0 0 180)'
    if board.count(placement) != 1 or not board.endswith(")"):
        raise RuntimeError("The expected V1 through-hole pad is missing from the KiCad specimen")
    project.mkdir()
    environment = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
    environment.update(GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull,
                       GIT_TERMINAL_PROMPT="0", GIT_AUTHOR_DATE="2026-01-01T12:00:00Z",
                       GIT_COMMITTER_DATE="2026-01-01T12:00:00Z")

    def git(*args):
        return subprocess.check_output(["git", *args], cwd=project, text=True, env=environment).strip()

    git("init", "--quiet", "--template=", "--initial-branch=main")
    for key, value in [("trunk.repositoryVersion", "1"), ("user.name", "engacademi"),
                       ("user.email", "admin@engacademi.org"), ("credential.username", "engacademi"),
                       ("core.autocrlf", "false")]:
        git("config", "--local", key, value)
    # Straight front-copper segments terminate on the actual pad centers. Preserve UUIDs across revisions.
    traces = [
        ("4.795 11.855", "10.515 9.84", "N_b27cf8e33ea8"),
        ("10.515 8.19", "11.3025 3.755", "N_4251f400edd5"),
        ("9.7275 3.755", "5.28 3.755", "N_12bb84703102"),
    ]
    for branch in ("main", "input-reroute"):
        moved = branch != "main"
        if moved:
            git("switch", "--quiet", "-c", branch)
        content = board[:-1]
        if moved:
            content = content.replace(placement, placement.replace("(at 0 0 180)", "(at -3 0 180)"))
        for index, (start, end, net) in enumerate(traces):
            if moved and index == 0:
                start = "7.795 11.855"
            content += (f'\t(segment (start {start}) (end {end}) (width 0.25) (layer "F.Cu") '
                        f'(net "{net}") (uuid "d0768a8b-08ea-4299-bbd8-bac03aca9d9{index}"))\n')
        (project / "filter.kicad_pcb").write_text(content + ")\n", encoding="utf-8")
        git("add", "filter.kicad_pcb")
        for field in ("GIT_AUTHOR_IDENT", "GIT_COMMITTER_IDENT"):
            if not git("var", field).startswith("engacademi <admin@engacademi.org> "):
                raise RuntimeError("Unexpected capture fixture Git identity")
        git("commit", "--quiet", "-m", "Move input pad and reroute trace" if moved else "Record RLC board")
    git("switch", "--quiet", "main")
    if git("status", "--porcelain") or git("diff", "--name-only", "main", "input-reroute") != "filter.kicad_pcb":
        raise RuntimeError("Unexpected board capture revisions")


def main():
    exe = executable()
    token = secrets.token_urlsafe(24)

    class Account(BaseHTTPRequestHandler):
        verified = 0

        def do_GET(self):
            if self.path != "/auth/me" or self.headers.get("Authorization") != "Bearer " + token:
                self.send_error(403)
                return
            Account.verified += 1
            document = json.dumps({"user_id": 1, "user_name": "reviewer", "is_active": True}).encode()
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(document)))
            self.end_headers()
            self.wfile.write(document)

        def log_message(self, *args):
            pass

    with TemporaryDirectory() as temp, ThreadingHTTPServer(("127.0.0.1", 0), Account) as server:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        runner = Path(temp) / "trunk-gui-verification.exe"
        shutil.copyfile(exe, runner)
        project = Path(temp) / "examples" / "Mounting flange 0.5"
        board_only = "--board-only" in sys.argv
        if board_only:
            project = Path(temp) / "RLC filter"
            make_board_project(project)
        else:
            subprocess.run([sys.executable, ROOT / "packaging/demo.py", project], check=True)
        env = {**os.environ, "TRUNK_CAPTURE_PROJECT": str(project),
               "TRUNK_API_URL": f"http://127.0.0.1:{server.server_port}"}
        env.pop("TRUNK_TOKEN", None)
        if not board_only and "--csv-only" not in sys.argv and "--workspace-only" not in sys.argv:
            subprocess.run([runner, "working_test::inspect_history_and_commit_only_staged_file",
                        "--ignored", "--exact", "--nocapture"], cwd=ROOT, env={**env, "TRUNK_TOKEN": token},
                       check=True, timeout=55)
        if "--history-only" in sys.argv:
            server.shutdown()
            return
        csv_views = (("csv-chart", "native-csv-chart.png"), ("csv-sheets", "native-csv-sheets.png"))
        workspace_views = (("welcome", "native-welcome.png"), ("overlay", "native-overlay.png"),
                           ("schematic-side", "native-circuits.png"), ("schematic", "native-schematic.png"),
                           ("narrow", "native-compare-narrow.png"), ("compare", "native-compare.png"))
        management_views = (("branches", "native-branches.png"), ("history", "native-history.png"), ("settings", "native-settings.png"),
                            ("merge-review", "native-merge.png"))
        cad_views = (("cad-fields", "native-cad-fields.png"), ("cad-drawing", "native-cad-drawing.png"))
        format_views = (("format-vcd", "native-format-vcd.png"),)
        views = format_views + cad_views + csv_views + management_views + workspace_views
        if board_only:
            views = (("format-board", "native-format-board.png"),)
        elif "--format-only" in sys.argv:
            views = format_views
        elif "--management-only" in sys.argv:
            views = management_views
        elif "--cad-only" in sys.argv:
            views = cad_views
        elif "--csv-only" in sys.argv:
            views = csv_views
        elif "--workspace-only" in sys.argv:
            views = workspace_views
        for view, filename in views:
            output = ROOT / "validation" / filename
            temp_output = Path(temp) / filename
            if view != "welcome":
                env["TRUNK_TOKEN"] = token
            else:
                env.pop("TRUNK_TOKEN", None)
            env.update(TRUNK_CAPTURE_VIEW=view, TRUNK_CAPTURE_FILE=str(temp_output))
            subprocess.run([runner, "capture_test::native_frame", "--ignored", "--exact", "--nocapture"],
                           cwd=ROOT, env=env, check=True, timeout=55)
            if view != "welcome" and not Account.verified:
                raise RuntimeError("The comparison view was never authenticated")
            shutil.copyfile(temp_output, output)
            print(f"Captured {output}", flush=True)
        if any(name == "compare" for name, _ in views):
            subprocess.run(["git", "merge-base", "--is-ancestor", "wide-bore", "main"], cwd=project, check=True)
        server.shutdown()


if __name__ == "__main__":
    main()
