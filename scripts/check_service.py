#!/usr/bin/env python3
"""Go through docs/service.md on a real PostgreSQL: run every command of its
console transcripts, from first to last, in one shell, and compare what it
prints with what the document says.

    python3 scripts/check_service.py target/release/sarfar DIR:PORT [--write]

DIR:PORT is a server as scripts/test_databases.sh starts one: a socket in DIR
where `postgres` is taken without a password, and 127.0.0.1 at PORT. That
script runs this one. `--write` puts what was printed into the document in
place of what it says: read the difference before you keep it.

Before the first command stands what a person does once, and what the document
shows without running it: the databases `books` and `books_test` with the
tables and the rights of examples/billing, and the user `clerk`, whose
password is in `clerk.pw`.
The commands run in a copy of examples/billing, with `sarfar` and `agent.py`
at hand. What differs from run to run is the same on both sides when they are
compared: times, ids of calls, hashes, and the port.
"""

import difflib
import os
import re
import shutil
import signal
import socket
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DOCUMENT = ROOT / "docs" / "service.md"
BILLING = ROOT / "examples" / "billing"
PASSWORD = "scratch-0f3c9e55a1"
# The port of the document, and of `sarfar serve` when none is named.
PORT = "7370"


def same(text):
    """`text` without what differs from run to run."""
    text = re.sub(r"\d{8}T\d{6}\.\d{3}Z(-\d+-\d+)?", "TIME", text)
    text = re.sub(r"\b\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z", "TIME", text)
    text = re.sub(r"\b[0-9a-f]{64}\b", "HASH", text)
    return re.sub(r"\b\d+ms\b", "Nms", text)


def transcripts(lines):
    """Each console block as (its first line, its end, its commands): a
    command is what follows `$ `, and its output the lines after it."""
    at = 0
    while at < len(lines):
        if lines[at] != "```console":
            at += 1
            continue
        end = lines.index("```", at + 1)
        commands = []
        for line in lines[at + 1 : end]:
            if line.startswith("$ "):
                commands.append((line[2:], []))
            else:
                commands[-1][1].append(line)
        yield at + 1, end, commands
        at = end + 1


def psql(server, database, *args):
    directory, port = server.rsplit(":", 1)
    subprocess.run(
        ["psql", "-X", "-q", "-v", "ON_ERROR_STOP=1", "-h", directory, "-p", port, "-U", "postgres", "-d", database, *args],
        check=True,
        stdout=subprocess.DEVNULL,
    )


def main():
    arguments = [arg for arg in sys.argv[1:] if arg != "--write"]
    if len(arguments) != 2:
        sys.exit(__doc__)
    sarfar, server = Path(arguments[0]).resolve(), arguments[1]
    databases = ("books", "books_test")
    for database in databases:
        psql(server, "postgres", "-c", f"drop database if exists {database}")
    psql(server, "postgres", "-c", "drop role if exists clerk")
    psql(server, "postgres", "-c", f"create role clerk login password '{PASSWORD}'")
    for database in databases:
        psql(server, "postgres", "-c", f"create database {database}")
        psql(server, database, "-f", str(BILLING / "schema.sql"), "-f", str(BILLING / "rights.sql"))
    with socket.socket() as free:
        free.bind(("127.0.0.1", 0))
        port = str(free.getsockname()[1])

    lines = DOCUMENT.read_text(encoding="utf-8").split("\n")
    written, copied, wrong, count = [], 0, 0, 0
    with tempfile.TemporaryDirectory(prefix="sarfar-service-") as directory:
        work = Path(directory) / "billing"
        shutil.copytree(BILLING, work)
        shutil.copy(ROOT / "scripts" / "readme-files" / "agent.py", work)
        (work / "clerk.pw").write_text(PASSWORD + "\n", encoding="utf-8")
        programs = Path(directory) / "bin"
        programs.mkdir()
        (programs / "sarfar").symlink_to(sarfar)
        address = f"postgres://clerk@localhost:{server.rsplit(':', 1)[1]}/{{}}?password_file=clerk.pw"
        environment = {
            **os.environ,
            "PATH": f"{programs}{os.pathsep}{os.environ['PATH']}",
            "PYTHONDONTWRITEBYTECODE": "1",
            "BOOKS": address.format("books"),
            "TESTS": address.format("books_test"),
        }
        # A session of its own, so that what it leaves running can be ended.
        shell = subprocess.Popen(
            ["bash"],
            cwd=work,
            env=environment,
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            encoding="utf-8",
            start_new_session=True,
        )

        def ask(command):
            shell.stdin.write(f"{command.replace(PORT, port)}\nprintf '\\n@@end@@\\n'\n")
            shell.stdin.flush()
            out = []
            for line in shell.stdout:
                if line == "@@end@@\n":
                    break
                out.append(line.rstrip("\n").replace(port, PORT))
            while out and not out[-1]:
                out.pop()
            return out

        try:
            for start, end, commands in transcripts(lines):
                written += lines[copied:start]
                copied = end
                for command, expected in commands:
                    count += 1
                    out = ask(command)
                    written += [f"$ {command}", *out]
                    if [same(line) for line in out] == [same(line) for line in expected]:
                        continue
                    wrong += 1
                    if "--write" not in sys.argv:
                        print(f"docs/service.md: `{command}` prints something else:")
                        print("\n".join(difflib.unified_diff(expected, out, "document", "printed", lineterm="")))
        finally:
            shell.stdin.close()
            try:
                os.killpg(shell.pid, signal.SIGTERM)
            except ProcessLookupError:
                pass
            shell.wait()
    if "--write" in sys.argv and wrong:
        DOCUMENT.write_text("\n".join(written + lines[copied:]), encoding="utf-8")
    print(f"docs/service.md: {count} commands, {wrong} {'written anew' if '--write' in sys.argv else 'differ'}")
    sys.exit(1 if wrong and "--write" not in sys.argv else 0)


main()
