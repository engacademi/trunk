"""Compare saving one changed binary result with Git and the release Trunk CLI."""
import argparse
import hashlib
import json
import os
import platform
import random
import statistics
import subprocess
import tempfile
import time
from pathlib import Path


def call(path, *args):
    proc = subprocess.run(args, cwd=path, capture_output=True, check=False)
    if proc.returncode:
        raise RuntimeError(f"{args[0]} {args[1]} exited {proc.returncode}: "
                           f"{proc.stderr.decode(errors='replace')}")
    return proc.stdout


def digest(data):
    return hashlib.sha256(data).hexdigest()


def trial(root, cli, system, seed):
    root.mkdir()
    git = lambda *args: call(root, "git", *args)
    trunk = lambda *args: call(root, cli, *args)
    if system == "Git":
        git("init", "--initial-branch=main")
    else:
        trunk("init")
    for key, value in {"user.name": "Benchmark", "user.email": "bench@example.invalid",
                       "commit.gpgsign": "false", "core.autocrlf": "false",
                       "gc.auto": "0"}.items():
        git("config", "--local", key, value)

    def commit(message):
        if system == "Git":
            git("add", "-A")
            git("commit", "-m", message)
        else:
            trunk("commit", "-m", message)

    source = b"RC transient\nV1 in 0 PULSE(0 1 0 1n 1n 1m 2m)\nR1 in out 1k\nC1 out 0 100n\n.end\n"
    data = random.Random(seed).randbytes(4 * 1024 * 1024)
    result = root / "results" / "transient.bin"
    result.parent.mkdir()
    result.write_bytes(data)
    (root / "filter.cir").write_bytes(source)
    commit("baseline")
    modified = bytearray(data)
    start = 32768 * seed
    modified[start:start+4096] = random.Random(seed+100).randbytes(4096)
    result.write_bytes(modified)
    start_ns = time.perf_counter_ns()
    commit("updated capture")
    elapsed_ns = time.perf_counter_ns() - start_ns
    old = git("show", "HEAD~1:results/transient.bin")
    new = git("show", "HEAD:results/transient.bin")
    design = git("show", "HEAD:filter.cir")
    if old != data or new != modified or design != source:
        raise ValueError("Saved or recovered bytes differ")
    return dict(system=system, seed=seed, elapsed_ms=round(elapsed_ns / 1e6, 3),
                tree=git("rev-parse", "HEAD^{tree}").decode().strip(),
                before_sha256=digest(old), after_sha256=digest(new), correct=True,
                object_file_bytes=sum(p.stat().st_size for p in (root/".git/objects").rglob("*") if p.is_file()))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    cli = str(args.binary.resolve())
    if args.output.exists():
        parser.error("Use a fresh output filename to retain previous measurements.")
    report = dict(platform=platform.platform(), processor=platform.processor(),
                  git=call(".", "git", "--version").decode().strip(),
                  trunk=call(".", cli, "--version").decode().strip(),
                  cli_sha256=digest(Path(cli).read_bytes()), trials=[])
    with tempfile.TemporaryDirectory(prefix="trunk-comparison-") as tmp:
        for seed in range(1, 6):
            for system in (["Git", "Trunk"] if seed % 2 else ["Trunk", "Git"]):
                try:
                    row = trial(Path(tmp) / f"{seed}-{system}", cli, system, seed)
                except (OSError, ValueError, RuntimeError) as err:
                    row = dict(system=system, seed=seed, correct=False, error=str(err))
                report["trials"].append(row)
                args.output.write_text(json.dumps(report, indent=2)+"\n")
    trials = report["trials"]
    passed = all(r["correct"] for r in trials) and all(
        len({r["tree"] for r in trials if r["seed"] == seed}) == 1 for seed in range(1, 6))
    report["all_controls_passed"] = passed
    if passed:
        medians = {s: statistics.median(r["elapsed_ms"] for r in trials if r["system"] == s)
                   for s in ["Git", "Trunk"]}
        report["median_ms"] = medians
        report["git_over_trunk_ratio"] = medians["Git"] / medians["Trunk"]
    args.output.write_text(json.dumps(report, indent=2)+"\n")
    print(json.dumps({k:v for k,v in report.items() if k != "trials"}, indent=2))
    return 0 if passed else 1


if __name__ == "__main__":
    raise SystemExit(main())
