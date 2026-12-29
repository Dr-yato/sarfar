#!/usr/bin/env python3
"""Start `sarfar serve`, send it one request, print the answer, and end it:
one command for the transcripts of docs/serving.md, standard library only.

    python3 request.py FILE [option of serve]... METHOD PATH [BODY] [-H 'Name: value']...

Prints the status line and the body, and with `--log` first what the server
wrote to its log. What differs from run to run, or from version to version, is
replaced then: times, ids, hashes, the port, and the version.
"""

import http.client
import re
import subprocess
import sys
import tempfile
import time

args = sys.argv[1:]
show_log = "--log" in args
args = [arg for arg in args if arg != "--log"]
at = next(i for i, arg in enumerate(args) if arg in ("GET", "HEAD", "POST", "PUT", "DELETE"))
options, method, path, rest = args[:at], args[at], args[at + 1], args[at + 2 :]
headers, body = {"Content-Type": "application/json"}, None
while rest:
    if rest[0] == "-H":
        name, _, value = rest[1].partition(": ")
        headers[name] = value
        rest = rest[2:]
    else:
        body = rest.pop(0)

with tempfile.TemporaryFile("w+") as log:
    server = subprocess.Popen(
        ["sarfar", "serve", *options, "--listen", "127.0.0.1:0"], stderr=log
    )
    try:
        address = None
        while address is None:
            time.sleep(0.01)
            log.seek(0)
            text = log.read()
            address = re.search(r"listening on http://(\S+)\n", text)
            if server.poll() is not None:
                sys.exit(text.rstrip("\n"))
        client = http.client.HTTPConnection(address[1], timeout=60)
        client.request(method, path, body, headers)
        answer = client.getresponse()
        content = answer.read().decode()
    finally:
        server.terminate()
        server.wait()
    if show_log:
        log.seek(0)
        text = log.read()
        text = re.sub(r"\d{8}T\d{6}\.\d{3}Z-\d+-", "ID-", text)
        text = re.sub(r"\d{8}T\d{6}\.\d{3}Z", "TIME", text)
        text = re.sub(r"\b\d+ms\b", "Nms", text)
        text = re.sub(r":\d+\n", ":PORT\n", text)
        text = re.sub(r"^sarfar serve [\d.]+:", "sarfar serve VERSION:", text)
        text, content = (re.sub(r"\b[0-9a-f]{64}\b", "HASH", t) for t in (text, content))
        print(text, end="")
print(f"{answer.status} {answer.reason}")
print(content, end="")
