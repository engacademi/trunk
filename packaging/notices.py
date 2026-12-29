"""Writes Trunk's licence and those of everything that the programs contain:  notices.py TARGET FOLDER

Every crate that Cargo links for TARGET, the C libraries inside them, the fonts, and what the compiler adds. It stops
when a new dependency comes without its licence, so that somebody looks at it.
"""
from collections import defaultdict
import json
from pathlib import Path
import re
import shutil
import subprocess
import sys

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
# Parts with a licence of their own inside a crate. "Cargo links it" says nothing about them.
INSIDE = {
    "epaint_default_fonts": ["fonts/OFL.txt", "fonts/UFL.txt", "fonts/Hack-Regular.txt", "fonts/emoji-icon-font-mit-license.txt"],
    "libdbus-sys": ["vendor/dbus/COPYING"],
    "libgit2-sys": ["libgit2/COPYING", "libgit2/deps/llhttp/LICENSE-MIT", "libgit2/deps/pcre2/LICENCE.md", "libgit2/deps/reftable/LICENSE"],
    "libz-sys": ["src/zlib/LICENSE"],
    "ring": ["third_party/fiat/LICENSE"],
    "rquickjs-sys": ["quickjs/LICENSE"],
    "zstd-sys": ["zstd/LICENSE"],
}
STARTS = ("license", "licence", "copyright", "copying", "unlicense", "notice")
LINE = "=" * 100


def cargo(*arguments):
    return subprocess.check_output(["cargo", *arguments], cwd=ROOT, text=True)


def linked(target):
    """What ends up in the programs, without what only helps to build them."""
    tree = cargo("tree", "--locked", "--features", "desktop", "--target", target, "--edges", "normal", "--prefix", "none",
                 "--format", "{p}")
    names = {tuple(line.split()[:2]) for line in tree.splitlines() if line}
    metadata = json.loads(cargo("metadata", "--locked", "--features", "desktop", "--format-version", "1",
                                "--filter-platform", target))
    crates = [crate for crate in metadata["packages"] if (crate["name"], "v" + crate["version"]) in names]
    trunk = next(crate for crate in crates if crate["name"] == "engacademi-trunk")
    return trunk, sorted((crate for crate in crates if crate["source"]), key=lambda crate: (crate["name"], crate["version"]))


def own_files(crate):
    folder = Path(crate["manifest_path"]).parent
    files = [path for path in sorted(folder.iterdir()) if path.is_file() and path.name.lower().startswith(STARTS)]
    if crate["license_file"] and (folder / crate["license_file"]).is_file():
        files.append(folder / crate["license_file"])
    # Where the authors leave the choice, the MIT licence: it is the shorter one, and has their names.
    choice = " OR " in crate["license"] or "/" in crate["license"] if crate["license"] else False
    mit = [path for path in files if "mit" in path.name.lower()]
    if choice and mit and " AND " not in crate["license"]:
        files = mit + [path for path in files if path.name.lower().startswith("notice")]
    return files


def texts(crates):
    """A line about each crate, and its licence texts by name. One without any has those of its repository."""
    apache = (HERE / "notices/apache-2.0.txt").read_text()
    home = lambda crate: "/".join((crate["repository"] or crate["name"]).removesuffix(".git").split("/")[:5])
    neighbours = defaultdict(list)
    for crate in crates:
        neighbours[home(crate)] += own_files(crate)
    for crate in crates:
        folder, terms = Path(crate["manifest_path"]).parent, crate["license"] or ""
        found = own_files(crate)
        if not found and "Apache-2.0" in re.split("[ /()]", terms):
            found = [apache]
        found = found or neighbours[home(crate)]
        if not found and terms not in ("BSL-1.0", "CC0-1.0"):  # These two ask for nothing beside a program.
            sys.exit(f"{crate['name']} {crate['version']} ({terms}) comes without its licence. See packaging/notices.py.")
        name = f"{crate['name']} {crate['version']}"
        found = [(name, text if isinstance(text, str) else text.read_text(errors="replace")) for text in found]
        found += [(f"{name}: {inside}", (folder / inside).read_text(errors="replace")) for inside in INSIDE.get(crate["name"], [])]
        yield f"{name}  ({terms})  {crate['repository'] or ''}".rstrip(), found


def write(target, folder):
    trunk, crates = linked(target)
    terms = (ROOT / "LICENSE.md").read_text()
    if trunk["license"] not in terms.split():
        sys.exit(f"LICENSE.md is not {trunk['license']}, which Cargo.toml names.")
    system = "Windows" if "windows" in target else "Linux"
    rust = subprocess.check_output(["rustc", "--version"], text=True).split()[1]
    lines = [f"Trunk {trunk['version']} is under the licence that follows. After it come the licences of the software that Trunk contains.",
             "", LINE, "Trunk", LINE, "", terms.strip("\n"), "", LINE, "The software that Trunk contains", LINE, "",
             f"Trunk for {system} contains the software listed here, with thanks to its authors.",
             "Their licences follow the list, each once, with the names of the parts that are under it.", ""]
    groups, first = defaultdict(list), {}
    for line, found in texts(crates):
        lines.append(line)
        for name, text in found:
            same = " ".join(text.split())
            first.setdefault(same, text)
            if name not in groups[same]:
                groups[same].append(name)
    lines.append(f"The Rust standard library {rust}  (MIT OR Apache-2.0)  see rust-library.html")
    others = {"The Podkova typeface": ROOT / "assets/brand/Podkova-OFL.txt"}
    if system == "Windows":
        others["The MinGW-w64 runtime"] = HERE / "notices/mingw-w64.txt"
    else:
        others["The runtime of the AppImage"] = HERE / "notices/appimage-runtime.txt"
    for name, path in others.items():
        lines.append(name)
        text = path.read_text()
        first[name], groups[name] = text, [name]
    for same, names in sorted(groups.items(), key=lambda group: group[1]):
        lines += ["", LINE, ", ".join(names), LINE, "", first[same].replace("\r\n", "\n").strip("\n")]
    folder.mkdir(parents=True, exist_ok=True)
    (folder / "LICENSES.txt").write_text("\n".join(lines) + "\n")
    library = Path(subprocess.check_output(["rustc", "--print", "sysroot"], text=True).strip(), "share/doc/rust/COPYRIGHT-library.html")
    shutil.copyfile(library, folder / "rust-library.html")
    print(f"{len(crates)} crates, {len(groups)} licence texts, {(folder / 'LICENSES.txt').stat().st_size // 1000} kB")


if __name__ == "__main__":
    write(sys.argv[1], Path(sys.argv[2]))
