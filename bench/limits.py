#!/usr/bin/env python3
"""How long the programs of the suite take under limits and with an audit log.

    python3 bench/limits.py OLD_BINARY NEW_BINARY [--runs N] [--write NAME]

Runs every program of bench/suite.json at its timed size with both binaries,
in turn, plain and in four other ways, checks each checksum, and prints a
table of medians of the wall time in ms, start-up included. --write puts the
table and every time in bench/results/NAME-limits.{md,json}.
"""

import argparse
import json
import os
import platform
import statistics
import subprocess
import sys
import tempfile
import time
from datetime import datetime, timezone
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
STEPS = ["--max-steps", "100000000000"]
MEMORY = ["--max-memory", "1G"]
# Caps that no log here reaches: every record is written.
AUDIT = ["--audit-max-records", "1000000000", "--audit-max-bytes", "4G"]


def timed(binary, program, options):
    command = [binary, "run", f"bench/{program['name']}.sfr", *options]
    start = time.perf_counter()
    run = subprocess.run(
        [*command, "--", str(program["size"])],
        cwd=ROOT,
        capture_output=True,
        text=True,
        stdin=subprocess.DEVNULL,
    )
    took = (time.perf_counter() - start) * 1000
    if run.returncode != 0 or run.stdout.strip() != program["checksum"]:
        sys.exit(f"{' '.join(command)}: exit {run.returncode}\n{run.stdout}{run.stderr}")
    return took


def version(binary):
    return subprocess.run([binary, "--version"], capture_output=True, text=True).stdout.strip()


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("old")
    parser.add_argument("new")
    parser.add_argument("--runs", type=int, default=5)
    parser.add_argument("--write", metavar="NAME")
    args = parser.parse_args()
    binaries = {"old": os.path.abspath(args.old), "new": os.path.abspath(args.new)}
    programs = json.loads((ROOT / "bench/suite.json").read_text())["programs"]
    commit = subprocess.run(
        ["git", "rev-parse", "HEAD"], cwd=ROOT, capture_output=True, text=True
    ).stdout.strip()
    result = {
        "measured_at": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "commit": commit,
        "machine": f"{os.cpu_count()} logical CPUs, {platform.platform()}",
        "load_average": [os.getloadavg()],
        "runs": args.runs,
        "old": version(binaries["old"]),
        "new": version(binaries["new"]),
        "ms": {},
    }
    with tempfile.TemporaryDirectory() as directory:
        log = os.path.join(directory, "run.jsonl")
        ways = {
            "plain": [],
            "step limit": STEPS,
            "memory limit": MEMORY,
            "both limits": [*STEPS, *MEMORY],
            "audit log": ["--audit", log, *AUDIT],
        }
        rows = [
            f"| Program | {' | '.join(ways)} | Records |",
            f"| --- |{' ---: |' * (len(ways) + 1)}",
        ]
        for program in programs:
            cells = []
            for way, options in ways.items():
                times = {"old": [], "new": []}
                for _ in range(args.runs):
                    for name, binary in binaries.items():
                        times[name].append(round(timed(binary, program, options), 2))
                result["ms"].setdefault(program["name"], {})[way] = times
                old, new = (statistics.median(times[name]) for name in ("old", "new"))
                cells.append(f"{old:.0f} → {new:.0f}")
            with open(log, "rb") as records:
                count = sum(1 for _ in records)
            result["ms"][program["name"]]["records"] = count
            rows.append(f"| {program['name']} | {' | '.join(cells)} | {count:,} |")
            print(rows[-1], flush=True)
    result["load_average"].append(os.getloadavg())
    first, last = (" ".join(f"{n:.2f}" for n in load) for load in result["load_average"])
    text = "\n".join(
        [
            f"Measured {result['measured_at']} at commit {commit}.",
            "",
            f"- Machine: {result['machine']}",
            f"- Load average (1, 5, 15 min): {first} at the start, {last} at the end",
            f"- {result['old']} → {result['new']}, release builds",
            f"- Medians of {args.runs} runs, in turn, in ms; wall time of the whole process",
            f"- Limits: `{' '.join(STEPS)}`, `{' '.join(MEMORY)}`; the log with `{' '.join(AUDIT)}`",
            "",
            *rows,
            "",
        ]
    )
    print()
    print(text)
    if args.write:
        out = ROOT / "bench/results" / f"{args.write}-limits"
        out.with_suffix(".md").write_text(text)
        out.with_suffix(".json").write_text(json.dumps(result, indent=1) + "\n")


if __name__ == "__main__":
    main()
