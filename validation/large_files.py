"""Time and memory of commit, push, clone and pull with one large file: its first version, and a small change.

    python3 validation/large_files.py --trunk target/release/trunk --speed target/release/examples/speed \
        --api http://127.0.0.1:8951 --project bench-0004 --token A --other B --megabytes 10 1000

The API is a development one with a bucket, or the live one. The project has to be empty and both tokens have to belong to its
members. `speed` is `cargo build --release -p trunk-large --example speed`. With --bucket, the stand-in for the bucket tells how
many bytes went over. --holes makes that share of the file zeros, for sizes that the disk does not hold otherwise. Needs
Linux or macOS and room for four times the largest file, or a little more than twice with --one-copy.
"""
import argparse
import json
import os
import random
import shutil
import subprocess
import sys
import tempfile
import time
import urllib.request
from pathlib import Path

parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
for name in ("--trunk", "--speed", "--api", "--project", "--token", "--other"):
    parser.add_argument(name, required=True)
parser.add_argument("--megabytes", type=int, nargs="+", default=[10, 1000])
parser.add_argument("--bucket")
parser.add_argument("--folder", default=None)
parser.add_argument("--holes", type=int, default=0)
parser.add_argument("--one-copy", action="store_true", help="leave the file in the cloud where it is not needed")
options = parser.parse_args()
TRUNK, SPEED = Path(options.trunk).resolve(), Path(options.speed).resolve()


def run(folder, token, *words):
    """Returns the seconds it took and the most memory it had, in MB."""
    env = {**os.environ, "TRUNK_API_URL": options.api, "TRUNK_TOKEN": token, "HOME": str(home), "GIT_CONFIG_NOSYSTEM": "1"}
    start = time.monotonic()
    child = subprocess.Popen([TRUNK, *map(str, words)], cwd=folder, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    said = child.stdout.read().decode()
    _, status, used = os.wait4(child.pid, 0)
    seconds = time.monotonic() - start
    if status:
        sys.exit(f"trunk {' '.join(map(str, words))}: {said}")
    return seconds, used.ru_maxrss / (1 << 20 if sys.platform == "darwin" else 1 << 10), used.ru_utime + used.ru_stime


def moved():
    """Bytes that went into the bucket and out of it since the last call."""
    if not options.bucket:
        return None
    with urllib.request.urlopen(options.bucket + "/-/stats") as answer:
        counts = json.load(answer)["counts"]
    urllib.request.urlopen(urllib.request.Request(options.bucket + "/-/reset", method="POST")).close()
    return counts.get("bytes_in", 0), counts.get("bytes_out", 0)


def change(path):
    """Other numbers in three places, as somebody leaves them who edited a model."""
    size, dice = path.stat().st_size, random.Random(3)
    with open(path, "r+b") as file:
        for _ in range(3):
            file.seek(dice.randrange(size - 100))
            file.write(b"%011.4f" % dice.uniform(0, 1e6))


folder = Path(tempfile.mkdtemp(prefix="trunk-large-", dir=options.folder))
home = folder / "home"
home.mkdir()
print("| | seconds | processor seconds | MB of memory | MB over the network |\n| --- | ---: | ---: | ---: | ---: |")
try:
    first, second = folder / "first", folder / "second"
    first.mkdir()
    run(first, options.token, "init")
    run(first, options.token, "identity", "Ada", "ada@example.org")
    (first / "README.md").write_text("Large files\n")
    run(first, options.token, "commit", "-m", "Start")
    run(first, options.token, "link", options.project)
    small = run(first, options.token, "push")
    run(folder, options.other, "clone", options.project, second)
    run(second, options.other, "identity", "Bo", "bo@example.org")
    print(f"| push without a large file | {small[0]:.2f} | {small[2]:.2f} | {small[1]:.0f} | |")
    for size in options.megabytes:
        name = "model.dat"

        def step(what, place, token, *words, network=None):
            moved()
            seconds, memory, processor = run(place, token, *words)
            bytes_moved = moved()
            over = "" if network is None or bytes_moved is None else f"{bytes_moved[network] / 1e6:.2f}"
            print(f"| {size} MB: {what} | {seconds:.2f} | {processor:.2f} | {memory:.0f} | {over} |", flush=True)

        subprocess.run([SPEED, "make", first / name, str(size), str(size), str(options.holes)], check=True)
        step("commit", first, options.token, "commit", "-m", f"{size} MB")
        step("status, unchanged", first, options.token, "status")
        step("push", first, options.token, "push", network=0)
        if options.one_copy:
            run(first, options.token, "offload", name)
        shutil.rmtree(second)
        step("clone", folder, options.other, "clone", options.project, second, network=1)
        run(second, options.other, "identity", "Bo", "bo@example.org")
        if options.one_copy:
            change(second / name)
            step("commit of a small change", second, options.other, "commit", "-m", "Small change")
            step("push of it", second, options.other, "push", network=0)
            run(second, options.other, "offload", name)
            run(first, options.token, "pull")
        else:
            change(first / name)
            step("commit of a small change", first, options.token, "commit", "-m", "Small change")
            step("push of it", first, options.token, "push", network=0)
            step("pull of it", second, options.other, "pull", network=1)
            if (first / name).read_bytes()[:1 << 20] != (second / name).read_bytes()[:1 << 20]:
                sys.exit("The copies differ.")
finally:
    shutil.rmtree(folder)
