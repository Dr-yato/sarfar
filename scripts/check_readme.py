#!/usr/bin/env python3
"""Check that every console transcript in the README and the docs is what `sarfar` prints.

Usage:
    python3 scripts/check_readme.py target/release/sarfar [--readme FILE]...

The script builds nothing: pass the binary to test, normally the release build
(`cargo build --release` first).

Which files: `--readme` may be given more than once. The default is DEFAULT_FILES
below: README.md, docs/tour.md, docs/agents.md, docs/cli.md, (v0.78)
docs/calling.md, (v0.85) docs/serving.md, (v0.86) docs/databases.md, (v0.87)
docs/approvals.md, and docs/demo.md. A new Markdown file that holds console transcripts is added to that list.

What counts as a transcript: every ```console block, and every plain ``` block
whose first line starts with `$ `. In one, a line starting with `$ ` is a
command and the lines after it, up to the next command or the end of the
block, are its expected output. A command with no output lines that ends its
block may take its output from a ```json block that follows it, after blank
lines only (the `--output json` example). Trailing blank lines do not count.

How a command runs: with bash, in a fresh temporary directory holding a copy
of examples/ and of every file in scripts/readme-files/ (the files the checked
Markdown names without a directory, such as server.sfr, math.sfr, and
mcp-session.jsonl). A command always runs in that layout, whichever file it is
in, so `examples/hello.sfr` means the same in README.md and in docs/tour.md. `sarfar` on PATH is the binary given, stdin is empty, and
stderr goes into the same stream as stdout, in the order it is written. Each
command gets a fresh copy, so one cannot change what the next one sees.

No output is rewritten or ignored: the comparison is exact. The version that
`sarfar mcp` prints is the binary's own, so a version bump must update that
transcript too. Every file in scripts/readme-files/ must be named by some
command of the checked files taken together, so none is left behind when a
transcript changes.

Exit status: 0 when every transcript matches, 1 when any differs (each
difference is shown as a unified diff, naming its file and line), 2 for a usage or setup
problem.
"""

import argparse
import difflib
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DEFAULT_FILES = [
    "README.md",
    "docs/tour.md",
    "docs/agents.md",
    "docs/cli.md",
    "docs/calling.md",
    "docs/serving.md",
    "docs/databases.md",
    "docs/approvals.md",
    "docs/demo.md",
]
FILES = ROOT / "scripts" / "readme-files"
EXAMPLES = ROOT / "examples"
TIMEOUT_SECONDS = 120


class Malformed(Exception):
    pass


def fenced_blocks(lines):
    """Yield (info string, line number of the first content line, content
    lines, index of the closing fence) for every ``` block, in order."""
    i = 0
    while i < len(lines):
        line = lines[i]
        if line.startswith("```"):
            info = line[3:].strip()
            start = i + 1
            end = start
            while end < len(lines) and lines[end].strip() != "```":
                end += 1
            if end == len(lines):
                raise Malformed(f"line {i + 1}: the ``` block never closes")
            yield info, start + 1, lines[start:end], end
            i = end + 1
        else:
            i += 1


def transcripts(text):
    """Return [(line number, command, expected output lines)]."""
    lines = text.split("\n")
    blocks = list(fenced_blocks(lines))
    found = []
    for index, (info, first, content, end) in enumerate(blocks):
        is_console = info == "console" or (
            info == "" and content and content[0].startswith("$ ")
        )
        if not is_console:
            continue
        current = None
        for offset, line in enumerate(content):
            if line.startswith("$ "):
                current = [first + offset, line[2:], []]
                found.append(current)
            elif current is None:
                raise Malformed(
                    f"line {first + offset}: output before the first `$ ` command"
                )
            else:
                current[2].append(line)
        if current is None:
            raise Malformed(f"line {first}: a console block with no `$ ` command")
        if not any(current[2]) and index + 1 < len(blocks):
            info2, first2, content2, _ = blocks[index + 1]
            between = lines[end + 1 : first2 - 2]
            if info2 == "json" and not any(between):
                current[2] = list(content2)
    for entry in found:
        while entry[2] and entry[2][-1] == "":
            entry[2].pop()
    return [tuple(entry) for entry in found]


def shim_dir(binary, into):
    """A directory with `sarfar` in it that runs `binary`."""
    shim = Path(into) / "bin"
    shim.mkdir()
    name = "sarfar.exe" if os.name == "nt" else "sarfar"
    try:
        os.symlink(binary, shim / name)
    except OSError:
        shutil.copy2(binary, shim / name)
    return shim


def run(command, workdir, env):
    try:
        done = subprocess.run(
            ["bash", "-c", command],
            cwd=workdir,
            env=env,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            timeout=TIMEOUT_SECONDS,
        )
    except subprocess.TimeoutExpired:
        return [f"<check_readme.py: no exit after {TIMEOUT_SECONDS} seconds>"]
    out = done.stdout.decode("utf-8", errors="replace").rstrip("\n")
    return out.split("\n") if out else []


def main():
    parser = argparse.ArgumentParser(
        description="Re-run the console transcripts of the README and the docs, and diff them."
    )
    parser.add_argument("sarfar", help="the sarfar binary to test, e.g. target/release/sarfar")
    parser.add_argument(
        "--readme",
        action="append",
        metavar="FILE",
        help="a Markdown file to check; may be repeated; default: " + ", ".join(DEFAULT_FILES),
    )
    args = parser.parse_args()

    binary = Path(args.sarfar).resolve()
    if not binary.is_file() or not os.access(binary, os.X_OK):
        print(f"check_readme.py: {args.sarfar} is not an executable file", file=sys.stderr)
        return 2
    files = [Path(f) for f in args.readme] if args.readme else [ROOT / f for f in DEFAULT_FILES]
    commands = []  # (file, line, command, expected)
    counts = {}
    for path in files:
        try:
            found = transcripts(path.read_text(encoding="utf-8"))
        except (OSError, Malformed) as err:
            print(f"check_readme.py: {path}: {err}", file=sys.stderr)
            return 2
        if not found:
            print(f"check_readme.py: {path} has no console transcripts", file=sys.stderr)
            return 2
        counts[path] = len(found)
        commands.extend((path, line, command, expected) for line, command, expected in found)
    fixtures = sorted(p for p in FILES.iterdir() if p.is_file())
    unused = [p.name for p in fixtures if not any(p.name in c for _, _, c, _ in commands)]
    if unused:
        print(
            "check_readme.py: no checked command names "
            + ", ".join(f"scripts/readme-files/{n}" for n in unused)
            + "; delete it or use it",
            file=sys.stderr,
        )
        return 2

    differ = 0
    with tempfile.TemporaryDirectory(prefix="sarfar-readme-") as scratch:
        env = dict(os.environ)
        env["PATH"] = str(shim_dir(binary, scratch)) + os.pathsep + env.get("PATH", "")
        for number, (path, line, command, expected) in enumerate(commands):
            workdir = Path(scratch) / f"cmd{number}"
            shutil.copytree(EXAMPLES, workdir / "examples", symlinks=True)
            for fixture in fixtures:
                shutil.copy2(fixture, workdir / fixture.name)
            actual = run(command, workdir, env)
            shutil.rmtree(workdir, ignore_errors=True)
            where = f"{display(path)}:{line}"
            if actual == expected:
                print(f"ok    {where}  $ {command}")
                continue
            differ += 1
            print(f"DIFF  {where}  $ {command}")
            for row in difflib.unified_diff(
                expected,
                actual,
                fromfile=f"{where} (in the file)",
                tofile="actual output",
                lineterm="",
            ):
                print("      " + row)
    for path, count in counts.items():
        print(f"{count:4d} commands in {display(path)}")
    print(f"{len(commands)} commands, {differ} differ")
    if differ:
        print("If the new output is right, put it in the file in place of the old.")
    return 1 if differ else 0


def display(path):
    """The path as the repository spells it when it is inside it."""
    try:
        return path.resolve().relative_to(ROOT).as_posix()
    except ValueError:
        return str(path)


if __name__ == "__main__":
    sys.exit(main())
