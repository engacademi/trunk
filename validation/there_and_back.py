"""One very large project there and back, stopped in the middle again and again: time, memory, and how much went over the network.

    TRUNK_TOKEN=… python3 validation/there_and_back.py --trunk target/release/trunk --api http://127.0.0.1:8951 \
        --project bench-0004 --megabytes 5000 --files 1 --kills 5

The project has to be empty, and the token has to belong to a member. The files are noise, which does not compress. The push and
the clone are killed so many times at random moments before they may finish. Then the files are compared with the ones that were
sent, one percent of the first file changes, and that goes the same way. Trunk runs in a terminal of its own, so its own words tell
how much was left at the beginning of each try, and so whether it went on or started over.

The bytes are those that left and reached this computer on the way to the internet, with everything else that it sends. Each step is a
line of a table, and with --results also a line of JSON that begins with RESULT. A development build also says where the time went. Needs Linux, and room for three times the files.
"""
import argparse
import hashlib
import json
import os
import pty
import random
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

MB = 1_000_000
UNITS = {b"B": 1, b"KB": 1e3, b"MB": 1e6, b"GB": 1e9}
SPENT = re.compile(r"time of ([\w ]+): ([\d.]+) s, ([\d.]+) s of work, (\d+) times")
SHOWN = re.compile(rb"(?:Sending|Receiving) ([\d.]+) ([KMG]?B) of ([\d.]+) ([KMG]?B)")


def moved():
    """Bytes sent and received so far by the network card that leads to the internet."""
    routes = [line.split() for line in Path("/proc/net/route").read_text().splitlines()[1:]]
    cards = {route[0] for route in routes if route[1] == "00000000"}
    sent = received = 0
    for line in Path("/proc/net/dev").read_text().splitlines()[2:]:
        name, numbers = line.split(":")
        if name.strip() in cards:
            numbers = numbers.split()
            received, sent = received + int(numbers[0]), sent + int(numbers[8])
    return sent, received


class Try:
    """One command from its start to its end, or to the moment in which it is killed."""

    def __init__(self, trunk, env, folder, words, kill_after=None):
        self.shown, self.said, self.sends = [], b"", words[0] == "push"
        reader, writer = pty.openpty()
        start = time.monotonic()
        with tempfile.TemporaryFile() as out:
            child = subprocess.Popen([trunk, *map(str, words)], cwd=folder, env=env, stdin=subprocess.DEVNULL, stdout=out, stderr=writer)
            os.close(writer)
            listening = threading.Thread(target=self.listen, args=(reader,))
            listening.start()
            while not (done := os.wait4(child.pid, os.WNOHANG))[0]:
                if kill_after is not None and time.monotonic() - start > kill_after:
                    child.send_signal(signal.SIGKILL)
                    done = os.wait4(child.pid, 0)
                    break
                time.sleep(0.01)
            self.seconds = time.monotonic() - start
            listening.join()
            out.seek(0)
            self.out = out.read().decode()
        child.returncode = os.waitstatus_to_exitcode(done[1])
        self.killed = child.returncode == -signal.SIGKILL
        self.memory, self.processor, self.system = done[2].ru_maxrss / 1024, done[2].ru_utime + done[2].ru_stime, done[2].ru_stime
        if child.returncode and not self.killed:
            raise RuntimeError(f"trunk {words[0]}: {self.said.decode(errors='replace')[-600:]}")

    def listen(self, reader):
        """The first and the last progress that the terminal showed, and the last words."""
        rest = b""
        while True:
            try:
                some = os.read(reader, 1 << 16)
            except OSError:
                some = b""
            if not some:
                break
            rest = (rest + some)[-4096:]
            for done, unit, total, whole in SHOWN.findall(rest):
                now = float(done) * UNITS[unit], float(total) * UNITS[whole]
                self.shown = [self.shown[0], now] if self.shown else [now, now]
            self.said = (self.said + some)[-4096:]
        os.close(reader)

    @property
    def left(self):
        """How much had to go over the network when this try began. None when it ended before the terminal showed it, which it does
        after 0.4 seconds. A push counts what it still has to send, and a download what it has of everything."""
        if not self.shown:
            return None
        done, total = self.shown[0]
        return total if self.sends else total - done


class Journey:
    def __init__(self, options):
        self.options, self.dice = options, random.Random(options.seed)
        self.folder = Path(tempfile.mkdtemp(prefix="there-and-back-", dir=options.folder))
        self.first, self.second = self.folder / "first", self.folder / "second"
        (self.folder / "home").mkdir()
        self.first.mkdir()
        self.env = {**os.environ, "TRUNK_API_URL": options.api, "TRUNK_TIMES": "1", "HOME": str(self.folder / "home"), "GIT_CONFIG_NOSYSTEM": "1"}
        self.trunk = Path(options.trunk).resolve()

    def quietly(self, folder, *words):
        return Try(self.trunk, self.env, folder, words).out

    def step(self, what, folder, *words, kills=0):
        """Run a command to its end, after killing it so many times, each time before it can be done."""
        before, tries, moments = moved(), [], []
        rate, left = self.options.speed * MB, self.options.files * self.options.megabytes * MB
        while not tries or tries[-1].killed:
            again = kills - len(moments)
            moment = max(1.0, self.dice.uniform(0.3, 1) * left / rate / (again + 1)) if again else None
            tries.append(Try(self.trunk, self.env, folder, words, moment))
            now = tries[-1]
            if now.shown and now.shown[1][0] > now.shown[0][0]:
                (begun, _), (done, total) = now.shown
                rate, left = (done - begun) / now.seconds, total - done
            if now.killed:
                moments.append(round(now.seconds, 1))
            elif moment is not None:
                print(f"  {what} was done after {now.seconds:.1f} s, before it could be killed again", flush=True)
            if kills:
                words_left = "too short to show how much was left" if now.left is None else f"{now.left / MB:.0f} MB to go"
                known = next((t.left for t in tries[:-1] if t.left is not None), None)
                went_on = "" if known is None or now.left is None else ", went on" if now.left < known * 0.999 else ", started over"
                print(f"  {what}, try {len(tries)}: {words_left}{went_on}; {'killed' if now.killed else 'done'} after {now.seconds:.1f} s", flush=True)
        sent, received = (after - was for after, was in zip(moved(), before))
        lefts = [None if t.left is None else round(t.left / MB) for t in tries]
        found = {"files": self.options.files, "megabytes": self.options.megabytes, "step": what, "seconds": round(sum(t.seconds for t in tries), 2),
                 "processor_seconds": round(sum(t.processor for t in tries), 2), "of_that_system": round(sum(t.system for t in tries), 2),
                 "memory_mb": round(max(t.memory for t in tries)),
                 "sent_mb": round(sent / MB, 1), "received_mb": round(received / MB, 1)}
        if kills:
            found |= {"killed_after_seconds": moments, "mb_to_go_at_each_try": lefts, "last_try_seconds": round(tries[-1].seconds, 2)}
        print(f"| {what} | {len(moments) or ''} | {found['seconds']:.1f} | {found['processor_seconds']:.1f} | {found['memory_mb']} "
              f"| {found['sent_mb']:.1f} | {found['received_mb']:.1f} |", flush=True)
        for name, seconds, work, times in SPENT.findall(tries[-1].said.decode(errors="replace")):
            print(f"  {name}: {seconds} s in all threads, {work} s of it work, {times} times", flush=True)
        if self.options.results:
            print("RESULT " + json.dumps(found, separators=(",", ":")), flush=True)
        return found

    def write_files(self):
        for n in range(self.options.files):
            path = self.first / f"scans/{n % 40}/{n}.e57"
            path.parent.mkdir(parents=True, exist_ok=True)
            with open(path, "wb") as file:
                for _ in range(self.options.megabytes):
                    file.write(os.urandom(MB))
        os.sync()  # or the disk is still busy with these files while the first steps are measured

    def change(self, path):
        """Another megabyte in one of a hundred places, and a few bytes more at the beginning, which move everything after them."""
        parts = path.with_name("changed")
        every = 100 if self.options.megabytes >= 100 else self.options.megabytes
        with open(path, "rb") as old, open(parts, "wb") as new:
            new.write(b"a few bytes more")
            n = 0
            while some := old.read(MB):
                new.write(os.urandom(len(some)) if n % every == every // 2 else some)
                n += 1
        parts.replace(path)
        os.sync()

    def sums(self, folder):
        found = {}
        for path in sorted(folder.glob("scans/*/*")):
            with open(path, "rb") as file:
                found[str(path.relative_to(folder))] = hashlib.file_digest(file, "sha256").hexdigest()
        return found

    def compare(self, what):
        first, second = self.sums(self.first), self.sums(self.second)
        if first != second or len(first) != self.options.files:
            raise RuntimeError(f"The copies differ after the {what}.")
        print(f"  {len(first)} file(s) compared after the {what}: the same", flush=True)

    def run(self):
        options, total = self.options, self.options.files * self.options.megabytes
        print(f"\n{options.files} file(s) of {options.megabytes} MB, {total / 1000:.1f} GB together, {shutil.disk_usage(self.folder).free / 1e9:.0f} GB free\n")
        print("| | killed | seconds | processor seconds | MB of memory | MB sent | MB received |\n| --- | ---: | ---: | ---: | ---: | ---: | ---: |", flush=True)
        self.quietly(self.first, "init")
        self.quietly(self.first, "identity", "Ada", "ada@example.org")
        self.write_files()
        self.step("commit", self.first, "commit", "-m", "Scans")
        self.step("status", self.first, "status")
        self.quietly(self.first, "link", options.project)
        self.step("push", self.first, "push", kills=options.kills)
        self.step("clone", self.folder, "clone", options.project, self.second, kills=options.kills)
        self.compare("clone")
        shutil.rmtree(self.second)
        self.step("clone without a break", self.folder, "clone", options.project, self.second)
        self.compare("clone without a break")
        self.change(self.first / "scans/0/0.e57")
        self.step("commit of one percent", self.first, "commit", "-m", "One percent")
        self.step("push of one percent", self.first, "push")
        self.step("pull of one percent", self.second, "pull")
        self.compare("pull")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    for name in ("--trunk", "--api", "--project"):
        parser.add_argument(name, required=True)
    parser.add_argument("--megabytes", type=int, default=5000, help="size of each file")
    parser.add_argument("--files", type=int, default=1)
    parser.add_argument("--kills", type=int, default=5)
    parser.add_argument("--speed", type=float, default=125.0, help="MB in a second that the line probably brings, for the first kill")
    parser.add_argument("--seed", type=int, default=1, help="of the moments at which it kills")
    parser.add_argument("--folder")
    parser.add_argument("--results", action="store_true")
    options = parser.parse_args()
    if not os.getenv("TRUNK_TOKEN"):
        parser.error("Set TRUNK_TOKEN.")
    journey = Journey(options)
    try:
        journey.run()
    except RuntimeError as error:
        print(f"FAILED {error}", flush=True)
        if options.results:
            print("RESULT " + json.dumps({"files": options.files, "megabytes": options.megabytes, "failed": str(error)}), flush=True)
        sys.exit(1)
    finally:
        shutil.rmtree(journey.folder, ignore_errors=True)


if __name__ == "__main__":
    main()
