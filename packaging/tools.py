"""Fetches the build tools that distributions do not have, checks them, and prints the folder of their programs.

Each is one file from its official release, pinned by its SHA-256. They are kept in ~/.cache/trunk-release, or in
TRUNK_TOOLS, and are used only by packaging/release.sh.
"""
import hashlib
import os
from pathlib import Path
import platform
import shutil
import sys
import tempfile
import urllib.request
import zipfile

PYPI = "https://files.pythonhosted.org/packages/"
GITHUB = "https://github.com/"
# Name: address, SHA-256, and the program in the archive that gets a place in bin. Without one it stays a single file.
TOOLS = {
    # The C compiler and linker for Linux: it links against an old glibc on any distribution.
    "ziglang-0.15.2": (
        PYPI + "db/81/f9f5c7fd68d80b8edff2a641a1c95ac4125356387d298374227040b8e1e8/ziglang-0.15.2-py3-none-"
        "manylinux_2_12_x86_64.manylinux2010_x86_64.musllinux_1_1_x86_64.whl",
        "806316453d1ede7174ed3fefb8e5348154629089c3bb5fe812dfd0e172fac130", "ziglang/zig"),
    # Lets Cargo use it.
    "cargo-zigbuild-0.25.1": (
        PYPI + "42/67/e710130e2dee4b73f6016585025eb41aa6076cd68cd20a5bc6ea3ce97a92/cargo_zigbuild-0.25.1-py3-none-"
        "manylinux1_x86_64.manylinux_2_5_x86_64.whl",
        "629980ec64a07528b21e0493efe88780fe7faec40a473e25fcbfcff65261b76d",
        "cargo_zigbuild-0.25.1.data/scripts/cargo-zigbuild"),
    # The first part of every AppImage, which opens the rest.
    "runtime-x86_64": (
        GITHUB + "AppImage/type2-runtime/releases/download/20251108/runtime-x86_64",
        "2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d", None),
    # Signs Windows programs on Linux.
    "jsign-7.5.jar": (
        GITHUB + "ebourg/jsign/releases/download/7.5/jsign-7.5.jar",
        "602a51c3545a6dc4fb99bd2ea7152b26d1345916d0c93ddfbd5936cb735af91c", None),
    # Git for Windows, which the tests of the Windows build call in Wine.
    "mingit-2.56.1": (
        GITHUB + "git-for-windows/git/releases/download/v2.56.1.windows.1/MinGit-2.56.1-64-bit.zip",
        "4a92850b6e917da4fd010669b614b55dccf5b0ec333a534cc4be4700dfefdafd", "cmd/git.exe"),
}


def folder():
    chosen = os.environ.get("TRUNK_TOOLS")
    return Path(chosen) if chosen else Path.home() / ".cache/trunk-release"


def fetch(url, sha256, destination):
    """Nothing takes its place in `destination` before its checksum is right."""
    digest = hashlib.sha256()
    with tempfile.NamedTemporaryFile(dir=destination.parent) as part:
        with urllib.request.urlopen(url, timeout=60) as answer:
            while piece := answer.read(1 << 20):
                digest.update(piece)
                part.write(piece)
        part.flush()
        if digest.hexdigest() != sha256:
            sys.exit(f"{url} is not the file that packaging/tools.py expects (SHA-256 {digest.hexdigest()}).")
        shutil.copyfile(part.name, destination)


def install(home, name, url, sha256, inside):
    place = home / name
    if place.exists():
        return
    print(f"Getting {name}.", file=sys.stderr)
    home.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=home) as room:
        file = Path(room) / "download"
        fetch(url, sha256, file)
        if inside:
            made = Path(room) / "made"
            with zipfile.ZipFile(file) as archive:
                archive.extractall(made)
            program = made / inside
            program.chmod(0o755)
            (home / "bin").mkdir(exist_ok=True)
            link = home / "bin" / program.name
            link.unlink(missing_ok=True)
            link.symlink_to(Path("..") / name / inside)
            made.rename(place)
        else:
            file.rename(place)


def main():
    if platform.machine() != "x86_64":
        sys.exit(f"Packages are made on an x86-64 computer. This one is {platform.machine()}.")
    home = folder().resolve()
    for name, about in TOOLS.items():
        install(home, name, *about)
    print(home)


if __name__ == "__main__":
    main()
