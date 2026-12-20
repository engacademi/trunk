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
        project = Path(temp) / "examples" / "Mounting flange 0.4"
        subprocess.run([sys.executable, ROOT / "packaging/demo.py", project], check=True)
        env = {**os.environ, "TRUNK_CAPTURE_PROJECT": str(project),
               "TRUNK_API_URL": f"http://127.0.0.1:{server.server_port}"}
        env.pop("TRUNK_TOKEN", None)
        if "--csv-only" not in sys.argv and "--workspace-only" not in sys.argv:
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
        views = cad_views + csv_views + management_views + workspace_views
        if "--management-only" in sys.argv:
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
        if not any(flag in sys.argv for flag in ("--csv-only", "--cad-only", "--management-only")):
            subprocess.run(["git", "merge-base", "--is-ancestor", "wide-bore", "main"], cwd=project, check=True)
        server.shutdown()


if __name__ == "__main__":
    main()
