#!/usr/bin/env python3
"""Talk to `sarfar serve FILE --stdio` as an agent host does: start it, open
with the handshake, make one request, print the result, and end the input.
For the transcripts of docs/serving.md, standard library only.

    python3 agent.py FILE [option of serve]... -- TOOL [ARGUMENTS]
    python3 agent.py FILE [option of serve]... -- TOOL ARGUMENTS --first
    python3 agent.py FILE [option of serve]... -- tools/list

Of `tools/list` it prints all of each tool but its output schema, and with
`--first` of a result only its first text, which is what a model reads first. The id of a call, which differs from run to run, is replaced.
"""

import json
import re
import subprocess
import sys

at = sys.argv.index("--")
options, name = sys.argv[1:at], sys.argv[at + 1]
arguments = json.loads(sys.argv[at + 2]) if len(sys.argv) > at + 2 else {}
server = subprocess.Popen(
    ["sarfar", "serve", *options, "--stdio"],
    stdin=subprocess.PIPE,
    stdout=subprocess.PIPE,
    stderr=subprocess.DEVNULL,
    encoding="utf-8",
)


def send(message):
    server.stdin.write(json.dumps({"jsonrpc": "2.0", **message}) + "\n")
    server.stdin.flush()


def ask(number, method, params):
    send({"id": number, "method": method, "params": params})
    return json.loads(server.stdout.readline())["result"]


client = {"name": "agent.py", "version": "1"}
ask(1, "initialize", {"protocolVersion": "2025-11-25", "capabilities": {}, "clientInfo": client})
send({"method": "notifications/initialized"})
if name == "tools/list":
    result = ask(2, "tools/list", {})["tools"]
    shown = ("name", "annotations", "description", "inputSchema")
    result = [{key: tool[key] for key in shown if key in tool} for tool in result]
else:
    result = ask(2, "tools/call", {"name": name, "arguments": arguments})
text = json.dumps(result, indent=2, ensure_ascii=False)
if sys.argv[-1] == "--first":
    text = result["content"][0]["text"]
print(re.sub(r"\d{8}T\d{6}\.\d{3}Z-\d+-\d+", "ID", text))
server.stdin.close()
sys.exit(server.wait())
