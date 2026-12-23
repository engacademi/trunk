"""Capture the verified account's project list and its account menu on a disposable Windows desktop."""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import secrets
import shutil
import subprocess
from tempfile import TemporaryDirectory
import threading
import sys

from capture_windows import ROOT, executable


def main():
    token = secrets.token_urlsafe(24)
    requests = []

    class Website(BaseHTTPRequestHandler):
        def do_GET(self):
            if self.headers.get("Authorization") != "Bearer " + token:
                self.send_error(401)
                return
            requests.append(self.path)
            if self.path == "/auth/me":
                value = {"user_id": 7, "user_name": "ari.lin", "is_active": True}
            elif self.path == "/community/projects/mine":
                value = {"items": [
                    {"title": "Mounting flange", "slug": "mounting-flange", "role": "owner"},
                    {"title": "Power converter", "slug": "power-converter", "role": "maintainer"},
                    {"title": "Counter timing", "slug": "counter-timing", "role": "editor"}],
                    "next_cursor": None}
            elif self.path == "/community/projects/power-converter/workspace":
                value = {"title": "Power converter", "slug": "power-converter",
                         "role": "maintainer", "summary": "Bench supply qualification",
                         "lifecycle": "active", "archived": False}
            elif self.path == "/community/projects/power-converter/files":
                value = {"items": [{"id": 3, "name": "buck-converter.easim.json", "size": 1560, "version": 3},
                                   {"id": 4, "name": "sweep.csv", "size": 624, "version": 1}], "next_cursor": None}
            elif self.path == "/community/projects/power-converter/folders":
                value = {"items": [{"id": 25, "simulation_branch": "switching", "simulation_state": "active",
                                    "simulation_sources": ["main"], "simulation_creator": {"name": "Ari Lin"}}], "next_cursor": 25}
            elif self.path == "/community/projects/power-converter/folders?before=25":
                value = {"items": [{"id": 20, "simulation_branch": "main", "simulation_state": "active",
                                    "simulation_creator": {"name": "Sam Lau"}}], "next_cursor": None}
            elif self.path == "/community/projects/power-converter/files?folder=25":
                value = {"items": [{"id": 5, "name": "switching.easim.json", "size": 2048, "version": 2}], "next_cursor": None}
            else:
                self.send_error(404)
                return
            body = json.dumps(value).encode()
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def log_message(self, *args):
            pass

    with TemporaryDirectory() as temp, ThreadingHTTPServer(("127.0.0.1", 0), Website) as server:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        runner = Path(temp) / "projects-verification.exe"
        shutil.copyfile(executable(), runner)
        sample = Path(temp) / "examples" / "Mounting flange 0.5"
        subprocess.run([sys.executable, ROOT / "packaging/demo.py", sample], check=True)
        local_app_data = Path(temp) / "user-data"
        copy = local_app_data / "Eng Academi/Trunk/Projects" / f"local-{server.server_port}-7/mounting-flange"
        shutil.copytree(sample, copy)
        subprocess.run(["git", "-C", str(copy), "config", "trunk.projectUrl",
                        f"http://127.0.0.1:{server.server_port}/community/projects/mounting-flange/trunk.git"], check=True)
        env = {**os.environ, "TRUNK_PROJECT_CAPTURE_DIR": str(ROOT / "validation"),
               "LOCALAPPDATA": str(local_app_data),
               "TRUNK_API_URL": f"http://127.0.0.1:{server.server_port}", "TRUNK_TOKEN": token}
        try:
            subprocess.run([runner, "project_capture_test::signed_in_home_and_sign_out", "--ignored",
                            "--exact", "--nocapture"], env=env, check=True, timeout=55)
        except subprocess.CalledProcessError:
            print("Fixture requests:", requests)
            raise
        finally:
            server.shutdown()
        assert requests.count("/community/projects/mine") == 1, requests
        assert requests.count("/community/projects/power-converter/workspace") == 1
        assert requests.count("/community/projects/power-converter/files") == 1
        assert requests.count("/community/projects/power-converter/folders?before=25") == 1
        assert requests.count("/community/projects/power-converter/files?folder=25") == 1
        assert requests.count("/community/projects/power-converter/trunk/branches") == 1


if __name__ == "__main__":
    main()
