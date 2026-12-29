#!/usr/bin/env python3
"""What the sandbox adds to the start of a run and to a call of `sarfar serve`.

    cargo build --release -p sarfar
    python3 bench/sandbox.py target/release/sarfar [--runs N] [--write]

Runs each command N times with `--sandbox=on` and `--sandbox=off`, in turn, so
that a busy moment falls on both, checks each answer, and prints the medians of
the wall time in ms. --write puts them, with every time, in
bench/results/<date>-<commit>-sandbox.{json,md}. Standard library only.
"""

import argparse
import http.client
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
FILES = """@allow(read)

main {
    echo(read_file("data/a.txt").unwrap_or("nothing"))
}
"""
HELLO = 'main {\n    echo("text")\n}\n'
ENTRY = "@entry\nadd(a: int, b: int) -> int {\n    return a + b\n}\n"
MODES = ["on", "off"]


def timed_run(command, cwd):
    start = time.perf_counter()
    run = subprocess.run(command, cwd=cwd, capture_output=True, text=True, stdin=subprocess.DEVNULL)
    took = (time.perf_counter() - start) * 1000
    # A sandbox that is not whole says so on standard error: not measured.
    if (run.returncode, run.stdout.strip(), run.stderr) != (0, "text", ""):
        sys.exit(f"{' '.join(command)}: exit {run.returncode}\n{run.stdout}{run.stderr}")
    return took


class Server:
    def __init__(self, binary, cwd, mode):
        command = [binary, "serve", "entry.sfr", "--listen=127.0.0.1:0", f"--sandbox={mode}"]
        self.process = subprocess.Popen(command, cwd=cwd, stderr=subprocess.PIPE, text=True)
        for line in self.process.stderr:
            if "sandbox" in line:
                sys.exit(line)
            if "listening on" in line:
                self.port = int(line.rsplit(":", 1)[1])
                return
        sys.exit("the server did not start")

    def call(self):
        # Time for a worker to be ready again: what is measured is a call.
        time.sleep(0.02)
        start = time.perf_counter()
        client = http.client.HTTPConnection("127.0.0.1", self.port)
        client.request("POST", "/call/add", '{"a": 1, "b": 2}', {"Content-Type": "application/json"})
        answer = json.loads(client.getresponse().read())
        client.close()
        took = (time.perf_counter() - start) * 1000
        if answer.get("result") != 3:
            sys.exit(f"serve: {answer}")
        return took


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("binary")
    parser.add_argument("--runs", type=int, default=500)
    parser.add_argument("--write", action="store_true")
    args = parser.parse_args()
    binary = os.path.abspath(args.binary)
    times = {}
    with tempfile.TemporaryDirectory() as cwd:
        (Path(cwd) / "data").mkdir()
        (Path(cwd) / "data/a.txt").write_text("text")
        for name, text in [("hello.sfr", HELLO), ("files.sfr", FILES), ("entry.sfr", ENTRY)]:
            (Path(cwd) / name).write_text(text)
        servers = {mode: Server(binary, cwd, mode) for mode in MODES}
        run = [binary, "run", "--strict"]
        cases = {
            "`sarfar run --strict`, no grant": lambda mode: timed_run([*run, f"--sandbox={mode}", "hello.sfr"], cwd),
            "`sarfar run --strict`, a directory granted and a file read": lambda mode: timed_run(
                [*run, f"--sandbox={mode}", "--allow-read=data", "files.sfr"], cwd
            ),
            "`sarfar serve`, one call at a time": lambda mode: servers[mode].call(),
        }
        for name, case in cases.items():
            for mode in MODES * 5:
                case(mode)
            times[name] = {mode: [] for mode in MODES}
            for _ in range(args.runs):
                for mode in MODES:
                    times[name][mode].append(round(case(mode), 3))
        for server in servers.values():
            server.process.terminate()
            server.process.wait()
    version = subprocess.run([binary, "--version"], capture_output=True, text=True).stdout.strip()
    git = ["git", "rev-parse", "--short=7", "HEAD"]
    commit = subprocess.run(git, cwd=ROOT, capture_output=True, text=True).stdout.strip()
    today = datetime.now(timezone.utc).strftime("%Y-%m-%d")
    lines = [
        f"{version}, commit {commit}, {today}, {platform.system()} {platform.release()} {platform.machine()}, {os.cpu_count()} cores: medians of {args.runs} in ms.",
        "",
        "| | with the sandbox | without | difference |",
        "| --- | ---: | ---: | ---: |",
    ]
    for name, by_mode in times.items():
        on, off = (statistics.median(by_mode[mode]) for mode in MODES)
        lines.append(f"| {name} | {on:.2f} | {off:.2f} | {on - off:.2f} |")
    table = "\n".join(lines) + "\n"
    print(table, end="")
    if args.write:
        base = ROOT / "bench/results" / f"{today}-{commit}-sandbox"
        record = {
            "version": version,
            "commit": commit,
            "date": today,
            "system": platform.platform(),
            "runs": args.runs,
            "milliseconds": times,
        }
        base.with_suffix(".json").write_text(json.dumps(record) + "\n")
        base.with_suffix(".md").write_text(table)


main()
