"""What the checks of the packages share: a screen that nobody looks at, and a small Eng Academi on this computer."""
import os
from pathlib import Path
import subprocess
import time

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent


class Service:
    """The service of Trunk's own tests, for as long as the block runs. `packaging/steps.sh service` builds it."""

    def __enter__(self):
        self.program = subprocess.Popen([os.environ["TRUNK_SERVICE"], "serve", "--ignored", "--exact", "--nocapture"], text=True,
                                        stdin=subprocess.PIPE, stdout=subprocess.PIPE)
        for line in self.program.stdout:
            if line.startswith("service "):
                self.address = line.split()[1]
                return self
        raise RuntimeError("the service of the tests did not start")

    def __exit__(self, *_):
        self.program.stdin.close()
        self.program.wait(10)


class Screen:
    """Xvfb, which programs in another root folder reach as 127.0.0.1:NUMBER."""

    def __enter__(self):
        self.program = subprocess.Popen(["Xvfb", "-displayfd", "1", "-screen", "0", "1400x900x24", "-listen", "tcp", "-ac"],
                                        text=True, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
        self.name = ":" + self.program.stdout.readline().strip()
        return self

    def __exit__(self, *_):
        self.program.terminate()
        self.program.wait(10)

    def tool(self, *command):
        return subprocess.run(command, env={"DISPLAY": self.name, "PATH": "/usr/bin:/bin"}, text=True, capture_output=True).stdout.strip()

    def windows(self, title):
        return self.tool("xdotool", "search", "--onlyvisible", "--name", title).split()

    def wait_for(self, title, there=True, seconds=60):
        until = time.time() + seconds
        while bool(self.windows(title)) != there:
            if time.time() > until:
                raise RuntimeError(f"the window {title} is {'not there' if there else 'still there'} after {seconds} seconds")
            time.sleep(0.3)

    def picture(self, path):
        """Of the whole screen, once it stands still. An empty window has a handful of colours."""
        before, until = None, time.time() + 30
        while time.time() < until:
            time.sleep(1)
            self.tool("import", "-window", "root", str(path))
            now = self.tool("identify", "-format", "%k %#", str(path))
            if now == before and int(now.split()[0]) > 200:
                return
            before = now
        raise RuntimeError(f"nothing but {before} on the screen: {path}")
