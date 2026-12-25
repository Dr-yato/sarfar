#!/usr/bin/env python3
"""Measure `sarfar serve`: requests per second and latency of one small call.

Usage, from the repository root, with nothing else busy on the machine:

    cargo build --release -p sarfar
    python3 bench/serve/load.py target/release/sarfar            # measure and write a results file
    python3 bench/serve/load.py target/release/sarfar --seconds 1 --no-write

Standard library only. It starts the server on a free port of this machine,
with the program examples/calling.sfr, and sends `POST /call/vat` with the
same small arguments again and again, and `GET /health`, which makes no call.
Each client is a process of its own that opens a connection, sends one request,
reads the whole answer, and only then sends the next (a closed loop), so the
time of a request is what a client on this machine waits, the connection
included. Every answer is compared with the
expected result; one that differs stops the run, and nothing is written.

The clients run on the same machine as the server and take some of its time.

For comparison the same call is made with `sarfar call`, one process after the
other, with the hard limits the server uses (`--strict`): what a host pays that
starts a process for every call.

The results go to bench/results/<date>-<commit>-serve.json, with the table as
Markdown beside it. Published numbers come only from such a committed file.
"""

import argparse
import json
import multiprocessing
import os
import platform
import queue
import socket
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent.parent
PROGRAM = "examples/calling.sfr"
ARGUMENTS = '{"net": {"amount": "100.00", "currency": "EUR"}, "rate": "0.19"}'
RESULT = {"amount": "19.00", "currency": "EUR"}
CLIENTS = [1, 4, 16]


HEALTH = "GET /health"


def request(port, what="call"):
    if what == HEALTH:
        return f"GET /health HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n".encode()
    return (
        f"POST /call/vat HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n"
        f"Content-Type: application/json\r\nContent-Length: {len(ARGUMENTS)}\r\n\r\n{ARGUMENTS}"
    ).encode()


def once(port, text):
    with socket.create_connection(("127.0.0.1", port), timeout=60) as link:
        link.sendall(text)
        answer = b""
        while chunk := link.recv(65536):
            answer += chunk
    head, _, body = answer.partition(b"\r\n\r\n")
    expected = {"ok": True} if text.startswith(HEALTH.encode()) else RESULT
    found = json.loads(body)
    if not head.startswith(b"HTTP/1.1 200 ") or found.get("result", found) != expected:
        raise SystemExit(f"a wrong answer: {answer.decode(errors='replace')}")


def client(port, start, seconds, pause, out, what):
    text = request(port, what)
    times = []
    while time.time() < start:
        time.sleep(0.001)
    end = time.perf_counter() + seconds
    while time.perf_counter() < end:
        began = time.perf_counter()
        once(port, text)
        times.append(time.perf_counter() - began)
        if pause:
            time.sleep(pause)
    out.put(times)


def load(port, clients, seconds, pause, what="call"):
    out = multiprocessing.Queue()
    start = time.time() + 0.3
    workers = [
        multiprocessing.Process(target=client, args=(port, start, seconds, pause, out, what))
        for _ in range(clients)
    ]
    for worker in workers:
        worker.start()
    times = []
    for _ in workers:
        while True:
            try:
                times.extend(out.get(timeout=1))
                break
            except queue.Empty:
                if any(worker.exitcode for worker in workers):
                    raise SystemExit("a client failed; nothing was written")
    for worker in workers:
        worker.join()
    return times


def spread(times):
    times = sorted(times)
    at = lambda share: round(times[min(len(times) - 1, int(len(times) * share))] * 1000, 3)
    return {"median_ms": at(0.5), "p95_ms": at(0.95), "p99_ms": at(0.99), "max_ms": at(1)}


def serve(binary, ready, work):
    with tempfile.TemporaryFile() as log:
        server = subprocess.Popen(
            [binary, "serve", PROGRAM, "--listen", "127.0.0.1:0", "--ready-workers", str(ready)],
            cwd=ROOT,
            stdin=subprocess.DEVNULL,
            stderr=log,
        )
        try:
            port = None
            for _ in range(1000):
                log.seek(0)
                text = log.read().decode()
                if "listening on " in text:
                    port = int(text.rsplit(":", 1)[1])
                    break
                time.sleep(0.01)
            if port is None:
                raise SystemExit(f"the server did not start:\n{text}")
            for _ in range(20):
                once(port, request(port))
            return work(port)
        finally:
            server.terminate()
            server.wait()


def call(binary, seconds):
    times = []
    end = time.perf_counter() + seconds
    while time.perf_counter() < end:
        began = time.perf_counter()
        done = subprocess.run(
            [binary, "call", PROGRAM, "vat", "--strict", "--args", ARGUMENTS],
            cwd=ROOT,
            capture_output=True,
            check=True,
        )
        times.append(time.perf_counter() - began)
        if json.loads(done.stdout) != RESULT:
            raise SystemExit("a wrong answer of `sarfar call`")
    return times


def git(*args):
    return subprocess.run(["git", *args], cwd=ROOT, capture_output=True, text=True).stdout.strip()


def cpu():
    try:
        for line in Path("/proc/cpuinfo").read_text().splitlines():
            if line.startswith("model name"):
                return line.split(":", 1)[1].strip()
    except OSError:
        pass
    return platform.processor() or "unknown"


def table(results):
    lines = [
        f"Measured {results['date']} at commit {results['commit']}"
        + (", with uncommitted changes" if results["dirty"] else "")
        + ".",
        "",
        f"- Machine: {results['machine']['cpu']}, {results['machine']['logical_cpus']} logical CPUs, {results['machine']['system']}",
        f"- Load average (1, 5, 15 min): {results['load_start']} at the start, {results['load_end']} at the end",
        f"- {results['sarfar']}, release build, `{PROGRAM}`, `POST /call/vat`; {results['seconds']} seconds for each row; the clients ran on the same machine",
        "",
        "| What | Clients | Requests | Requests/s | Median | 95% | 99% | Longest |",
        "| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |",
    ]
    for row in results["rows"]:
        rate = f"{row['per_second']:.0f}" if row["per_second"] else "-"
        lines.append(
            f"| {row['what']} | {row['clients']} | {row['requests']} | {rate} | "
            f"{row['median_ms']:.1f} ms | {row['p95_ms']:.1f} ms | {row['p99_ms']:.1f} ms | {row['max_ms']:.1f} ms |"
        )
    return "\n".join(lines) + "\n"


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    parser.add_argument("sarfar", help="the binary to measure, e.g. target/release/sarfar")
    parser.add_argument("--seconds", type=float, default=10, help="for each row (default 10)")
    parser.add_argument("--no-write", action="store_true", help="print the table, write no file")
    args = parser.parse_args()
    binary = str(Path(args.sarfar).resolve())
    cores = os.cpu_count() or 1
    results = {
        "format": 1,
        "date": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
        "commit": git("rev-parse", "HEAD"),
        "dirty": bool(git("status", "--porcelain")),
        "machine": {"cpu": cpu(), "logical_cpus": cores, "system": platform.platform()},
        "sarfar": subprocess.run([binary, "--version"], capture_output=True, text=True).stdout.strip(),
        "seconds": args.seconds,
        "load_start": " ".join(f"{x:.2f}" for x in os.getloadavg()),
        "rows": [],
    }

    def row(what, clients, times, paced=False):
        # A rate means something only where the clients never wait.
        results["rows"].append(
            {
                "what": what,
                "clients": clients,
                "requests": len(times),
                "per_second": None if paced else round(len(times) / args.seconds, 1),
                **spread(times),
            }
        )

    row("`sarfar call --strict`, a process for each call", 1, call(binary, args.seconds))
    for what, ready in [("no worker ready (`--ready-workers 0`)", 0), ("workers ready (the default)", cores)]:
        def work(port, what=what):
            row(f"{what}, 20 ms between requests", 1, load(port, 1, args.seconds, 0.02), True)
            for clients in CLIENTS:
                row(what, clients, load(port, clients, args.seconds, 0))
            if ready:
                row("`GET /health`, a request that makes no call", 1, load(port, 1, args.seconds, 0, HEALTH))

        serve(binary, ready, work)
    results["load_end"] = " ".join(f"{x:.2f}" for x in os.getloadavg())
    text = table(results)
    print(text, end="")
    if not args.no_write:
        name = f"{results['date'][:10]}-{results['commit'][:7]}-serve"
        for suffix, content in [("json", json.dumps(results, indent=2) + "\n"), ("md", text)]:
            path = ROOT / "bench" / "results" / f"{name}.{suffix}"
            path.write_text(content)
            print(f"wrote {path.relative_to(ROOT)}", file=sys.stderr)


if __name__ == "__main__":
    main()
