"""Tries the Linux packages in clean systems:   linux.py VERSION PACKAGES TESTING PICTURES

Each system is a folder that has nothing but the smallest Debian or Ubuntu, entered with chroot, so this needs root.
packaging/Dockerfile has them ready in /rooms. Elsewhere debootstrap makes them once, in ROOMS.
"""
import os
from pathlib import Path
import shutil
import signal
import subprocess
import sys
import tempfile

from common import ROOT, Screen, Service

ROOMS = Path(os.environ.get("ROOMS", Path.home() / ".cache/trunk-release/rooms"))
DEBIAN, UBUNTU = "http://deb.debian.org/debian", "http://archive.ubuntu.com/ubuntu"
SYSTEMS = {"debian-12": ("bookworm", DEBIAN), "ubuntu-22.04": ("jammy", UBUNTU), "ubuntu-20.04": ("focal", UBUNTU)}
PROXIES = {name: value for name, value in os.environ.items() if name.lower() in ("http_proxy", "https_proxy", "no_proxy")}


def clean(name):
    """The untouched system, made when it is not there."""
    room, (release, source) = ROOMS / name, SYSTEMS[name]
    if not room.exists():
        ROOMS.mkdir(parents=True, exist_ok=True)
        part = room.with_suffix(".part")
        shutil.rmtree(part, ignore_errors=True)
        subprocess.run(["debootstrap", "--variant=minbase", "--include=ca-certificates", release, part, source], check=True,
                       stdout=subprocess.DEVNULL)
        part.rename(room)
    return room


class Room:
    def __init__(self, folder, name, version, packages, testing):
        self.folder, self.version = folder / name, version
        subprocess.run(["cp", "-a", "--reflink=auto", clean(name), self.folder], check=True)
        shared = self.folder / "trunk"
        shared.mkdir()
        for package in packages.glob("trunk*"):
            shutil.copy2(package, shared)
        shutil.copytree(testing, shared / "testing")
        for part in ("packaging/check", "examples/compare"):
            shutil.copytree(ROOT / part, shared / part)
        shutil.copyfile("/etc/resolv.conf", self.folder / "etc/resolv.conf")
        for device, number in (("null", 3), ("zero", 5), ("random", 8), ("urandom", 9)):
            place = self.folder / "dev" / device
            if not place.is_char_device():
                place.unlink(missing_ok=True)
                os.mknod(place, 0o020666, os.makedev(1, number))
                place.chmod(0o666)
        self.run("root", "apt-get", "update", "-q")
        self.run("root", "useradd", "--create-home", "ada")
        # An AppImage looks for itself in /proc. Where nobody may mount that, one link does.
        proc = self.folder / "proc"
        self.mounted = subprocess.run(["mount", "-t", "proc", "proc", proc], capture_output=True).returncode == 0
        if not self.mounted:
            (proc / "self").mkdir()
            (proc / "self/exe").symlink_to("/home/ada/Trunk.AppImage")

    def leave(self):
        if self.mounted:
            subprocess.run(["umount", "--lazy", self.folder / "proc"], check=True)

    def command(self, who, *command, **more):
        home = "/root" if who == "root" else f"/home/{who}"
        env = {"HOME": home, "USER": who, "PATH": "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin", "LANG": "C.UTF-8",
               "XDG_RUNTIME_DIR": home, **(PROXIES if who == "root" else {}), **more}
        return (["chroot", f"--userspec={who}", "--groups=", self.folder, "env", "-i", *(f"{name}={value}" for name, value in env.items()),
                 "sh", "-c", 'cd "$HOME"; exec "$@"', "sh", *command])

    def run(self, who, *command, **more):
        done = subprocess.run(self.command(who, *command, **more), text=True, stdin=subprocess.DEVNULL, capture_output=True, timeout=1800)
        assert done.returncode == 0, f"{command} ended with {done.returncode}:\n{done.stdout[-3000:]}\n{done.stderr[-3000:]}"
        return done.stdout

    def part(self, who, part, **more):
        return self.run(who, "sh", "/trunk/packaging/check/room.sh", part, self.version, **more)

    def window(self, screen, picture, *command, **more):
        """Opens the app, sees its window, and closes it."""
        app = subprocess.Popen(self.command("ada", *command, DISPLAY=f"127.0.0.1{screen.name}", LIBGL_ALWAYS_SOFTWARE="1", **more),
                               stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True,
                               start_new_session=True)
        # An AppImage is two processes: the runtime, and the program that it started.
        end = lambda: os.killpg(app.pid, signal.SIGTERM)
        try:
            screen.wait_for("^Trunk$")
            screen.picture(picture)
        except RuntimeError as problem:
            end()
            sys.exit(f"{command}: {problem}\n{app.stdout.read()[-3000:]}")
        end()
        app.wait(30)
        screen.wait_for("^Trunk$", there=False)


def main():
    version, packages, testing, pictures = sys.argv[1], *map(Path, sys.argv[2:])
    pictures.mkdir(parents=True, exist_ok=True)
    say = lambda words: print(f"  {words}", flush=True)
    names = os.environ.get("SYSTEMS", " ".join(SYSTEMS)).split()
    with Screen() as screen:
        for name in names:
            print(name, flush=True)
            with Service() as service, tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
                Path(folder).chmod(0o755)
                room = Room(Path(folder), name, version, packages, testing)
                try:
                    room.part("root", "server")
                    room.part("ada", "workflow", SERVICE=service.address)
                    say("the .deb without its recommended packages: the command line works, signs in, pushes and pulls")
                    room.part("root", "desktop")
                    room.window(screen, pictures / f"{name}-deb.png", "trunk-gui")
                    say("removed, and installed with them: the app opens")
                    room.part("ada", "archives")
                    room.window(screen, pictures / f"{name}-appimage.png", "/home/ada/Trunk.AppImage", APPIMAGE_EXTRACT_AND_RUN="1")
                    say("the tarball in ~/.local and the AppImage: the command line works and the app opens")
                    room.part("root", "remove")
                    say("removed: nothing of it is left in /usr")
                finally:
                    room.leave()


if __name__ == "__main__":
    main()
