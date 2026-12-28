"""Packs SolidCraft's command line program for Trunk:   engine.py OUTPUT

Trunk runs one program of SolidCraft, which makes STEP and other files from 3D models. The official archives have the
whole CAD application beside it and are three times as large. These have the program, its licences and nothing else,
every file byte for byte the official one. They lie on a release of Trunk, and crates/files/src/engine.rs knows their
size and SHA-256. This only has to run again for another version of SolidCraft.
"""
import hashlib
import io
from pathlib import Path
import re
import subprocess
import sys
import tarfile
import zipfile

import packages
import tools

ROOT = Path(__file__).resolve().parent.parent
FOLDER = "solidcraft-0.42.0"
PROGRAMS = ("solidcraft-cli", "solidcraft-cli.exe")
LICENCES = ("LICENSE-APACHE", "LICENSE-MIT", "NOTICE", "THIRD-PARTY-LICENSES.txt")
WHEN = 1794614400  # 14 November 2026, when SolidCraft 0.42.0 was released
ABOUT = """This is solidcraft-cli, the command line program of SolidCraft 0.42.0, with its licences. SolidCraft is made by the
SolidCraft contributors and is not a part of Trunk: https://github.com/tangency-labs/solidcraft

Eng Academi packed it for Trunk, which runs it to make STEP and other files from 3D models. Nothing in it is changed.
Every file is the one in the official release, from this archive:

{url}
SHA-256 {sha256}
"""


def pinned():
    """What the client knows of each archive: address, name, size, SHA-256."""
    source = (ROOT / "crates/files/src/engine.rs").read_text()
    places = dict(re.findall(r'const (OFFICIAL|SMALL): &str =\s*"([^"]+)";', source))
    found = re.findall(r'Package \{\s*from: (\w+),\s*file: "([^"]+)",\s*size: ([\d_]+),\s*sha256: "(\w*)",', source)
    return [(places[place], file, int(size.replace("_", "")), sha256) for place, file, size, sha256 in found]


def wanted(archive):
    """The program and its licences in an official archive."""
    if archive.name.endswith(".zip"):
        with zipfile.ZipFile(archive) as content:
            entries = {Path(name).name: name for name in content.namelist()}
            return {name: content.read(entries[name]) for name in (*PROGRAMS, *LICENCES) if name in entries}
    with tarfile.open(archive) as content:
        entries = {Path(entry.name).name: entry for entry in content if entry.isfile()}
        return {name: content.extractfile(entries[name]).read() for name in (*PROGRAMS, *LICENCES) if name in entries}


def main():
    output, known = Path(sys.argv[1]), pinned()
    output.mkdir(parents=True, exist_ok=True)
    changed = False
    for system in ("linux-x86_64", "windows-x"):
        (url, name, _, sha256), small = [next(row for row in known if system in row[1] and (".tar.zst" in row[1]) == kind)
                                         for kind in (False, True)]
        official = tools.folder() / name
        if not official.exists():
            print(f"Getting {name}.", flush=True)
            tools.fetch(url + name, sha256, official)
        assert hashlib.sha256(official.read_bytes()).hexdigest() == sha256, f"{official} is not the official archive"
        files = wanted(official)
        assert len(files) == 1 + len(LICENCES), f"{name} has only {list(files)}"
        about = ABOUT.format(url=url + name, sha256=sha256).encode()
        packages.WHEN = WHEN
        content = packages.tar([packages.File(name, data, 0o755 if name in PROGRAMS else 0o644) for name, data in files.items()]
                               + [packages.File("NOTICE-TRUNK.txt", about)], FOLDER + "/")
        packed = packages.packed(content, "zstd", "-19", "--long=27", "-T1", "-q", "-c")
        path = output / small[1]
        path.write_bytes(packed)

        with tarfile.open(fileobj=io.BytesIO(subprocess.check_output(["zstd", "-dc", path]))) as again:
            for name, data in files.items():
                assert again.extractfile(f"{FOLDER}/{name}").read() == data, f"{name} is not the official file"
        size, sum = len(packed), hashlib.sha256(packed).hexdigest()
        print(f"{path.name}: {size:,} bytes instead of {official.stat().st_size:,}, SHA-256 {sum}. Every file is the official one.")
        changed |= (size, sum) != small[2:]
    if changed:
        sys.exit("crates/files/src/engine.rs knows another size or SHA-256. If these archives are right, write theirs there.")


if __name__ == "__main__":
    main()
