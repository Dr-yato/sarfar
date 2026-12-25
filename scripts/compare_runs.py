#!/usr/bin/env python3
"""Prove that two `sarfar` binaries run programs the same way, byte for byte.

Usage:
    python3 scripts/compare_runs.py OLD_BINARY NEW_BINARY [--jobs N] [--quick | --deep]
        [--filter TEXT] [--timeout SECONDS] [--seed N] [--keep DIR]
        [--peaks-may-differ] [--earlier-memory-stops]

For a change to the interpreter that must not be seen from outside: same
standard output, standard error, exit code, JSON reports, files written, step
counts (where --max-steps stops), memory counts (where --max-memory stops, and
the bytes its message names), and audit logs. The script builds nothing: pass
two binaries.

The corpus:

- every .sfr file under examples/, scripts/readme-files/, and
  scripts/compare-programs/ (small programs written for this script, of what
  an interpreter gets wrong: shadowing, jumps out of nested blocks, loans),
  and bench/*.sfr with the smoke sizes of bench/suite.json;
- every program in a string literal of crates/**/*.rs: a literal with
  `main {`, `test "`, `fn `, or `@entry` in it is taken as it stands, checked or not. A
  program written for `format!` is taken with its `{{` undoubled and the
  constants it names filled in too, a literal that is only statements is
  wrapped in `main { ... }`, declarations a literal misses are taken from the
  literals of the same file that hold them, and so are files it imports; what
  is put together in this way is kept only when OLD_BINARY checks it;
- every ```sarfar block of README.md and docs/*.md that checks.

A program with a comment line `// compare_runs: REASON` is left out, and named
with the reason: a test of what an earlier version did wrong.
Equal programs are run once. The summary says how many check and run.

The modes. OLD_BINARY first runs each program once with an audit log, a step
limit, and a memory limit, which tells its steps and its memory peak. Then
both binaries run it:

- plain, with --output json, with --audit, and with --strict, JSON, and --audit;
- with --max-steps, at limits spread over the program's own steps (its last
  step among them) and from a fixed ladder; with --max-memory, spread over its
  own peak (one byte below it among them), and from a ladder up to 64 MB; and
  with both. These take turns between human output, JSON, and an audit log, so
  the step and memory totals of runs that were stopped are compared as well;
- with SARFAR_RECURSION_LIMIT=50;
- `sarfar test`, plain, in JSON, with --timeout-steps and --max-memory;
- `sarfar call` of each @entry function, with arguments made up from the
  schema that `--list` gives.

A program in scripts/compare-programs/ runs with every step limit from 1 up to
its own steps (400 of them, evenly spread, when it takes more) and with 150
memory limits (a third of both for one of more than 50,000 steps), and must
run to its end. A program that does not check runs once. A program that would
not end (5 million steps or 256 MB are not enough) never runs without
limits. --quick takes every sixth embedded program and few limits; --deep takes
the whole ladders for every program. --seed N picks other limits; the same
seed picks the same ones.

Programs get standard input from a short fixed text, a fixed environment, and
the arguments their own header comment names, else `3 word`. They may read
below the directory they run in; only an embedded program, which has a
directory of its own, may write there, and what it wrote is compared.

What is normalised: nothing when both binaries print the same `--version`.
When they differ, the header of an audit log names the version, and every hash
of the chain, up to the seal, depends on the header. Each log's chain is then
first checked here with SHA-256, record by record, and the seal in standard
error or in the JSON report is compared with the log's last hash; only what
holds is replaced by a placeholder, so a wrong hash still shows. A run that
took longer than --timeout in both binaries has no output to compare: it is
counted and named, never called equal. When only one timed out, both run again
with four times the time, and if that is the same, it is a difference.

With --peaks-may-differ, for a change to when the memory is counted, the
`memory_peak` that ends an audit log may be another one, as far as the new one
keeps the rule of docs/security.md if the old one is no more than the true one:
a log's peak is never below that by more than an eighth of itself, or 1 KiB
when that is more. It may be above the old one, by as much as the old one was
allowed to miss; a new peak further above is accepted too, and counted apart,
since only a version that counts after every operation can tell whether it is
the old one that missed more. The hashes then follow from other lines, and are
checked and replaced as for two versions. Everything else must still be equal:
where a memory limit stops the program, and the count its message names, among
it. The summary says how many peaks differed.

With --earlier-memory-stops, for a change that counts at once what the old
version saw only when it next counted, a run that stops at the memory limit
(SFR-E0109) with the new binary may have gone on with the old one, to its end
or to a later stop: after at least as many steps, where a log says them, and
what it printed until then must be how the old one's output begins. The summary counts these
runs too. Without it, each is a difference. `sarfar test` runs on after a stop,
so its reports are always compared as they are.

Both binaries run at the same relative paths, each in its own copy of the
tree. Where a message gives the whole path of an imported file, the directory
of the tree is replaced by `<tree>`. Differences are printed as unified diffs,
at most MAX_SHOWN of them and MAX_SHOWN_OF_ONE of one program, then the summary.

Exit status: 0 when no run differs, 1 when any does, 2 for a usage or setup
problem (also when an audit log has no step total or memory peak, a program of
scripts/compare-programs/ does not run, or nothing was compared).
"""

import argparse
import difflib
import hashlib
import json
import os
import random
import re
import shlex
import shutil
import subprocess
import sys
import tempfile
import threading
import time
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

try:
    import resource
except ImportError:  # Windows
    resource = None

ROOT = Path(__file__).resolve().parent.parent
OWN = "scripts/compare-programs"
MAX_SHOWN = 30
MAX_SHOWN_OF_ONE = 3  # of one program
DIFF_LINES = 24
LINE_CHARS = 240
PROBE_STEPS = 5_000_000
PROBE_MEMORY = 256 << 20
ENDLESS_STEPS = 100_000  # the step limit of a program that would not end
LONG_STEPS = 200_000  # a program that takes more is run with fewer limits
ADDRESS_SPACE = 6 << 30
TEST_STEPS = 300_000
STDIN = b"3\nada lovelace\n12.50\n\nlast line without an end"
ENV = {"HOME": "/nonexistent", "USER": "ada", "LANG": "C", "SARFAR_GREETING": "hello"}
STEP_LADDER = [
    1, 2, 3, 5, 8, 13, 21, 34, 55, 89, 144, 233, 377, 610, 987, 1597, 2584, 4181,
    6765, 10946, 100_000, 1_000_000,
]  # fmt: skip
MEMORY_LADDER = [
    1, 64, 100, 256, 500, 1000, 1500, 2048, 3000, 4096, 6000, 10_000, 16_384, 40_000,
    100_000, 1 << 20, 64 << 20,
]  # fmt: skip


class Setup(Exception):
    """A problem that is not a difference between the binaries."""


# ---------------------------------------------------------------- the corpus


class Program:
    def __init__(self, label, files, main, args=None, shared=False):
        self.label = label  # where it comes from, for the reader
        self.files = files  # {relative path: text}, empty for a shared one
        self.main = main  # the path given to sarfar, relative to `cwd`
        self.args = args
        self.shared = shared  # runs in the common copy of the repository's files
        self.cwd = ""  # relative to the tree
        self.source = ""
        self.dense = False


ESCAPES = {"n": "\n", "t": "\t", "r": "\r", "0": "\0"}
RAW = re.compile(r'b?r(#*)"')
CONSTANT = re.compile(r"\bconst (\w+): &(?:'static )?str =\s*\Z")
CHAR = re.compile(r"'(\\u\{[0-9a-fA-F_]+\}|\\x..|\\.|[^\\'])'", re.S)


def rust_strings(text):
    """[(line, value, name)] of the string literals of a Rust file, in order;
    `name` when the literal is the value of a constant, else None."""
    found = []
    i, n = 0, len(text)
    line, seen = 1, 0
    while i < n:
        c = text[i]
        if text.startswith("//", i):
            end = text.find("\n", i)
            i = n if end < 0 else end
            continue
        if text.startswith("/*", i):
            end = text.find("*/", i)
            i = n if end < 0 else end + 2
            continue
        if c == "'":  # a character, or a lifetime
            match = CHAR.match(text, i)
            i = match.end() if match else i + 1
            continue
        start, value = i, None
        if c in "br" and not (i and (text[i - 1].isalnum() or text[i - 1] == "_")):
            match = RAW.match(text, i)
            if match:
                close = '"' + match[1]
                end = text.index(close, match.end())
                value, i = text[match.end() : end], end + len(close)
        if value is None and c == '"':
            value, i = rust_string(text, i + 1)
        if value is None:
            i += 1
            continue
        line, seen = line + text.count("\n", seen, start), start
        constant = CONSTANT.search(text, max(0, start - 100), start)
        found.append((line, value, constant and constant[1]))
    return found


def rust_string(text, i):
    """The value of the ordinary literal whose content starts at `i`, and
    where the text after it starts."""
    out = []
    while text[i] != '"':
        if text[i] != "\\":
            out.append(text[i])
            i += 1
            continue
        kind = text[i + 1]
        if kind in "\r\n":  # a line continued: skip to the next word
            i += 2
            while text[i] in " \t\r\n":
                i += 1
        elif kind == "u":
            end = text.index("}", i)
            out.append(chr(int(text[i + 3 : end].replace("_", ""), 16)))
            i = end + 1
        elif kind == "x":
            out.append(chr(int(text[i + 2 : i + 4], 16)))
            i += 4
        else:
            out.append(ESCAPES.get(kind, kind))
            i += 2
    return "".join(out), i + 1


KNOWN = re.compile(r"^// compare_runs: (.*)", re.M)
HAS_MAIN = re.compile(r"^\s*main\s*\{", re.M)
HAS_TEST = re.compile(r'^\s*test "', re.M)
PROGRAM = re.compile(r'\bmain\s*\{|\btest "|\bfn |^@entry\b', re.M)
STATEMENTS = re.compile(r":=|echo\(|print\(|assert|match |for |while |repeat ")
DECLARES = re.compile(
    r"^(?:struct|enum|trait|const)\s+(\w+)|^(\w+)(?:\[[^\]\n]*\])?\([^\n]*\{?\s*$", re.M
)
IMPORT = re.compile(r'^\s*import\s+"([^"\n]+)"', re.M)
MISSING = re.compile(r"^(?:undefined|unknown|cannot find)[^`]*`(\w+)`")


class Checker:
    """`OLD check`, for putting programs together out of string literals."""

    def __init__(self, binary, scratch):
        self.binary = binary
        self.scratch = scratch
        self.count = 0
        self.lock = threading.Lock()

    def check(self, files, main):
        """None when it checks, else the names it misses."""
        with self.lock:
            self.count += 1
            where = self.scratch / f"check{self.count}"
        write_files(where, files)
        try:
            done = subprocess.run(
                [self.binary, "check", "--output", "json", main],
                cwd=where,
                env=ENV,
                stdin=subprocess.DEVNULL,
                capture_output=True,
                timeout=60,
            )
        except subprocess.TimeoutExpired:
            return set()
        finally:
            shutil.rmtree(where, ignore_errors=True)
        if done.returncode == 0:
            return None
        try:
            diagnostics = json.loads(done.stdout)["diagnostics"]
        except (ValueError, KeyError):
            return set()
        names = (MISSING.match(d["message"]) for d in diagnostics)
        return {m[1] for m in names if m}


def write_files(where, files):
    for name, text in files.items():
        path = where / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(text.encode("utf-8", errors="surrogatepass"))


class RustFile:
    def __init__(self, path):
        self.label = path.relative_to(ROOT).as_posix()
        self.strings = rust_strings(path.read_text(encoding="utf-8"))
        self.declares = {}  # name -> [(line, text)]
        self.constants = {name: text for _, text, name in self.strings if name}
        for line, text, _ in self.strings:
            if "{" not in text or HAS_MAIN.search(text):
                continue
            for match in DECLARES.finditer(text):
                self.declares.setdefault(match[1] or match[2], []).append((line, text))

    def imported(self, line, text, files):
        """Add the files `text` imports to `files`, when the literals around
        it hold them: a path, then its content."""
        for wanted in IMPORT.findall(text):
            if ".." in wanted or wanted.startswith("/") or not wanted.endswith(".sfr"):
                continue
            if wanted in files:
                continue
            near = [
                (abs(at - line), self.strings[i + 1][1])
                for i, (at, value, _) in enumerate(self.strings[:-1])
                if value.rsplit("/", 1)[-1] == wanted.rsplit("/", 1)[-1]
                and "\n" in self.strings[i + 1][1]
            ]
            if near:
                content = min(near, key=lambda pair: pair[0])[1]
                files[wanted] = content
                self.imported(line, content, files)

    def filled(self, template):
        """The text of a `format!` template: its braces undoubled, the
        constants of the file put where a line starts with their name, and a
        line that is only another argument (declarations, as a rule) left
        out, for `complete` to find."""

        def argument(match):
            return self.constants.get(match[1], "" if match[2] else match[0])

        # In the template `{{` is a brace of the program, `{x}` an argument.
        text = template.replace("{{", "\0").replace("}}", "\1")
        text = re.sub(r"^\{(\w*)\}(\s*$)?", argument, text, flags=re.M)
        return text.replace("\0", "{").replace("\1", "}")

    def nearest(self, name, line):
        """The literals that declare `name`: the closest above first."""
        return sorted(self.declares.get(name, []), key=lambda d: (d[0] > line, abs(d[0] - line)))


def complete(checker, rust, line, body, tries):
    """`body` with the declarations it misses in front, as (files, text), or
    None when nothing here makes it check. `tries` is a budget of checks."""
    if tries[0] <= 0:
        return None
    tries[0] -= 1
    files = {}
    rust.imported(line, body, files)
    files["prog.sfr"] = body
    missing = checker.check(files, "prog.sfr")
    if missing is None:
        return files
    for name in sorted(missing):
        for _, text in rust.nearest(name, line)[:3]:
            if text not in body:
                found = complete(checker, rust, line, text + "\n" + body, tries)
                if found:
                    return found
        break  # without this name it cannot check, whatever the others are
    return None


def embedded(checker, pool, quick, wanted):
    """The programs in the string literals of the Rust sources."""
    paths = sorted((ROOT / "crates").rglob("*.rs"))
    jobs, seen = [], set()
    for path in paths:
        if "target" in path.relative_to(ROOT).parts:
            continue
        rust = RustFile(path)
        for line, text, _ in rust.strings:
            whole = PROGRAM.search(text) and ("\n" in text or "{" in text)
            if text in seen or not (whole or STATEMENTS.search(text)):
                continue
            seen.add(text)
            label = f"{rust.label}:{line}"
            if wanted(label):
                jobs.append((rust, line, text, whole, label))
    if quick:
        jobs = jobs[::6]

    def build(job):
        rust, line, text, whole, label = job
        body = text
        if not (re.search(r"\bmain\s*\{|^@entry\b", text, re.M) or HAS_TEST.search(text)):
            body = "main {\n" + text + "\n}\n"
        elif "{{" in text:
            body = rust.filled(text)
        files = complete(checker, rust, line, body, [8])
        programs = []
        if files:
            programs.append(Program(label, files, "prog.sfr"))
        if whole and not (files and files["prog.sfr"] == text):
            programs.append(Program(label, {"prog.sfr": text}, "prog.sfr"))
        return programs

    return [program for made in pool.map(build, jobs) for program in made]


def documented(checker, pool, quick, wanted):
    """The programs of the documentation that check."""
    blocks = []
    for path in [ROOT / "README.md", *sorted((ROOT / "docs").glob("*.md"))]:
        text = path.read_text(encoding="utf-8")
        for match in re.finditer(r"^```(?:sarfar|sfr)[^\n]*\n(.*?)^```", text, re.M | re.S):
            line = text.count("\n", 0, match.start()) + 1
            label = f"{path.relative_to(ROOT).as_posix()}:{line}"
            if wanted(label):
                blocks.append((label, {"prog.sfr": match[1]}))
    if quick:
        blocks = blocks[::6]
    checks = pool.map(lambda block: checker.check(block[1], "prog.sfr") is None, blocks)
    return [Program(label, files, "prog.sfr") for (label, files), ok in zip(blocks, checks) if ok]


def own_arguments(source, name):
    """The arguments the program's header comment runs it with, if any."""
    for line in re.findall(r"^//.*\bsarfar run\b(.*)$", source, re.M):
        before, dashes, after = line.partition(" -- ")
        if dashes and name in before and "[" not in after:
            return shlex.split(after)
    return None


def repository(wanted):
    """The .sfr files of the repository, which run where they are."""
    suite = json.loads((ROOT / "bench" / "suite.json").read_text(encoding="utf-8"))
    sizes = {p["name"]: str(p["smoke_size"]) for p in suite["programs"]}
    paths = []
    for part in [OWN, "examples", "scripts/readme-files"]:
        paths += sorted((ROOT / part).rglob("*.sfr"))
    paths += sorted((ROOT / "bench").glob("*.sfr"))
    programs = []
    for path in paths:
        label = path.relative_to(ROOT).as_posix()
        if not wanted(label):
            continue
        program = Program(label, {}, label, shared=True)
        program.source = path.read_text(encoding="utf-8")
        program.args = own_arguments(program.source, path.name)
        if label.startswith("bench/"):
            program.args = [sizes[path.stem]] if path.stem in sizes else ["5"]
        program.dense = label.startswith(OWN)
        programs.append(program)
    return programs


def corpus(args, checker, pool):
    def wanted(label):
        return args.filter is None or args.filter in label

    programs = repository(wanted)
    programs += embedded(checker, pool, args.quick, wanted)
    programs += documented(checker, pool, args.quick, wanted)
    unique, seen, left_out = [], set(), []
    for program in programs:
        source = program.source or program.files.get(program.main, "")
        known = KNOWN.search(source)
        if known:
            left_out.append(f"{program.label}: {known[1]}")
            continue
        if not program.shared:
            key = json.dumps(sorted(program.files.items()))
            if key in seen:
                continue
            seen.add(key)
            program.source = program.files[program.main]
            program.cwd = f"embedded/{len(seen):04d}"
        unique.append(program)
    for line in left_out:
        print(f"NOT compared, an earlier version is known to be wrong: {line}")
    return unique


# ---------------------------------------------------------------- running


class Binary:
    def __init__(self, path, tree):
        self.path = path
        self.tree = tree
        try:
            done = subprocess.run([path, "--version"], capture_output=True, timeout=60)
        except (OSError, subprocess.TimeoutExpired) as err:
            raise Setup(f"{path} --version: {err}")
        words = done.stdout.decode("utf-8", errors="replace").split()
        if done.returncode != 0 or len(words) < 2 or words[0] != "sarfar":
            raise Setup(f"{path} does not print a version as sarfar does")
        self.version = words[1]


class Outcome:
    """What one run did: its exit code, output, audit log, and files."""

    def __init__(self, code, out, err, log, written):
        self.code = code  # None: no exit within the time
        self.parts = {"stdout": out, "stderr": err, "audit log": log}
        for name, content in written.items():
            self.parts[f"file {name}"] = content


READS_INPUT = re.compile(r"\bread_(?:line|input)\(")
HASHED = re.compile(rb'^(\{.*),"hash":"([0-9a-f]{64})"\}\n$', re.S)


def end_record(log):
    """The last record of a log, when it is `end`."""
    try:
        last = json.loads(log.splitlines()[-1])
    except (ValueError, IndexError):
        return None
    return last if last.get("record") == "end" else None


def without_version(outcome, version):
    """Replace the version in the audit log's header, and the hashes that
    depend on it as far as they are the right ones."""
    log = outcome.parts["audit log"]
    if not log or outcome.code is None:
        return
    previous, lines, seal = b"0" * 64, [], None
    for line in log.splitlines(keepends=True):
        match = HASHED.match(line)
        body = match[1] + b"}" if match else b""
        if not match or hashlib.sha256(previous + body).hexdigest().encode() != match[2]:
            lines.append(line)  # not a hash that follows: left as it is
            previous, seal = match[2] if match else b"", None
            continue
        previous = seal = match[2]
        lines.append(match[1] + b',"hash":"<follows from the line before>"}\n')
    if lines and lines[0].startswith(b'{"record":"header"'):
        named = b'"sarfar":"' + version.encode() + b'"'
        lines[0] = lines[0].replace(named, b'"sarfar":"<version>"', 1)
    outcome.parts["audit log"] = b"".join(lines)
    if seal:
        human, report = b"audit seal: " + seal, b'"audit_seal": "' + seal + b'"'
        err, out = outcome.parts["stderr"], outcome.parts["stdout"]
        if err.endswith(human + b"\n"):
            outcome.parts["stderr"] = err[: -len(seal) - 1] + b"<last hash of the log>\n"
        head, found, tail = out.rpartition(report)
        if found:
            outcome.parts["stdout"] = head + b'"audit_seal": "<last hash of the log>"' + tail


PEAK = re.compile(rb'("record":"end",.*"memory_peak":)(\d+)')


def without_peak(old, new):
    """Replace the memory peak of two audit logs when the new one may be that
    of the same run. `other` or `higher` when they were different ones, the
    second when the old one would have broken the rule."""
    logs = [outcome.parts["audit log"] or b"" for outcome in (old, new)]
    ends = [PEAK.search(log) for log in logs]
    if not all(ends):
        return None
    a, b = (int(end[2]) for end in ends)
    if a == b or a > b + max(b // 8, 1024):
        return None
    for outcome, log, end in zip((old, new), logs, ends):
        outcome.parts["audit log"] = log[: end.start(2)] + b"<peak>" + log[end.end(2) :]
    return "higher" if b > a + max(a // 8, 1024) else "other"


def memory_stop(outcome, in_json):
    """(what the program printed, its steps when a log says them, whether the
    memory limit stopped it), or None when that cannot be told."""
    out, err = outcome.parts["stdout"], outcome.parts["stderr"]
    if out is None:
        return None
    stopped = b"error[SFR-E0109]" in err
    if in_json:
        try:
            report = json.loads(out)
            out = report["stdout"].encode()
            stopped = any(d["id"] == "SFR-E0109" for d in report["diagnostics"])
        except (ValueError, KeyError, TypeError, AttributeError):
            return None
    end = end_record(outcome.parts["audit log"] or b"")
    return out, end and end["steps"], stopped


def tests_of(outcome):
    """{test: (its result, what is told of it)} of a `sarfar test`, or None."""
    lines = (outcome.parts["stdout"] or b"").split(b"\n")
    tests, name = {}, None
    for line in lines:
        ran = re.match(rb"test (.*) \.\.\. (\w+)$", line)
        told = re.match(rb"---- (.*) ----$", line)
        if ran and name is None:
            tests[ran[1]] = [ran[2], b""]
        elif told and told[1] in tests:
            name = told[1]
        elif line.startswith(b"test result: "):
            return tests
        elif name is not None:
            tests[name][1] += line + b"\n"
    return None


def earlier_test_stops(old, new):
    """Whether two runs of tests differ only in tests that the memory limit
    stopped at an operation they passed before, or at the same one."""
    a, b = tests_of(old), tests_of(new)
    if not a or not b or a.keys() != b.keys() or old.parts["stderr"] != new.parts["stderr"]:
        return False
    for name, (result, told) in b.items():
        printed, stop, _ = told.partition(b"error[SFR-E0109]")
        if a[name] != [result, told] and not (stop and a[name][1].startswith(printed.rstrip(b"\n"))):
            # What a test that passes printed is not told.
            if not (stop and a[name] == [b"ok", b""]):
                return False
    return True


def earlier_stop(old, new, mode):
    """Whether the runs differ only in that the memory limit stopped the new
    one at an operation the old one passed."""
    if old.parts.keys() != new.parts.keys():
        return False
    if mode.command == "test":
        return earlier_test_stops(old, new)
    in_json = "json" in mode.options
    a, b = memory_stop(old, in_json), memory_stop(new, in_json)
    if not a or not b or not b[2]:
        return False
    # A stop while the constants are worked out tells their steps, which are
    # not among those of `main`: the old one may have reached its first op.
    in_order = not a[1] or b[1] is not None and b[1] <= a[1]
    return a[0].startswith(b[0]) and in_order


class Mode:
    def __init__(self, name, command, options=(), audit=False, env=None, args=False):
        self.name = name
        self.command = command
        self.options = list(options)
        self.audit = audit
        self.env = env or {}
        self.args = args  # whether the program's arguments follow


class Runner:
    def __init__(self, old, new, timeout, peaks=False, stops=False):
        self.old, self.new = old, new
        self.timeout = timeout
        self.peaks = peaks  # whether memory peaks may differ
        self.other_peaks = Counter()
        self.stops_earlier = stops  # whether memory stops may come earlier
        self.earlier = 0
        self.lock = threading.Lock()
        self.by_mode = Counter()
        self.stops = Counter()  # diagnostics that ended audited runs
        self.totals = 0  # audit logs with a step total and a memory peak
        self.logs = 0
        self.timeouts = []
        self.differences = []
        self.differ = Counter()  # per program
        self.shown = 0

    def command(self, program, mode):
        head = [mode.command, program.main]
        options = list(mode.options)
        if mode.command == "call":
            head.append(options.pop(0))
        if mode.audit:
            options += ["--audit", f"{program_id(program)}.jsonl"]
        if "read_file(" in program.source:
            options.append("--allow-read=.")
        if "write_file(" in program.source and not program.shared:
            options.append("--allow-write=.")
        if re.search(r"\benv\(", program.source):
            options.append("--allow-env")
        command = head + options
        if mode.args and "args()" in program.source:
            command += ["--", *(program.args or ["3", "word"])]
        return command

    def run(self, binary, program, mode, timeout=None):
        cwd = binary.tree / program.cwd
        try:
            done = subprocess.run(
                [binary.path, *self.command(program, mode)],
                cwd=cwd,
                env={**ENV, **mode.env},
                input=STDIN if READS_INPUT.search(program.source) else b"",
                capture_output=True,
                timeout=timeout or self.timeout,
            )
            code, out, err = done.returncode, done.stdout, done.stderr
        except subprocess.TimeoutExpired:
            code = out = err = None
        log = None
        if mode.audit:
            path = cwd / f"{program_id(program)}.jsonl"
            if path.exists():
                log = path.read_bytes()
                path.unlink()
        if code is not None:  # an imported file is named by its whole path
            tree = os.fsencode(binary.tree)
            out, err = out.replace(tree, b"<tree>"), err.replace(tree, b"<tree>")
        written = {}
        if not program.shared and "write_file(" in program.source:
            written = changed_files(cwd, program.files)
        return Outcome(code, out, err, log, written)

    def compare(self, program, mode):
        """Run both; the old one's outcome, or None when it did not end."""
        old = self.run(self.old, program, mode)
        new = self.run(self.new, program, mode)
        if (old.code is None) != (new.code is None):
            old = self.run(self.old, program, mode, 4 * self.timeout)
            new = self.run(self.new, program, mode, 4 * self.timeout)
        log = old.parts["audit log"]
        end = end_record(log) if log else None
        if end and not (type(end.get("steps")) is type(end.get("memory_peak")) is int):
            raise Setup(f"{program.label}: the audit log's end has no steps or no memory_peak")
        with self.lock:
            self.by_mode[mode.name] += 1
            self.logs += log is not None
            self.totals += end is not None
            if end:
                self.stops[end["diagnostic"] or "finished"] += 1
            if old.code is None and new.code is None:
                self.timeouts.append((program, mode))
                return None
        if self.old.version != self.new.version or self.peaks:
            without_version(old, self.old.version)
            without_version(new, self.new.version)
        peak = without_peak(old, new) if self.peaks else None
        if peak:
            with self.lock:
                self.other_peaks[peak] += 1
        if old.code != new.code or old.parts != new.parts:
            if self.stops_earlier and earlier_stop(old, new, mode):
                with self.lock:
                    self.earlier += 1
                return old
            with self.lock:
                self.differences.append((program, mode, difference(old, new)))
                self.differ[program.label] += 1
                if self.shown < MAX_SHOWN and self.differ[program.label] <= MAX_SHOWN_OF_ONE:
                    self.shown += 1
                    self.show(*self.differences[-1])
        return old

    def show(self, program, mode, rows):
        env = "".join(f"{k}={v} " for k, v in mode.env.items())
        command = shlex.join(self.command(program, mode))
        print(f"DIFF  {program.label}  [{mode.name}]")
        print(f"      in {program.cwd or '.'}: {env}sarfar {command}")
        for row in rows:
            print("      " + row)
        sys.stdout.flush()


def program_id(program):
    return "audit-" + hashlib.sha256(program.label.encode()).hexdigest()[:12]


def changed_files(cwd, files):
    """What the program wrote below `cwd`, which is then put back."""
    written = {}
    for path in sorted(cwd.rglob("*")):
        if not path.is_file():
            continue
        name = path.relative_to(cwd).as_posix()
        content = path.read_bytes()
        original = files.get(name)
        if original is None:
            path.unlink()
        elif original.encode("utf-8", errors="surrogatepass") != content:
            write_files(cwd, {name: original})
        else:
            continue
        written[name] = content
    return written


def difference(old, new):
    """A short unified diff of two outcomes."""

    def exit_text(outcome):
        return "no exit in time" if outcome.code is None else f"exit code {outcome.code}"

    rows = []
    if old.code != new.code:
        rows.append(f"{exit_text(old)} (old), {exit_text(new)} (new)")
    for part in sorted(set(old.parts) | set(new.parts), key=str):
        a, b = old.parts.get(part), new.parts.get(part)
        if a == b:
            continue
        a, b = (
            ["<none>"] if x is None else x.decode("utf-8", errors="backslashreplace").split("\n")
            for x in (a, b)
        )
        rows += difflib.unified_diff(a, b, f"{part} (old)", f"{part} (new)", n=1, lineterm="")
    if len(rows) > DIFF_LINES:
        rows[DIFF_LINES:] = [f"... {len(rows) - DIFF_LINES} more lines"]
    return [around_change(rows, i) for i in range(len(rows))]


def around_change(rows, i):
    """Row `i`, and when it is long, the part of it where it differs from the
    first row of the other side after or before it."""
    row = rows[i]
    if len(row) <= LINE_CHARS:
        return row
    start = 0
    other = {"-": "+", "+": "-"}.get(row[0])
    if other:
        nearest = sorted(range(len(rows)), key=lambda j: abs(j - i))
        partner = next((rows[j] for j in nearest if rows[j][:1] == other), "")
        same = len(os.path.commonprefix([row[1:], partner[1:]]))
        start = max(0, same - LINE_CHARS // 2)
    cut = row[1 + start : 1 + start + LINE_CHARS]
    more = len(row) - 1 - start - len(cut)
    return row[0] + ("... " if start else "") + cut + (" ..." if more else "")


# ---------------------------------------------------------------- the modes


def spread(rng, total, ladder, count):
    """`count` limits for a program that takes `total`: just under it, then in
    turns one at random below it and one of the ladder."""
    picks = [max(total - 1, 1)]
    reachable = [n for n in ladder if n < total] or ladder[:1]
    while len(picks) < count:
        picks.append(rng.choice(reachable) if len(picks) % 2 == 0 else rng.randint(1, total))
    return sorted(set(picks))


def evenly(total, count):
    """Every limit from 1 to `total`, or `count` of them with both ends."""
    if total <= count:
        return list(range(1, total + 1))
    return sorted({1 + (total - 1) * i // (count - 1) for i in range(count)})


def limited(name, flag, limits, start):
    """One mode per limit, taking turns between the three ways to look at
    a run. The audit log says most, so it gets every other turn."""
    modes = []
    for i, limit in enumerate(limits, start):
        options = [flag, str(limit)]
        if i % 2 == 0:
            modes.append(Mode(name, "run", options, audit=True, args=True))
        elif i % 4 == 1:
            modes.append(Mode(name, "run", options + ["--output", "json"], args=True))
        else:
            modes.append(Mode(name, "run", options, args=True))
    return modes


def run_modes(program, rng, depth, end):
    """The modes of `sarfar run` for a program whose probe ended as `end`."""
    steps, peak = max(end["steps"], 1), max(end["memory_peak"], 1)
    endless = end["diagnostic"] in ("SFR-E0064", "SFR-E0109")
    if endless:
        steps = min(steps, ENDLESS_STEPS)
    ceiling = str(ENDLESS_STEPS if endless else PROBE_STEPS)
    modes = []
    if not endless:
        modes += [
            Mode("run", "run", args=True),
            Mode("run --audit", "run", audit=True, args=True),
        ]
        if depth != "quick":
            modes += [
                Mode("run --output json", "run", ["--output", "json"], args=True),
                Mode(
                    "run --strict --output json --audit",
                    "run",
                    ["--strict", "--output", "json"],
                    audit=True,
                    args=True,
                ),
            ]
    few = {"quick": 1, "default": 3, "deep": 12}[depth]
    if steps > LONG_STEPS and depth == "default":
        few = 2
    step_limits = spread(rng, steps, STEP_LADDER, few)
    memory_limits = spread(rng, peak, MEMORY_LADDER, few)
    if depth == "deep":
        # Never past its own steps: this run has no memory limit.
        step_limits = sorted({*step_limits, *(n for n in STEP_LADDER if n < steps)})
        memory_limits = sorted({*memory_limits, *MEMORY_LADDER})
    if program.dense:
        share = 8 if depth == "quick" else 3 if steps > LONG_STEPS // 4 else 1
        step_limits = evenly(steps, 400 // share)
        memory_limits = evenly(peak + peak // 8, 150 // share)
    turn = rng.randrange(4)
    modes += limited("run --max-steps", "--max-steps", step_limits, turn)
    # Neither a memory nor an output limit ends a loop that does nothing.
    also = ["--max-steps", ceiling] if endless else []
    for mode in limited("run --max-memory", "--max-memory", memory_limits, turn + 1):
        mode.options += also
        modes.append(mode)
    if depth != "quick" or program.dense:
        both = ["--max-steps", str(rng.randint(1, steps))]
        both += ["--max-memory", str(rng.randint(1, peak))]
        modes += [
            Mode("run, both limits", "run", both, audit=True, args=True),
            Mode(
                "run, recursion limit 50",
                "run",
                ["--max-steps", ceiling],
                audit=True,
                env={"SARFAR_RECURSION_LIMIT": "50"},
                args=True,
            ),
        ]
    if program.dense or depth == "deep":
        limit = ["--max-output", str(rng.randint(0, 60)), *also]
        modes.append(Mode("run --max-output", "run", limit, args=True))
    return modes


def compare_tests(runner, program, rng, depth):
    """`sarfar test`. Its report has no step counts, so where a small limit
    stops each test is what tells them."""
    base = ["--timeout-steps", str(TEST_STEPS)]
    json_out = ["--output", "json"]
    first = runner.compare(program, Mode("test --timeout-steps", "test", base + json_out))
    if first is None:
        return
    modes = []
    if b"SFR-E0064" not in first.parts["stdout"]:
        modes.append(Mode("test", "test"))
    few = {"quick": 1, "default": 4, "deep": 16}[depth]
    if program.dense:
        steps, memory = evenly(400, 40 if depth == "quick" else 200), MEMORY_LADDER
    else:
        steps, memory = rng.sample(range(1, 200), few), rng.sample(MEMORY_LADDER, min(few, 3))
    if depth == "deep":
        memory = MEMORY_LADDER
    for n in steps:
        modes.append(Mode("test --timeout-steps", "test", ["--timeout-steps", str(n), *json_out]))
    for n in memory:
        modes.append(Mode("test --max-memory", "test", [*base, "--max-memory", str(n)]))
    if depth != "quick":
        env = {"SARFAR_RECURSION_LIMIT": "50"}
        modes.append(Mode("test, recursion limit 50", "test", base + json_out, env=env))
    for mode in modes:
        runner.compare(program, mode)


def example_value(schema, whole, rng, depth=0):
    """A JSON value that fits a schema of `sarfar call --list`."""

    def inner(part):
        return example_value(part, whole, rng, depth + 1)

    if "$ref" in schema:
        name = schema["$ref"].rsplit("/", 1)[-1].replace("~1", "/").replace("~0", "~")
        definitions = {**whole.get("$defs", {}), **schema.get("$defs", {})}
        return inner(definitions.get(name, {}))
    if "const" in schema:
        return schema["const"]
    if "enum" in schema:
        return rng.choice(schema["enum"])
    for choice in ("anyOf", "oneOf"):
        if choice in schema:
            options = schema[choice]
            return inner(options[-1] if depth > 6 else rng.choice(options))
    kind = schema.get("type")
    if isinstance(kind, list) or "pattern" in schema:
        return "2026-03-15" if schema.get("format") == "date" else rng.choice(["19.99", "0.5", "3"])
    if kind == "object":
        properties = schema.get("properties")
        if properties is None:
            return {}
        required = schema.get("required", [])
        return {k: inner(v) for k, v in properties.items() if k in required or rng.random() < 0.5}
    if kind == "array":
        if "prefixItems" in schema:
            return [inner(item) for item in schema["prefixItems"]]
        return [] if depth > 6 else [inner(schema.get("items", {})) for _ in range(2)]
    simple = {"integer": 3, "number": 2.5, "boolean": True, "string": "ada", "null": None}
    return simple.get(kind, 1)


def compare_calls(runner, program, rng, depth):
    """`sarfar call` of every entry, with arguments from its schema.
    Returns whether there was one."""
    listed = runner.run(runner.old, program, Mode("call", "call", ["--list", "--output", "json"]))
    try:
        entries = json.loads(listed.parts["stdout"] or b"")["entries"]
    except (ValueError, KeyError):
        return False
    for entry in entries:
        given = {
            p["name"]: example_value(p["schema"], {**entry, **p["schema"]}, rng)
            for p in entry["parameters"]
        }
        call = [entry["name"], "--args", json.dumps(given), "--max-steps"]
        modes = [Mode("call", "call", call + [str(PROBE_STEPS)], audit=True)]
        if depth != "quick":
            modes += [
                Mode("call", "call", call + [str(rng.randint(1, 60)), "--output", "json"]),
                Mode("call", "call", call + [str(rng.randint(1, 60))], audit=True),
                Mode("call", "call", call + ["5000", "--max-memory", str(rng.randint(1, 3000))]),
            ]
        for mode in modes:
            runner.compare(program, mode)
    return bool(entries)


def compare_program(runner, program, depth, seed):
    """Every mode of one program. Returns how the old binary's probe went:
    `no check`, `no main`, `finished`, `endless`, or `stopped`."""
    # The source, not the label: an edit above a program in a test file does
    # not change its limits.
    rng = random.Random(f"{seed}:{program.source}")
    probe_options = ["--max-steps", str(PROBE_STEPS), "--max-memory", str(PROBE_MEMORY)]
    probe = runner.run(runner.old, program, Mode("probe", "run", probe_options, True, args=True))
    end = end_record(probe.parts["audit log"] or b"")
    has_tests = HAS_TEST.search(program.source)
    if probe.code is None or end is None:
        # Nothing ran: it does not check, or it has no `main`.
        json_out = rng.random() < 0.5
        options = ["--output", "json"] if json_out else []
        runner.compare(program, Mode("run, not checked", "run", options, args=True))
        status = "no check"
    else:
        for mode in run_modes(program, rng, depth, end):
            runner.compare(program, mode)
        endless = end["diagnostic"] in ("SFR-E0064", "SFR-E0109")
        status = "endless" if endless else end["status"]
    if program.dense and status != "finished":
        raise Setup(f"{program.label} does not run to its end with {runner.old.path}: {status}")
    if has_tests:
        listed = runner.run(runner.old, program, Mode("list", "test", ["--list"]))
        if listed.code == 0:
            compare_tests(runner, program, rng, depth)
            status = "no main" if status == "no check" else status
    if "@entry" in program.source and compare_calls(runner, program, rng, depth):
        status = "no main" if status == "no check" else status
    return status


# ---------------------------------------------------------------- main


def plant(tree, programs):
    """One copy of everything the programs run on."""
    for part in ["examples", "scripts/readme-files", OWN, "bench"]:
        if (ROOT / part).is_dir():
            shutil.copytree(ROOT / part, tree / part, symlinks=True)
    for program in programs:
        if not program.shared:
            write_files(tree / program.cwd, program.files)


def compare_all(args, scratch):
    trees = [scratch / "old", scratch / "new"]
    paths = [Path(args.old).resolve(), Path(args.new).resolve()]
    for path, given in zip(paths, [args.old, args.new]):
        if not path.is_file() or not os.access(path, os.X_OK):
            raise Setup(f"{given} is not an executable file")
    old, new = (Binary(str(path), tree) for path, tree in zip(paths, trees))
    depth = "quick" if args.quick else "deep" if args.deep else "default"
    started = time.monotonic()
    with ThreadPoolExecutor(args.jobs) as pool:
        programs = corpus(args, Checker(old.path, scratch), pool)
        if not programs:
            raise Setup("no program" + (f" has {args.filter!r} in its name" if args.filter else ""))
        for tree in trees:
            plant(tree, programs)
        built = time.monotonic()
        print(f"old: sarfar {old.version}  {paths[0]}")
        print(f"new: sarfar {new.version}  {paths[1]}")
        print(f"{len(programs)} programs, put together in {built - started:.0f} s")
        sys.stdout.flush()
        runner = Runner(old, new, args.timeout, args.peaks_may_differ, args.earlier_memory_stops)
        # Those with the most limits first, so that no thread ends up alone.
        order = sorted(programs, key=lambda p: not p.dense)
        try:
            states = Counter(
                pool.map(lambda p: compare_program(runner, p, depth, args.seed), order)
            )
        except BaseException:
            pool.shutdown(wait=False, cancel_futures=True)
            raise
    summary(runner, programs, states, time.monotonic() - built)
    if not runner.by_mode:
        raise Setup("nothing was compared")
    return 1 if runner.differences else 0


def summary(runner, programs, states, seconds):
    checked = len(programs) - states["no check"]
    print(
        f"programs: {len(programs)}; {checked} check: {states['finished']} run to their end, "
        f"{states['stopped']} stop with a diagnostic, {states['endless']} would never end, "
        f"{states['no main']} have only tests or entries; {states['no check']} do not check"
    )
    total = sum(runner.by_mode.values())
    print(f"runs compared: {total} pairs in {seconds:.0f} s")
    for name, count in sorted(runner.by_mode.items()):
        print(f"  {count:6d}  {name}")
    print(f"audit logs: {runner.logs}, {runner.totals} of them with a step total and a memory peak")
    if runner.peaks:
        print(
            f"  {runner.other_peaks['other']} of them with another memory peak, and "
            f"{runner.other_peaks['higher']} with one that the old binary missed by more than it may"
        )
    if runner.stops_earlier:
        print(f"stopped earlier at the memory limit: {runner.earlier}")
    print("  how they ended: " + ", ".join(f"{k} {v}" for k, v in runner.stops.most_common()))
    if runner.timeouts:
        print(f"NOT compared, no exit in {runner.timeout:g} s in either binary: {len(runner.timeouts)}")
        for program, mode in runner.timeouts[:10]:
            print(f"  {program.label}  [{mode.name}]")
    print(f"differences: {len(runner.differences)} runs of {len(runner.differ)} programs")
    if runner.differences:
        if len(runner.differences) > runner.shown:
            print(f"  {runner.shown} of them are shown above; the programs with the most:")
            for label, count in runner.differ.most_common(10):
                print(f"  {count:6d}  {label}")
        by_mode = Counter(mode.name for _, mode, _ in runner.differences)
        print("  " + ", ".join(f"{name}: {count}" for name, count in by_mode.most_common()))


def main():
    parser = argparse.ArgumentParser(
        description="Run two sarfar binaries on the same programs and compare all they do."
    )
    parser.add_argument("old", metavar="OLD_BINARY", help="the binary whose behaviour is right")
    parser.add_argument("new", metavar="NEW_BINARY", help="the binary to test")
    parser.add_argument("--jobs", type=int, default=3, metavar="N", help="threads; default 3")
    size = parser.add_mutually_exclusive_group()
    size.add_argument("--quick", action="store_true", help="fewer programs and limits, some seconds")
    size.add_argument("--deep", action="store_true", help="many more limits, ten minutes")
    parser.add_argument("--filter", metavar="TEXT", help="only programs whose name (file:line) has TEXT")
    parser.add_argument(
        "--timeout", type=float, default=20, metavar="S", help="seconds for one run; default 20"
    )
    parser.add_argument("--seed", type=int, default=0, metavar="N", help="pick other limits")
    parser.add_argument("--keep", metavar="DIR", help="leave the programs in DIR (made; must not exist)")
    parser.add_argument(
        "--peaks-may-differ",
        action="store_true",
        help="accept another memory peak in an audit log when both can be that of one run",
    )
    parser.add_argument(
        "--earlier-memory-stops",
        action="store_true",
        help="accept a run that the memory limit stops at an earlier operation than before",
    )
    args = parser.parse_args()
    if args.jobs < 1 or args.timeout <= 0:
        parser.error("--jobs and --timeout must be more than 0")
    if resource:
        # Of each run, so that a binary that goes wrong does not take the
        # machine with it. More than a worker of --strict sets for itself.
        _, most = resource.getrlimit(resource.RLIMIT_AS)
        if most == resource.RLIM_INFINITY or most > ADDRESS_SPACE:
            resource.setrlimit(resource.RLIMIT_AS, (ADDRESS_SPACE, most))
    try:
        if args.keep:
            scratch = Path(args.keep).resolve()
            scratch.mkdir(parents=True)
            return compare_all(args, scratch)
        with tempfile.TemporaryDirectory(prefix="sarfar-compare-") as scratch:
            return compare_all(args, Path(scratch).resolve())
    except (Setup, OSError) as err:
        print(f"compare_runs.py: {err}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
