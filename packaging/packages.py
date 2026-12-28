"""Makes the packages of a release from the built programs.

    packages.py linux   PROGRAMS NOTICES OUTPUT     tarball, .deb and AppImage
    packages.py windows PROGRAMS NOTICES OUTPUT     ZIP and installer
    packages.py announce OUTPUT                     SHA256SUMS and latest.json, from the files in OUTPUT
    packages.py published LATEST.JSON               downloads what the list offers, and compares it

The same programs give the same files: every date is SOURCE_DATE_EPOCH, every list is sorted, every owner is root, and
gzip and xz compress. The compression inside Python differs from one computer to the next.
"""
from dataclasses import dataclass
import datetime
import hashlib
import io
import json
import os
from pathlib import Path
import re
import struct
import subprocess
import sys
import tarfile
import tempfile
import urllib.request
import zlib

import tools

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
WHEN = int(os.environ.get("SOURCE_DATE_EPOCH", 0))
RELEASES = "https://github.com/engacademi/trunk/releases"
# What the website offers, in its order. It translates the labels and notes, so change them there as well.
DOWNLOADS = [
    ("windows", "Installer", "For Windows 10 and 11. Needs no administrator rights.", "trunk-{}-windows-x86_64-setup.exe"),
    ("windows", "ZIP, without installing", "", "trunk-{}-windows-x86_64.zip"),
    ("linux", "AppImage", "For most distributions. Make it executable, then open it.", "trunk-{}-linux-x86_64.AppImage"),
    ("linux", "Debian and Ubuntu package", "", "trunk_{}_amd64.deb"),
    ("linux", "Archive with both programs", "", "trunk-{}-linux-x86_64.tar.gz"),
]


def version():
    return re.search(r'\[workspace\.package\]\nversion = "([^"]+)"', (ROOT / "Cargo.toml").read_text())[1]


@dataclass
class File:
    name: str
    data: bytes
    mode: int = 0o644


def program(folder, name, place):
    return File(place + name, (Path(folder) / name).read_bytes(), 0o755)


def icons(place):
    """The pictures inside the Windows icon are PNG files of every usual size."""
    icon = (ROOT / "assets/brand/mark.ico").read_bytes()
    count = struct.unpack_from("<H", icon, 4)[0]
    for index in range(count):
        width, *_, size, offset = struct.unpack_from("<BBBBHHII", icon, 6 + 16 * index)
        picture = icon[offset:offset + size]
        if not picture.startswith(b"\x89PNG"):
            sys.exit("mark.ico has a picture that is no PNG.")
        side = width or 256
        yield File(f"{place}{side}x{side}/apps/trunk.png", picture)


def shared(programs, notices, documents):
    """Programs, desktop entry, icons, completions and documents, below /usr or ~/.local."""
    completions = ROOT / "src/completions"
    return [
        program(programs, "trunk", "bin/"),
        program(programs, "trunk-gui", "bin/"),
        File("share/applications/trunk.desktop", (HERE / "linux/trunk.desktop").read_bytes()),
        *icons("share/icons/hicolor/"),
        File("share/bash-completion/completions/trunk", (completions / "trunk.bash").read_bytes()),
        File("share/fish/vendor_completions.d/trunk.fish", (completions / "trunk.fish").read_bytes()),
        File("share/zsh/site-functions/_trunk", (completions / "trunk.zsh").read_bytes()),
        *(File(documents + path.name, path.read_bytes()) for path in sorted(Path(notices).iterdir())),
    ]


def tar(files, prefix=""):
    """Every folder before what is in it, all owned by root."""
    out, folders = io.BytesIO(), set()

    def add(name, kind, mode, data=b""):
        entry = tarfile.TarInfo(prefix + name)
        entry.type, entry.mode, entry.mtime, entry.size = kind, mode, WHEN, len(data)
        entry.uname = entry.gname = "root"
        archive.addfile(entry, io.BytesIO(data))

    with tarfile.open(fileobj=out, mode="w", format=tarfile.GNU_FORMAT) as archive:
        for file in sorted(files, key=lambda file: file.name):
            for folder in reversed(Path(file.name).parents[:-1]):
                if folder not in folders:
                    folders.add(folder)
                    add(str(folder), tarfile.DIRTYPE, 0o755)
            add(file.name, tarfile.REGTYPE, file.mode, file.data)
    return out.getvalue()


def packed(data, *program):
    return subprocess.run(program, input=data, stdout=subprocess.PIPE, check=True).stdout


def tarball(path, files):
    path.write_bytes(packed(tar(files, path.name.removesuffix(".tar.gz") + "/"), "gzip", "-9n"))


def zip_file(path, files):
    """What gzip makes, without its own head and end, is what a ZIP holds."""
    when = datetime.datetime.fromtimestamp(WHEN, datetime.timezone.utc)
    date = (when.year - 1980) << 9 | when.month << 5 | when.day
    time = when.hour << 11 | when.minute << 5 | when.second // 2
    out, table = bytearray(), bytearray()
    for file in files:
        name, data = file.name.encode("ascii"), packed(file.data, "gzip", "-9n")[10:-8]
        about = struct.pack("<HHHHHIIIHH", 20, 0, 8, time, date, zlib.crc32(file.data), len(data), len(file.data), len(name), 0)
        # Made by a Unix, which has a mode for each file.
        table += b"PK\1\2" + struct.pack("<H", 3 << 8 | 20) + about + struct.pack("<HHHII", 0, 0, 0, (0o100000 | file.mode) << 16, len(out)) + name
        out += b"PK\3\4" + about + name + data
    end = struct.pack("<HHHHIIH", 0, 0, len(files), len(files), len(table), len(out), 0)
    path.write_bytes(out + table + b"PK\5\6" + end)


def deb(path, files, number):
    """An archive of ar with a version, the description, and the files."""
    size = sum(len(file.data) for file in files)
    control = (HERE / "linux/control").read_text().format(version=number, size=size // 1024)
    sums = "".join(f"{hashlib.md5(file.data).hexdigest()}  {file.name}\n" for file in sorted(files, key=lambda file: file.name))
    about = [File("control", control.encode()), File("md5sums", sums.encode())]
    pack = lambda content: packed(tar(content, "./"), "xz", "-9e", "-T1")
    with path.open("wb") as out:
        out.write(b"!<arch>\n")
        for name, data in (("debian-binary", b"2.0\n"), ("control.tar.xz", pack(about)), ("data.tar.xz", pack(files))):
            out.write(f"{name:<16}{WHEN:<12}{0:<6}{0:<6}{'100644':<8}{len(data):<10}`\n".encode())
            out.write(data + b"\n" * (len(data) % 2))


def appimage(path, files):
    """The runtime that opens it, and a file system with the programs."""
    with tempfile.TemporaryDirectory() as room:
        content, packed = Path(room) / "content", Path(room) / "packed"
        for file in files:
            place = content / file.name
            place.parent.mkdir(parents=True, exist_ok=True)
            place.write_bytes(file.data)
            place.chmod(file.mode)
        for folder in [content, *(place for place in content.rglob("*") if place.is_dir())]:
            folder.chmod(0o755)
        # It gives everything the date in SOURCE_DATE_EPOCH.
        subprocess.run(["mksquashfs", content, packed, "-quiet", "-no-progress", "-all-root", "-no-xattrs",
                        "-comp", "zstd", "-Xcompression-level", "22"], check=True)
        path.write_bytes((tools.folder() / "runtime-x86_64").read_bytes() + packed.read_bytes())
    path.chmod(0o755)


def linux(programs, notices, output):
    number = version()
    readme = File("README.txt", (HERE / "linux/README.txt").read_bytes())
    tarball(output / f"trunk-{number}-linux-x86_64.tar.gz", [*shared(programs, notices, "share/doc/trunk/"), readme])

    files = [File("usr/" + file.name.replace("zsh/site-functions", "zsh/vendor-completions"), file.data, file.mode)
             for file in shared(programs, notices, "share/doc/trunk/")]
    # Debian looks for the licences under this name.
    files.append(File("usr/share/doc/trunk/copyright", (HERE / "linux/copyright").read_bytes()))
    deb(output / f"trunk_{number}_amd64.deb", files, number)

    files = [File("usr/" + file.name, file.data, file.mode) for file in shared(programs, notices, "share/doc/trunk/")]
    picture = next(file.data for file in files if file.name.endswith("/256x256/apps/trunk.png"))
    appimage(output / f"trunk-{number}-linux-x86_64.AppImage", [
        *files,
        File("AppRun", (HERE / "linux/AppRun").read_bytes(), 0o755),
        File("trunk.desktop", (HERE / "linux/trunk.desktop").read_bytes()),
        File("trunk.png", picture),
        File(".DirIcon", picture),
    ])


def windows(programs, notices, output):
    number = version()
    documents = [File(path.name, path.read_bytes()) for path in sorted(Path(notices).iterdir())]
    files = [program(programs, "trunk.exe", ""), program(programs, "trunk-gui.exe", ""),
             File("README.txt", (HERE / "windows/README.txt").read_bytes().replace(b"\n", b"\r\n")), *documents]
    folder = f"trunk-{number}-windows-x86_64"
    zip_file(output / f"{folder}.zip", [File(f"{folder}/{file.name}", file.data, file.mode) for file in files])
    # The uninstaller comes to be inside of the installer, so makensis has it signed.
    signed = [f"-DSIGN={os.environ['TRUNK_SIGN']}"] if os.environ.get("TRUNK_SIGN") else []
    subprocess.run(["makensis", "-V2", "-NOCD", *signed, f"-DVERSION={number}", f"-DPROGRAMS={Path(programs).resolve()}",
                    f"-DNOTICES={Path(notices).resolve()}", f"-DOUTPUT={output.resolve() / f'{folder}-setup.exe'}",
                    HERE / "windows/setup.nsi"], check=True, cwd=ROOT)


def announce(output):
    """What the website and `trunk update` read. The files themselves belong on the GitHub release of this version."""
    number, downloads, sums = version(), [], []
    for system, label, note, name in DOWNLOADS:
        path = output / name.format(number)
        data = path.read_bytes()
        sum = hashlib.sha256(data).hexdigest()
        downloads.append({"system": system, "label": label, "note": note, "url": f"{RELEASES}/download/v{number}/{path.name}",
                          "size": len(data), "sha256": sum})
        sums.append(f"{sum}  {path.name}\n")
    # The small archives of the 3D engine are on a release too, when they are new.
    sums += [f"{hashlib.sha256(path.read_bytes()).hexdigest()}  {path.name}\n" for path in sorted(output.glob("solidcraft-cli-*"))]
    (output / "SHA256SUMS").write_text("".join(sums))
    about = {"version": number, "date": datetime.datetime.fromtimestamp(WHEN, datetime.timezone.utc).date().isoformat(),
             "notes": f"{RELEASES}/tag/v{number}"}
    rows = ",\n".join("    " + json.dumps(row, ensure_ascii=False).replace("{", "{ ", 1)[:-1] + " }" for row in downloads)
    head = json.dumps(about, indent=2)[:-2]
    text = f'{head},\n  "downloads": [\n{rows}\n  ]\n}}\n'
    assert json.loads(text) == {**about, "downloads": downloads}
    (output / "latest.json").write_text(text)
    print("".join(sums), end="")


def published(latest):
    for file in json.loads(latest.read_text())["downloads"]:
        digest, size = hashlib.sha256(), 0
        with urllib.request.urlopen(file["url"], timeout=60) as answer:
            while piece := answer.read(1 << 20):
                digest.update(piece)
                size += len(piece)
        if (size, digest.hexdigest()) != (file["size"], file["sha256"]):
            sys.exit(f"{file['url']} is not the file in {latest}: {size} bytes, SHA-256 {digest.hexdigest()}")
        print(f"as announced: {file['url']}")


if __name__ == "__main__":
    what, *folders = sys.argv[1:]
    {"linux": linux, "windows": windows, "announce": announce, "published": published}[what](*folders[:-1], Path(folders[-1]))
