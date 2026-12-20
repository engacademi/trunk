"""Build the shipped two-branch engineering example in a NEW directory."""
import argparse
import math
import os
from pathlib import Path
import shutil
import subprocess


def make_sample(destination):
    destination.mkdir(parents=True, exist_ok=False)
    specimens = Path(__file__).resolve().parents[1] / "examples/compare"
    environment = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
    environment.update(GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull,
                       GIT_TERMINAL_PROMPT="0", GIT_AUTHOR_DATE="2025-01-01T12:00:00Z",
                       GIT_COMMITTER_DATE="2025-01-01T12:00:00Z")

    def git(*args):
        return subprocess.check_output(["git", *args], cwd=destination, env=environment)

    git("init", "--quiet", "--template=", "--initial-branch=main")
    git("config", "core.autocrlf", "false")
    git("config", "trunk.repositoryVersion", "1")
    git("config", "user.name", "engacademi")
    git("config", "user.email", "admin@engacademi.org")
    git("config", "credential.username", "engacademi")
    (destination / "designs").mkdir()
    (destination / "results").mkdir()
    (destination / "README.md").write_text(
        "# Mounting flange\n\nSign in to Trunk and compare main with wide-bore. "
        "Orbit the committed OBJ and inspect the change to the 26 mm bore, widened to 38 mm. "
        "The electrical example changes C1 in the Eng Academi filter design from 1 to 2.2 µF. "
        "The Gmsh input is a simplified unchamfered solid. The CSV gives the analytic remaining "
        "area across the cylindrical hub at several axial positions, in mm and mm². The VCD timing example compares two digital enable delays.\n",
        encoding="utf-8")
    for bore, branch, message in [(26, "main", "Record the 26 mm flange and filter"),
                                  (38, "wide-bore", "Widen the bore and tune the filter")]:
        if bore == 38:
            git("switch", "--quiet", "-c", "wide-bore")
        for name in ("flange.obj", "filter.easim.json", "plate.eacad.json"):
            shutil.copyfile(specimens / branch / name, destination / "designs" / name)
        geometry = f'''SetFactory("OpenCASCADE");
bore = {bore};
Box(1) = {{-44, -38, 0, 88, 76, 10}};
Cylinder(2) = {{0, 0, 10, 0, 0, 15, 26.53}};
flange[] = BooleanUnion{{ Volume{{1}}; Delete; }}{{ Volume{{2}}; Delete; }};
Cylinder(3) = {{0, 0, -1, 0, 0, 27, bore/2}};
flange[] = BooleanDifference{{ Volume{{flange[]}}; Delete; }}{{ Volume{{3}}; Delete; }};
For i In {{0:3}}
  x = 32.3 * (2*(i%2)-1);
  y = 26.8 * (2*Floor(i/2)-1);
  hole = newv;
  Cylinder(hole) = {{x,y,-1,0,0,12,4.15}};
  counterbore = newv;
  Cylinder(counterbore) = {{x,y,6.4,0,0,5,6.6}};
  flange[] = BooleanDifference{{ Volume{{flange[]}}; Delete; }}{{ Volume{{hole,counterbore}}; Delete; }};
EndFor
'''
        (destination / "designs/flange.geo").write_text(geometry, encoding="utf-8")
        shutil.copyfile(specimens / branch / "drive.vcd", destination / "results/drive.vcd")
        area = math.pi * (26.53 ** 2 - (bore / 2) ** 2)
        rows = ["height_mm,section_mm2", *(f"{z},{area:.3f}" for z in (11, 14, 17, 20, 23))]
        (destination / "results/section.csv").write_bytes(("\n".join(rows) + "\n").encode())
        git("add", "--all")
        for field in ("GIT_AUTHOR_IDENT", "GIT_COMMITTER_IDENT"):
            if not git("var", field).startswith(b"engacademi <admin@engacademi.org> "):
                raise RuntimeError("Unexpected sample author or committer")
        git("commit", "--quiet", "-m", message)
    git("switch", "--quiet", "main")
    git("fsck", "--full")
    expected = {b"designs/filter.easim.json", b"designs/flange.geo", b"designs/flange.obj",
                b"designs/plate.eacad.json", b"results/section.csv", b"results/drive.vcd"}
    if git("status", "--porcelain") or set(git("diff", "--name-only", "main", "wide-bore").splitlines()) != expected:
        raise RuntimeError("Sample project has unexpected revisions or changes")
    # Users set their own project author before making additional commits.
    git("config", "--unset", "user.name")
    git("config", "--unset", "user.email")
    git("config", "--unset", "credential.username")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("destination", type=Path)
    make_sample(parser.parse_args().destination.resolve())
