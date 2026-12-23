"""Run with pytest and an isolated website checkout on PYTHONPATH (see formats.md)."""
import csv
import os
import subprocess
from pathlib import Path

from test_projects import env  # pytest dependency for the website fixture
from test_trunk_transport import project, http_server
from backend.app.core.security import create_access_token, get_current_active_user

ROOT = Path(__file__).resolve().parents[1]


def test_every_catalog_path_survives_project_sync_and_revision_export(project, tmp_path):
    client, _, website_project, _ = project
    cli = Path(os.environ["TRUNK_TEST_BIN"]).resolve(strict=True)
    site = Path(os.environ["TRUNK_TEST_WEBSITE"]).resolve(strict=True)
    corpus = {}
    with (ROOT / "research/website-formats.tsv").open(encoding="utf-8", newline="") as file:
        patterns = sorted({row["pattern"] for row in csv.DictReader(file, delimiter="\t")})
    for i, pattern in enumerate(patterns):
        if pattern in (".env", ".gitignore") or "*" in pattern:
            filename = pattern.replace("*", "fixture")
        elif pattern.startswith("."):
            filename = "simulation" + pattern.replace("<number>", "27")
        else:
            filename = pattern
        payload = bytes(range(256)) + str(i).encode() + b"\r\n\x00"
        if filename == ".gitignore":
            payload = b"# Trunk format fixture\n"
        elif filename.startswith(".env"):
            payload = b"SIMULATION_INPUT=fixture\n"
        corpus[f"formats/{i:03}/{filename}"] = payload
    # These authored inputs exercise the repository and the native tools' file conventions.
    real = [
        "docs/simulation/examples/native-project/filter.kicad_sch",
        "_front/engacademy-fe/tests/fixtures/pcbjam-rlc.kicad_pcb",
        "docs/simulation/examples/editor-tests/simple-clocked-register/simple-clocked-register.sv",
        "docs/materials-tools/assembly-evidence/block.step",
        "_front/engacademy-fe/tests/fixtures/mechanical/Bracket.dxf",
        "docs/materials-tools/selection/sources/elastic-phases.csv",
    ]
    for name in real:
        corpus["authored/" + Path(name).name] = (site / name).read_bytes()
    for named in ("flange.obj","plate.eacad.json","filter.easim.json","drive.vcd"):
        corpus["authored/" + named] = (ROOT / "examples/compare/main" / named).read_bytes()

    client.app.dependency_overrides.pop(get_current_active_user)
    isolated = {key:value for key,value in os.environ.items() if not key.startswith("GIT_")}
    isolated.update(TRUNK_TOKEN=create_access_token({"sub":"user1"}),GIT_TERMINAL_PROMPT="0",
                    GIT_CONFIG_NOSYSTEM="1",GIT_CONFIG_GLOBAL=os.devnull,
                    XDG_DATA_HOME=str(tmp_path/"data"),LOCALAPPDATA=str(tmp_path/"data"))
    def run(cwd, *args):
        proc = subprocess.run(args, cwd=cwd, env=isolated, capture_output=True, timeout=90)
        assert proc.returncode == 0, proc.stderr.decode(errors="replace")
        return proc.stdout.decode(errors="replace").strip()

    with http_server(client.app) as base:
        isolated["TRUNK_API_URL"] = base
        sender, receiver = tmp_path/"sender",tmp_path/"receiver"
        sender.mkdir()
        run(sender,cli,"init")
        run(sender,cli,"identity","engacademi","admin@engacademi.org")
        for key in ("GIT_AUTHOR_IDENT","GIT_COMMITTER_IDENT"):
            assert run(sender,"git","var",key).startswith("engacademi <admin@engacademi.org> ")
        run(sender,"git","config","--local","credential.username","engacademi")
        run(sender,cli,"link",base,website_project["slug"])
        for name,data in corpus.items():
            target=sender/name
            target.parent.mkdir(parents=True,exist_ok=True)
            target.write_bytes(data)
        run(sender,cli,"commit","-m","Version all website format families")
        run(sender,cli,"push")
        run(tmp_path,cli,"clone",website_project["slug"],str(receiver))
        for name,data in corpus.items():
            assert (receiver/name).read_bytes() == data, name
        original_id=run(receiver,"git","rev-parse","HEAD")
        for name in ("authored/plate.eacad.json","authored/flange.obj","authored/filter.easim.json"):
            (sender/name).write_bytes((ROOT/"examples/compare/wide-bore"/Path(name).name).read_bytes())
        run(sender,cli,"commit","-m","Revise design inputs")
        run(sender,cli,"push")
        run(receiver,cli,"pull")
        for index,name in enumerate(("authored/plate.eacad.json","authored/flange.obj","authored/filter.easim.json")):
            restored=tmp_path/f"revision-{index}.bin"
            run(receiver,cli,"export-file",original_id,name,"--output",str(restored))
            assert restored.read_bytes() == corpus[name]
            assert (receiver/name).read_bytes() == (sender/name).read_bytes() != corpus[name]
    print(f"{len(patterns)} catalog filename patterns and {len(real)+4} authored fixtures round-tripped; three old revisions exported.")
