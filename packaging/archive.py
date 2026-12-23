"""Build the portable Windows archive from Cargo's resolved release artifacts."""
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import zipfile
from demo import make_sample


def main():
    root = Path(__file__).resolve().parents[1]
    dest = Path(sys.argv[1]).resolve()
    dest.mkdir(exist_ok=True, parents=True)
    target = "x86_64-pc-windows-msvc"
    metadata = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--locked", "--features", "desktop", "--format-version", "1",
         "--filter-platform", target], cwd=root))
    release = Path(metadata["target_directory"]) / target / "release"
    main_pkg = next(p for p in metadata["packages"] if p["id"] == metadata["resolve"]["root"])
    archive = dest / ("Trunk-" + main_pkg["version"] + "-windows-x64.zip")
    with tempfile.TemporaryDirectory(dir=dest) as stage:
        temp = Path(stage) / archive.name
        sample = Path(stage) / "Mounting flange 0.5"
        make_sample(sample)
        with zipfile.ZipFile(temp, "w", compression=zipfile.ZIP_DEFLATED, strict_timestamps=False) as out:
            for binary in ("trunk.exe", "trunk-gui.exe"):
                out.write(release / binary, binary)
            out.write(root / "packaging" / "README.md", "README.md")
            out.write(root / "packaging" / "layout.md", "layout.md")
            out.write(root / "src" / "README.md", "commands.md")
            out.write(root / "REMOTE.md", "project-sync.md")
            out.write(root / "research/website-formats.tsv", "website-formats.tsv")
            out.write(root / "packaging/Install-Trunk.ps1", "Install-Trunk.ps1")
            out.write(root / "assets/brand/Podkova-OFL.txt", "notices/eng-academi-fonts/Podkova-OFL.txt")
            for path in (root / "examples").rglob("*"):
                if path.is_file() and "compare" not in path.relative_to(root / "examples").parts:
                    out.write(path, path.relative_to(root))
            for path in sorted(sample.rglob("*")):
                if path.is_file():
                    out.write(path, Path("examples") / sample.name / path.relative_to(sample))
            packages = []
            for pkg in metadata["packages"]:
                if not pkg["source"]:
                    continue
                package_dir = Path(pkg["manifest_path"]).parent
                stem = pkg["name"] + "-" + pkg["version"]
                packages.append(f"{stem} | {pkg['license']} | {', '.join(pkg['authors'])} | {pkg['repository']}")
                candidates = [p for p in package_dir.iterdir() if p.is_file() and
                              p.name.lower().startswith(("license", "licence", "copyright", "copying", "unlicense", "notice"))]
                if pkg["license_file"]:
                    candidates.append(package_dir / pkg["license_file"])
                if pkg["name"] == "epaint_default_fonts":
                    candidates.extend((package_dir / "fonts").glob("*.txt"))
                for path in sorted(set(candidates)):
                    if path.is_file() and path.is_relative_to(package_dir):
                        out.write(path, Path("notices") / stem / path.relative_to(package_dir))
            out.writestr("notices/dependencies.txt", "\n".join(sorted(packages)) + "\n")
        with zipfile.ZipFile(temp) as check:
            if check.testzip() or not all(name in check.namelist() for name in ("trunk.exe", "trunk-gui.exe", "README.md")):
                raise RuntimeError("Invalid client archive")
        os.replace(temp, archive)
    checksum = hashlib.sha256(archive.read_bytes()).hexdigest()
    (dest / (archive.name + ".sha256")).write_text(f"{checksum}  {archive.name}\n")
    print(f"{archive}  SHA-256 {checksum}")


if __name__ == "__main__":
    main()
