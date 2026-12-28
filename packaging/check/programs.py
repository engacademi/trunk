"""What the built programs need from a computer, and what is in them:

    programs.py linux FOLDER GLIBC     only the C library, and none newer than GLIBC
    programs.py windows FOLDER         only parts of Windows, an icon, the version, and the right kind of window
"""
from pathlib import Path
import re
import subprocess
import sys

# Parts of every Windows 10. A library of the compiler's in this list would be missing on other computers.
WINDOWS = {
    "advapi32", "bcrypt", "bcryptprimitives", "combase", "comctl32", "comdlg32", "crypt32", "dwmapi", "gdi32", "imm32", "iphlpapi",
    "kernel32", "msvcrt", "ntdll", "ole32", "oleaut32", "opengl32", "propsys", "secur32", "shell32", "shlwapi", "user32",
    "userenv", "uxtheme", "uiautomationcore", "winhttp", "winmm", "ws2_32",
}
LINUX = {"libc.so.6", "libm.so.6", "libdl.so.2", "libpthread.so.0", "librt.so.1", "libutil.so.1", "ld-linux-x86-64.so.2"}


def run(*command):
    return subprocess.check_output(command, text=True, errors="replace")


def linux(path, glibc):
    about = run("objdump", "-p", path)
    needed = set(re.findall(r"NEEDED\s+(\S+)", about))
    versions = {tuple(map(int, number.split("."))) for number in re.findall(r"GLIBC_([\d.]+)", about)}
    print(f"{path.name}: needs {', '.join(sorted(needed))}, glibc {'.'.join(map(str, max(versions)))}")
    assert needed <= LINUX, f"{needed - LINUX} may be missing on other computers"
    assert max(versions) <= tuple(map(int, glibc.split("."))), "it needs a newer glibc"


def windows(path):
    about = run("x86_64-w64-mingw32-objdump", "-p", path)
    needed = {name.lower().removesuffix(".dll") for name in re.findall(r"DLL Name: (\S+)", about)}
    print(f"{path.name}: needs {', '.join(sorted(needed))}")
    unknown = {name for name in needed - WINDOWS if not name.startswith("api-ms-win-")}
    assert not unknown, f"{unknown} may be missing on other computers"
    kind = re.search(r"Subsystem\s+\S+\s+\((.*?)\)", about)[1]
    assert kind == ("Windows GUI" if path.stem == "trunk-gui" else "Windows CUI"), kind
    for flag in ("HIGH_ENTROPY_VA", "DYNAMIC_BASE", "NX_COMPAT"):
        assert flag in about, f"it is built without {flag}"
    data = path.read_bytes()
    for text in ("Eng Academi", "ProductVersion", "OriginalFilename"):
        assert text.encode("utf-16-le") in data, f"no {text} in it"
    assert b"PerMonitorV2" in data and data.count(b"\x89PNG") >= 9, "no manifest or icon in it"


if __name__ == "__main__":
    kind, folder, *rest = sys.argv[1:]
    for path in sorted(Path(folder).iterdir()):
        {"linux": linux, "windows": windows}[kind](path, *rest)
