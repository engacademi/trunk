"""Tries the Windows packages in Wine as people use them:   windows.py VERSION PACKAGES TESTING PICTURES

PACKAGES has the installer and the ZIP. TESTING has the same programs with development-api, which can sign in at a
service on this computer. Wine shows that the programs start, that the installer does what it says, and that files,
registry, credentials and network work through Windows' own functions. It cannot show what SmartScreen, a virus scanner
or a graphics driver of a real computer says.
"""
import hashlib
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time
import zipfile

from common import HERE, Screen, Service

FOLDER = r"Programs\Eng Academi\Trunk"
LISTED = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\Eng Academi Trunk"


class Windows:
    def __init__(self, room, screen):
        self.env = {"PATH": "/usr/bin:/bin", "HOME": str(room), "WINEPREFIX": str(room / "wine"), "WINEDEBUG": "-all",
                    "WINEDLLOVERRIDES": "mscoree,mshtml=", "LANG": "C.UTF-8", "DISPLAY": screen.name, "LIBGL_ALWAYS_SOFTWARE": "1"}
        subprocess.run(["wineboot", "-i"], env=self.env, check=True, capture_output=True, timeout=300)
        self.wait()
        self.local = self.unix(self.run("cmd", "/c", "echo %LOCALAPPDATA%").strip())
        self.roaming = self.unix(self.run("cmd", "/c", "echo %APPDATA%").strip())

    def run(self, *command, code=0, **more):
        done = subprocess.run(["wine", *map(str, command)], env=self.env | more, stdin=subprocess.DEVNULL, capture_output=True,
                              text=True, timeout=300)
        assert done.returncode == code, f"{command} ended with {done.returncode}:\n{done.stdout}\n{done.stderr[-2000:]}"
        return done.stdout.replace("\r", "")

    def start(self, *command):
        return subprocess.Popen(["wine", *map(str, command)], env=self.env, stdin=subprocess.DEVNULL,
                                stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)

    def wait(self):
        """Until every program in this Windows has ended."""
        subprocess.run(["wineserver", "-w"], env=self.env, check=True, timeout=300)

    def unix(self, path):
        return Path(subprocess.check_output(["winepath", "-u", path], env=self.env, text=True, stderr=subprocess.DEVNULL).strip())

    def value(self, key, name):
        """The type and the text of a value in the registry."""
        done = subprocess.run(["wine", "reg", "query", key, "/v", name], env=self.env, capture_output=True, text=True, timeout=60)
        for line in done.stdout.splitlines():
            if line.strip().lower().startswith(name.lower() + "    "):
                return tuple(line.strip()[len(name):].split(None, 1))

    def shortcut(self, name):
        return self.roaming / "Microsoft/Windows/Start Menu/Programs" / name


def sums(folder):
    return {path.name: hashlib.sha256(path.read_bytes()).hexdigest() for path in folder.iterdir() if path.suffix == ".exe"}


def workflow(windows, version, *program, **more):
    done = subprocess.run(["sh", HERE / "workflow.sh", version, "wine", *program], env=windows.env | more, text=True,
                          stdin=subprocess.DEVNULL, capture_output=True, timeout=900)
    assert done.returncode == 0, done.stdout + done.stderr
    print("   ", done.stdout.strip().replace("\n", "\n    "))


def installer(windows, screen, version, setup, testing, service, pictures):
    say = lambda words: print(f"  {words}", flush=True)
    folder = windows.local / FOLDER.replace("\\", "/")

    # A computer with Trunk 0.5 on it, whose owner has a PATH of more than 1,024 characters.
    others = r"%USERPROFILE%\tools;" + ";".join(rf"C:\Tools\number {number}\bin" for number in range(60))
    old = folder / "0.5.1"
    (old / "examples").mkdir(parents=True)
    (old / "trunk.exe").write_bytes(b"old")
    (old / "examples/mine.txt").write_text("somebody's work")
    windows.shortcut("Eng Academi Trunk.lnk").write_bytes(b"old")
    home = windows.run("cmd", "/c", "echo %LOCALAPPDATA%").strip() + "\\" + FOLDER
    windows.run("reg", "add", r"HKCU\Environment", "/v", "Path", "/t", "REG_EXPAND_SZ", "/d", rf"{home}\0.5.1;{others}", "/f")

    windows.run(setup, "/S")
    assert set(sums(folder)) == {"trunk.exe", "trunk-gui.exe", "uninstall-trunk.exe"}, sums(folder)
    assert windows.value(r"HKCU\Environment", "Path") == ("REG_EXPAND_SZ", f"{others};{home}"), windows.value(r"HKCU\Environment", "Path")
    assert not (old / "trunk.exe").exists() and (old / "examples/mine.txt").exists()
    assert windows.shortcut("Trunk.lnk").exists() and not windows.shortcut("Eng Academi Trunk.lnk").exists()
    assert windows.value(LISTED, "DisplayVersion")[1] == version
    windows.run(home + r"\uninstall-trunk.exe", "/S")
    windows.wait()
    assert windows.value(r"HKCU\Environment", "Path") == ("REG_EXPAND_SZ", others)
    say(f"installed over Trunk 0.5 without a question and removed again, and a PATH of {len(others):,} characters is whole")

    # Wine gives no program a PATH of that length, so it goes on with a short one.
    others = r"C:\Tools"
    windows.run("reg", "add", r"HKCU\Environment", "/v", "Path", "/t", "REG_EXPAND_SZ", "/d", others, "/f")
    windows.run(setup, "/S")
    assert windows.run("trunk.exe", "--version") == f"trunk {version}\n"
    workflow(windows, version, "trunk.exe")

    app = windows.start("trunk-gui.exe")
    screen.wait_for("^Trunk$")
    screen.picture(pictures / "windows-app.png")
    first = sums(folder)
    windows.run(setup, "/S")
    assert app.poll() is None and screen.windows("^Trunk$"), "the open app did not survive the update"
    assert sums(folder) == first and windows.value(r"HKCU\Environment", "Path")[1] == f"{others};{home}"
    kept = [path.name for path in (folder / "old").glob("*")]
    say(f"updated while the app was open, which goes on with the program it has ({', '.join(kept) or 'Wine replaced it at once'})")

    windows.run(home + r"\uninstall-trunk.exe", "/S")
    time.sleep(5)
    assert app.poll() is None and set(sums(folder)) == set(first), "an open app may not lose its files"
    say("does not remove an app that is open")
    windows.run("taskkill", "/im", "trunk-gui.exe")
    app.wait(30)
    windows.wait()
    windows.run(setup, "/S")
    assert not (folder / "old").exists()

    engine = windows.local / "Eng Academi/Trunk/solidcraft-0.42.0"
    engine.mkdir(parents=True)
    (engine / "solidcraft-cli.exe").write_bytes(b"large")
    settings = windows.local / "Eng Academi/Trunk/desktop.json"
    assert settings.exists(), "the app has saved its settings"
    windows.run(home + r"\uninstall-trunk.exe", "/S")
    windows.wait()
    assert [path.name for path in folder.iterdir()] == ["0.5.1"], list(folder.iterdir())
    assert windows.value(r"HKCU\Environment", "Path") == ("REG_EXPAND_SZ", others)
    assert not windows.shortcut("Trunk.lnk").exists() and windows.value(LISTED, "DisplayName") is None
    assert not engine.exists() and settings.exists()
    say("removed: programs, PATH, Start menu and 3D converter are gone, settings stay")

    # In a folder of one's own choice, then with the programs that can talk to the service of the tests.
    # The folder has no quotes, which only a command line as a whole can have.
    program = "Z:" + str(setup.resolve()).replace("/", "\\")
    windows.run("cmd", "/c", rf"start /wait {program} /S /D=C:\Lab tools\Trunk")
    windows.wait()
    chosen = windows.unix(r"C:\Lab tools\Trunk")
    # Somebody had a folder there already, and one inside it with the name that an update uses.
    (chosen / "old").mkdir()
    (chosen / "old/thesis.txt").write_text("not ours either")
    (chosen / "old/trunk-12345.exe").write_bytes(b"left by an update")
    windows.run("cmd", "/c", rf"start /wait {program} /S /D=C:\Lab tools\Trunk")
    windows.wait()
    assert [path.name for path in (chosen / "old").iterdir()] == ["thesis.txt"], list((chosen / "old").iterdir())
    assert windows.value(r"HKCU\Environment", "Path")[1].endswith(r";C:\Lab tools\Trunk")
    (chosen / "notes.txt").write_text("not ours")
    for name in ("trunk.exe", "trunk-gui.exe"):
        shutil.copyfile(testing / name, chosen / name)
    workflow(windows, version, "trunk.exe", SERVICE=service.address)
    windows.run(r"C:\Lab tools\Trunk\uninstall-trunk.exe", "/S")
    windows.wait()
    assert sorted(str(path.relative_to(chosen)) for path in chosen.rglob("*")) == ["notes.txt", "old", "old/thesis.txt"]
    say("in another folder too, and what else is in that folder stays, also in one that is called old")
    windows.run("reg", "delete", r"HKCU\Environment", "/v", "Path", "/f")
    windows.run(setup, "/S")
    windows.run(home + r"\uninstall-trunk.exe", "/S")
    windows.wait()
    assert windows.value(r"HKCU\Environment", "Path") is None


def portable(windows, version, package, installed):
    place = windows.unix("C:\\") / "stick"
    with zipfile.ZipFile(package) as archive:
        assert archive.testzip() is None
        archive.extractall(place)
    folder = next(place.iterdir())
    assert sums(folder) == installed, "the ZIP and the installer have different programs"
    program = "C:/stick/" + folder.name + "/trunk.exe"
    assert windows.run(program, "--version") == f"trunk {version}\n"
    workflow(windows, version, program)


def main():
    version, packages, testing, pictures = sys.argv[1], *map(Path, sys.argv[2:])
    pictures.mkdir(parents=True, exist_ok=True)
    setup = packages / f"trunk-{version}-windows-x86_64-setup.exe"
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as room, Screen() as screen, Service() as service:
        windows = Windows(Path(room), screen)
        try:
            print("Installer", flush=True)
            installer(windows, screen, version, setup, testing, service, pictures)
            print("ZIP", flush=True)
            windows.run(setup, "/S")
            installed = {name: sum for name, sum in sums(windows.local / FOLDER.replace("\\", "/")).items() if name != "uninstall-trunk.exe"}
            portable(windows, version, packages / f"trunk-{version}-windows-x86_64.zip", installed)
        finally:
            subprocess.run(["wineserver", "-k"], env=windows.env)


if __name__ == "__main__":
    main()
