# Serving a file over HTTP (v0.85), and to AI agents (v0.90)

`sarfar serve FILE` answers HTTP requests by calling the `@entry` functions of a file. A request is a call: `POST /call/quote` with a JSON object is `sarfar call FILE quote` with that object as its arguments, with the same strict reading, the same rules, the same limits, the same audit log, and the same report as the answer. [calling.md](calling.md) is the contract of a call; this page is what HTTP adds to it.

[`examples/serving.sfr`](../examples/serving.sfr) is a small billing service with two entries.

```sh
sarfar serve examples/serving.sfr
curl http://127.0.0.1:7370/call/quote -H 'Content-Type: application/json' \
     -d '{"plan": "Team", "seats": 12, "vat": "0.19"}'
```

The transcripts below use `request.py` (in `scripts/readme-files/`, standard library only), which starts the server, sends one request, prints the status and the body, and ends the server.

```console
$ python3 request.py examples/serving.sfr POST /call/quote '{"plan": "Team", "seats": 12, "vat": "0.19"}'
200 OK
{
  "ok": true,
  "status": "returned",
  "function": "quote",
  "result": {"Ok":{"value":{"seats":12,"net":{"amount":"108.00","currency":"EUR"},"vat":{"amount":"20.52","currency":"EUR"},"total":{"amount":"128.52","currency":"EUR"}}}},
  "stdout": "",
  "diagnostics": []
}
```

## The routes

| Request | Answer |
| --- | --- |
| `POST /call/NAME` | One call of the entry `NAME`. The body is the object of its arguments; the answer is the report `sarfar call --output json` prints, byte for byte. |
| `GET /entries` | The entries with their types, JSON Schemas, contracts, their author's note, and what a call of each can do (`reach`, v0.94), as `sarfar call FILE --list --output json` lists them. |
| `GET /openapi.json` | The same as an OpenAPI 3.1 document, which many clients, gateways, and agents can read. Its `info.version` is a hash of the program, so it changes when the program does. |
| `POST /mcp` | The same calls for an AI agent, as tools of the Model Context Protocol (v0.90, [below](#for-an-ai-agent-the-entries-as-tools-v090)). |
| `GET /health` | `{"ok":true}` while the server takes calls, 503 when it is ending. The only route that needs no token. |

`HEAD` works where `GET` does. A path takes no query: arguments go into the body, where they are typed and are not written into the logs of whatever is in between.

A function that is not marked `@entry` cannot be called, and the server does not say whether there is one: it gives the same 404 for it as for a name nobody declared.

## The answer

The body is always JSON. For a call it is the report of the call ([calling.md](calling.md), "The result"): `ok`, `status`, `function`, `result`, `stdout`, `diagnostics`, and `audit_seal` when a log is written. A request that never became a call gets a smaller object with `ok` `false`, `status` `not_called`, a `reason` in one word, a `message`, and a `suggested_fix`.

| HTTP | `status` in the body | When | Whose fault |
| --- | --- | --- | --- |
| 200 | `returned` | The function returned; for a `Result`, an `Ok`. | |
| 200 | `returned_err` | It returned the `Err` of its `Result`: an answer of the rule. | Nobody's |
| 400 | `refused` (`SFR-E0122`), `cannot_be_read` (`SFR-E0024`) | The body is not JSON, or not UTF-8. | The caller's |
| 400 | `not_called` (`malformed_request`, `tls`) | The request is not HTTP as this server reads it. | The caller's |
| 401 | `not_called` (`no_token`, `wrong_token`) | The server has a token and the request does not show it. | The caller's |
| 403 | `not_called` (`cross_site`) | A web page sent it, from an origin that was not allowed. | |
| 403 | `denied` (`SFR-E0129`) | The call stopped at a step that a person said no to (v0.87). What came before the step was done. | Nobody's |
| 404 | `refused` (`SFR-E0121`) | There is no such entry. | The caller's |
| 404 | `not_called` (`no_such_route`) | There is nothing at this path. | The caller's |
| 405 | `not_called` (`wrong_method`) | The path takes another method; `Allow` names it. | The caller's |
| 408 | `not_called` (`too_slow`) | The request did not come to its end in time. | The caller's |
| 409 | `needs_approval` (`SFR-E0128`) | The call stopped at a step that a person has to approve, and nobody did yet (v0.87, [approvals.md](approvals.md)). What came before the step was done. Make the same call again once it is approved. | Nobody's |
| 411 | `not_called` (`length_required`) | No `Content-Length`, or a `Transfer-Encoding`. | The caller's |
| 413 | `not_called` (`body_too_large`) | The body is longer than `--max-body`. It was not read. | The caller's |
| 414, 431 | `not_called` (`path_too_long`, `headers_too_large`) | The first line or the headers pass 16 KiB, or there are more than 100 headers. | The caller's |
| 415 | `not_called` (`not_json`, `content_encoding`) | The `Content-Type` is not `application/json`, or the body is compressed. | The caller's |
| 417 | `not_called` (`expectation`) | `Expect` asks for something else than `100-continue`. | The caller's |
| 421 | `not_called` (`wrong_host`) | `Host` is a name the server does not go by. | The caller's |
| 422 | `refused` (`SFR-E0122`) | The body is JSON and not the arguments of the function: an unknown, missing, or repeated key, a value of another type, a broken invariant, or a broken `requires`. Nothing of the function ran. | The caller's |
| 500 | `failed` | The program stopped: a broken `ensures`, a run-time error, a step, memory, or output limit, or a full audit log under `--strict`. | The program's |
| 500 | `stopped` (`SFR-E0112`, `SFR-E0113`) | The worker process passed a hard limit, died, or was stopped with the server. | The limits', or SARFAR's own |
| 503 | `not_called` (`too_many_connections`, `too_many_calls`, `server_ending`), `stopped` (`SFR-E0113`), `cannot_be_read`, `does_not_start` | No room, no worker could be started, or what the call needs went away: the directory of the logs, a granted directory. `Retry-After` says when to come back. | The server's |
| 505 | `not_called` (`http_version`) | Not HTTP/1.1 or 1.0. | The caller's |

Two rules make the table safe to build on:

- **503 means that nothing ran.** The call can be sent again. **500 means that the program ran, or may have**, and it may have done some of its work: look before you send it again. So a client that retries by itself on 502, 503, and 504, as many do, never makes a call twice: this server gives no 502 or 504, and its 503 is always safe.
- **An `Err` is 200.** A function that says "the Starter plan ends at 5 seats" worked. Alarms that count statuses of 400 and more then count mistakes, not answers. Read `status` or `result` to tell the two apart:

```console
$ python3 request.py examples/serving.sfr POST /call/quote '{"plan": "Starter", "seats": 12, "vat": "0.19"}'
200 OK
{
  "ok": true,
  "status": "returned_err",
  "function": "quote",
  "result": {"Err":{"error":"the Starter plan ends at 5 seats"}},
  "stdout": "",
  "diagnostics": []
}
```

A request that breaks a rule is refused before any of the code runs, with the rule and the values:

```console
$ python3 request.py examples/serving.sfr POST /call/quote '{"plan": "Team", "seats": 0, "vat": "0.19"}'
422 Unprocessable Content
{
  "ok": false,
  "status": "refused",
  "function": "quote",
  "result": null,
  "stdout": "",
  "diagnostics": [
    {
      "id": "SFR-E0122",
      "severity": "error",
      "category": "call",
      "message": "the arguments of `quote` do not meet `requires seats > 0 && seats <= 10000` (line 44): seats = 0",
      "file": "examples/serving.sfr",
      "span": {
        "start": {
          "line": 44,
          "column": 5
        },
        "end": {
          "line": 44,
          "column": 41
        }
      },
      "snippet": "    requires seats > 0 && seats <= 10000",
      "expected_type": null,
      "actual_type": null,
      "suggested_fix": "Pass arguments for which `seats > 0 && seats <= 10000` holds. The rule is part of the declaration of `quote` and is checked on every call before its body runs: nothing of `quote` ran.",
      "docs": "docs/diagnostics.md#sfr-e0122"
    }
  ]
}
```

Two headers go with the answer of a call: `Sarfar-Call` is the call's id, which the server's log and the name of its audit log have too, and `X-Request-Id` is the client's own name for its request, given back when it has at most 128 characters out of letters, digits, and `-._:`. Any other is passed over and is written nowhere. A request that names no entry, or whose body is not UTF-8, became no call: it has no id and no log.

## What is served

The program is loaded and checked **once, when the server starts**, and served as it was then. A program that does not check, has no entry, or declares a capability the command line does not grant is refused at the start, with its diagnostics (exit code 1; 3 when a file cannot be read, or the address cannot be listened on). With `--strict` the start refuses what `sarfar call --strict` refuses: undeclared capabilities, and a package whose dependencies are not those of its `sarfar.lock` (`SFR-E0123`).

After that no source file is read again: not the file, not what it imports, not a manifest or a lock. **A file that changes on disk changes nothing until the server is started again**, and a server never serves a mixture of old and new. The first line of the server's log gives a SHA-256 of the program, `info.version` of the OpenAPI document holds the same, and the header of every audit log has the SHA-256 of every file as it was run.

The `sarfar` binary is started again for every worker, so replace it only together with the server: on Linux every call of a server whose binary was replaced or removed is answered with 503, while `/health` still says `ok`.

## Each call has a process of its own

A call is made by a worker process under hard limits, as under `sarfar mcp` ([security.md](security.md), "Two layers of limits"), and never by a process that made another call. So no request can stop the server, keep it from answering others, or see anything of another one. The server itself parses no program, runs none, and does not read the arguments beyond making sure that the body is UTF-8.

- **The limits are those of `sarfar call --strict`**, with and without `--strict`: 100,000,000 steps, 256 MiB of counted memory, 16 MiB of output, 1 MiB of source, and the hard limits that follow from them (about 4.3 GiB of memory, 160 seconds of CPU time, 320 seconds of elapsed time). The answer may be 4 MiB (`--hard-output`). Every flag of `sarfar call` changes them. They are wide: for a service that strangers can reach, set them to what your entries need, such as `--max-steps 2000000 --hard-memory 512M --hard-seconds 5`.
- **As many calls run at once as the machine has cores** (`--max-calls`). Others wait, in the order they came, up to `--queue-seconds` (10), and then get a 503.
- **Workers are started ahead of the calls** (`--ready-workers`, as many as calls at once). One that waits has loaded and checked the program for the entry that was called last, takes one call, and ends. This changes when the work is done, not what is done: the answers are the same with `--ready-workers 0`, only later. A worker that waits holds about 10 MB, most of it the `sarfar` binary, which all of them share (measured for `examples/serving.sfr` on Linux).
- **Nothing is kept between calls.** There is no session, no transaction across calls, and no order between calls that run at the same time. Two calls that write the same file (`--allow-write`) are two programs that write the same file.

What a program may read and write is decided by the flags the server is started with (`--allow-read`, `--allow-write`, `--allow-env`, and since v0.86 `--allow-db-read` and `--allow-db-write`), narrowed by the program's `@allow` declarations. Nothing in a request grants anything.

Every call that uses a database opens a connection of its own and closes it when it ends, and a call that is stopped keeps nothing of an open transaction ([databases.md](databases.md)). The password of a grant is read by each worker, so a password file that is replaced holds for the next call.

**A step that a person has to approve (v0.87).** With `--approvals DIR --approval-key-file FILE` a call that reaches `require_approval` is answered with 409, and its question is a file in `DIR` and, as `approval`, in the answer. A person who holds the key answers it on the server's machine with `sarfar approve`, and the client makes the same call again: the yes is for the same entry with the same body, byte for byte, and for one call. No request can carry an approval. Without the two flags such a call always ends with 409. Under `--private-errors` the client gets the digest of the question and nothing else of it. See [approvals.md](approvals.md).

## Who may call

**By default, this machine.** The server listens on `127.0.0.1:7370`. Every program on the machine, of any user, can call it, and the server says so when it starts. `--listen ADDR:PORT` changes the address; port 0 takes any free port, and the last line of the start says which:

```text
sarfar serve: listening on http://127.0.0.1:7370
```

**From other machines, with a token.** An address that others can reach is refused without `--token-file FILE`, or without `--no-token`, which says that you know. The file holds one text of 32 to 4096 letters, digits, and `-._~+/=`:

```sh
openssl rand -hex 32 > token && chmod 600 token
sarfar serve examples/serving.sfr --listen 0.0.0.0:7370 --token-file token
curl http://HOST:7370/entries -H "Authorization: Bearer $(cat token)"
```

The token is compared in a time that says nothing of it, is in no answer and no log, and cannot be read by the program under any grant: not its file, not a copy of it. There is one token and it is for everything; who may call what, and more than one client, is for the proxy in front. To change it, start the server again.

**There is no TLS.** What is sent, the token included, can be read by whoever sees the network. Put a reverse proxy that speaks TLS in front (nginx, Caddy, a load balancer), let the server listen where only the proxy reaches it, and add the name the proxy passes on with `--allow-host`:

```text
server {
    listen 443 ssl;
    server_name billing.example.com;
    location / {
        proxy_pass http://127.0.0.1:7370;
        proxy_set_header Host $host;       # sarfar serve ... --allow-host billing.example.com
        proxy_read_timeout 330s;           # longer than --hard-wall-seconds
    }
}
```

**Not from a web page.** A page open in a browser can send requests to a server on the same machine or network without its reader knowing. Two checks stop that, also when no token is set:

- A request with an `Origin`, or with a `Sec-Fetch-Site` that names another site, is refused with 403, and no CORS header is ever sent. `--allow-origin https://app.example.com` takes requests from the pages of that origin, answers the browser's question before them (`OPTIONS`), and names that origin alone in `Access-Control-Allow-Origin`.
- `Host` must be `localhost`, an IP address, or a name given with `--allow-host`; anything else is 421. A page that lets its own name point at your machine (DNS rebinding) sends that name.

## Requests this server does not take

The server reads HTTP/1.1 strictly and repairs nothing, because what two programs read in two ways is how one request is hidden in another. It refuses a line that ends in a bare line feed, a folded header, a space before a colon, a second `Host`, `Content-Length`, `Content-Type`, `Authorization`, or `Origin`, a `Content-Length` that is not digits, one beside a `Transfer-Encoding`, and a target that is not a path.

- **A connection carries one request.** Every answer says `Connection: close`, and what a client sends after its request is dropped. The time of a call is in the worker, not in the connection.
- **No `Transfer-Encoding`**, `chunked` included: 411. A client library that streams needs to be told the length.
- **Time and room are limited before anything is trusted.** The headers have to be there within 10 seconds and the whole request within `--request-seconds` (30), however slowly the bytes come; the client then has as long to read the answer. At most `--max-connections` (128) are open at once; the next one is told 503 at once.

One client can hold all 128 connections for as long as those seconds last. The server does not count clients; behind a proxy it could not tell them apart. Limits for each client belong in the proxy.

## Audit logs

`--audit DIR` writes **one log for each call**, `DIR/ID.jsonl`, where `ID` is the call's id: the time in UTC, the server's process id, and the number of the call. Each is a whole log of a run ([audit.md](audit.md)), so each can be verified, stored, and deleted by itself:

```console
$ python3 request.py examples/serving.sfr --log --audit logs POST /call/instalments '{"total": {"amount": "100.00", "currency": "EUR"}, "count": 3}' -H 'X-Request-Id: inv-7'; sarfar audit verify logs/*.jsonl | head -1
sarfar serve VERSION: 2 entries of `examples/serving.sfr`, 1 file, program sha256 HASH
sarfar serve: no token: every program on this machine can call it
sarfar serve: listening on http://127.0.0.1:PORT
TIME POST /call/instalments 200 returned Nms call=ID-000001 request=inv-7 audit_seal=HASH
sarfar serve: asked to end; 0 requests in progress
sarfar serve: ended
200 OK
{
  "ok": true,
  "status": "returned",
  "function": "instalments",
  "result": [{"amount":"33.34","currency":"EUR"},{"amount":"33.33","currency":"EUR"},{"amount":"33.33","currency":"EUR"}],
  "stdout": "",
  "diagnostics": [],
  "audit_seal": "HASH"
}
intact and complete: the program finished
```

(`request.py --log` shows the server's log, with the times, the ids, and the hashes replaced.)

- **The seal is in the answer** (`audit_seal`) **and in the server's log**, on standard error. Store one of the two away from the logs, and `sarfar audit verify LOG --seal HASH` shows that a log is the one of that call. `--audit-key-file FILE` chains every log with a key, as for `sarfar call`.
- **The header names the call**: its `id`, so that no two calls have the same log or the same seal, the function, the length and SHA-256 of the body, the hashes of the program's files, the limits, the grants, and as `request` the client's `X-Request-Id`, which is the client's word and was not checked.
- **A call that was stopped has a log too**, ended by the server with an `aborted` record.
- **A missing log leaves a gap** in the numbers of the others, and its call's line in the server's log. The other gaps are calls that were not made and were answered 503; no client can make one by what it sends. Nothing chains the logs of several calls.
- **No log, no call**: when the log cannot be written, or a file of its name is there already, the call is not made (503), and nothing is written over. Under `--strict` a log that is full stops its call (500, `SFR-E0111`), as everywhere.
- No program can read or write anything in `DIR`, whatever the grants. The directory grows with every call; removing old logs is yours.

## The server's log

One line on standard error for each request, but for health checks that went well: the time in UTC, the method and the route, the HTTP status, the call's `status` or the `reason`, how long it took, and for a call its id, the client's `X-Request-Id`, and the seal. A path that is no route is written as `-`, so nothing a client sends can write a line of its own there. Something has to read the log: where standard error is a pipe that nobody empties, requests wait once it is full.

An answer says what `sarfar call` says, which for a call that failed can include a line of the source and values that are not secret. **`--private-errors`** keeps that inside: a client then learns the id of the diagnostic and the call's id, the rest goes into the server's log under that id, and so does what the program prints, up to 32 KiB for each call. What the caller did wrong it is still told. A `secret[...]` is in neither, with and without the flag ([secrets.md](secrets.md)).

## For an AI agent: the entries as tools (v0.90)

An agent that speaks the [Model Context Protocol](https://modelcontextprotocol.io/specification) finds the entries of the program as its tools, and calls them. It gets what a client over HTTP gets, and no more: **the person who starts the server has fixed the program, the grants, the databases, the approvals, the limits, and the directory of the logs, and no message changes any of it.** This is the difference to `sarfar mcp` ([mcp.md](mcp.md)), where the agent sends the program and asks for the grants.

There are two ways to it, with the same tools and the same answers:

- **`POST /mcp`** on a running server, for an agent that is given an address. The token, the `Host`, the `Origin`, and every limit are asked for as at `/call/NAME`.
- **`sarfar serve FILE --stdio`**, for an agent host that starts its servers itself and talks to them over standard input and output. No port is opened, so there is nobody else to keep out: the options about a port, such as `--listen` and `--token-file`, are refused.

In a project's `.mcp.json`, and in the `mcpServers` of most other hosts:

```json
{
  "mcpServers": {
    "billing": {
      "command": "sarfar",
      "args": ["serve", "examples/serving.sfr", "--stdio", "--audit", "logs"]
    },
    "billing-shared": {
      "type": "http",
      "url": "http://127.0.0.1:7370/mcp",
      "headers": {"Authorization": "Bearer ${BILLING_TOKEN}"}
    }
  }
}
```

With `--stdio` the program runs as the user of the agent's host, and an agent that may also edit that configuration, or start programs of its own, can start the server with other grants. **Where a grant or an approval has to hold against the agent, run the server as another user, and give the agent the address** ([approvals.md](approvals.md), "Who holds the key").

### What the agent sees

`tools/list` has one tool for each entry, in the order of the file. `agent.py` (in `scripts/readme-files/`) talks to `--stdio` as a host does, and prints of each tool all but the `outputSchema`:

```console
$ python3 agent.py examples/approval.sfr -- tools/list
[
  {
    "name": "pay",
    "description": "`pay(payment: Payment) -> Order`\n\n`requires payment.amount > money(0d, \"EUR\")`\n\nWhat a call can do: asks a person.",
    "inputSchema": {
      "$defs": {
        "Payment": {
          "additionalProperties": false,
          "properties": {
            "amount": {
              "additionalProperties": false,
              "properties": {
                "amount": {
                  "description": "an exact decimal, at most 18 places: a JSON number or a string of one, \"19.99\"",
                  "pattern": "^-?(0|[1-9][0-9]*)(\\.[0-9]+)?([eE][+-]?[0-9]+)?$",
                  "type": [
                    "string",
                    "number"
                  ]
                },
                "currency": {
                  "const": "EUR"
                }
              },
              "required": [
                "amount",
                "currency"
              ],
              "type": "object"
            },
            "iban": {
              "type": "string"
            },
            "invoice": {
              "type": "string"
            },
            "vendor": {
              "type": "string"
            }
          },
          "required": [
            "vendor",
            "iban",
            "amount",
            "invoice"
          ],
          "type": "object"
        }
      },
      "additionalProperties": false,
      "properties": {
        "payment": {
          "$ref": "#/$defs/Payment"
        }
      },
      "required": [
        "payment"
      ],
      "type": "object"
    }
  }
]
```

- **The name** is the entry's. A function that is not marked is not in the list, and calling it is answered like a name that nobody declared.
- **The description** is the declaration, its contracts, what a call can do (v0.94, below), and the entry's doc comment, as in the OpenAPI document. The declaration and each rule stand as code, and a character that a reader does not see, or that turns the direction of a line, as its number (`\u{202e}`): a text in a rule cannot go on as if the server said it, nor say to a model what the person who looks at the tool does not see. It is still the text of the program's author.
- **The doc comment** (v0.94, [grammar.md](grammar.md#doc-comments)) is what the author says of the function in words. It comes last, as a quote under a line of the server's, `Author's note, not checked by SARFAR:`, and the instructions of the server say what such lines are. Those of structs, fields, enums, and variants are the descriptions in the schemas. `//` is still a note to the readers of the source and is not shown. A rule belongs into `requires`, where it is checked.
- **The schemas** are made of the declared types, as those of `GET /entries`: `inputSchema` of the parameters, `outputSchema` of the whole report with the type of the result in it.
- **`annotations.readOnlyHint`** is there, and `true`, for each tool of which the code proves it (v0.94; before, there was one answer for the whole program, taken from its `@allow` declarations): nothing that a call of this entry can reach writes a file or a database or asks a person. Of the other tools nothing is said, and a host then takes them for ones that may change things.

The description of `quote`, whose author's note stands in the file behind `///`, and its annotations:

```console
$ python3 agent.py examples/serving.sfr -- tools/list | python3 -c 'import json, sys; tool = json.load(sys.stdin)[0]; print(tool["description"]); print(tool["annotations"])'
`quote(plan: Plan, seats: int, vat: decimal) -> Result[Quote, string]`

`requires seats > 0 && seats <= 10000`

`requires vat >= 0d && vat <= 1d`

What a call can do: nothing outside the program.

Author's note, not checked by SARFAR:
> What a month costs. A plan that does not fit is an answer, not a fault:
> the client gets it as the `Err` of the result.
{'readOnlyHint': True}
```

### What a call can do (v0.94)

The line `What a call can do: ...` and the hint are made from the program, not from what its author says: the compiler follows the code from the entry through every function, method, `dyn` value, closure, and rule that a call can reach, and lists the ways out of the program that it meets ([calling.md](calling.md#what-a-call-can-do-v094)). It may list too much, never too little.

It is also enforced. A call gets the server's grants cut down to what its entry's list has: an entry that is said to read a database gets `READ ONLY` transactions, whatever the server was granted and whatever the other entries do. So a mistake in the analysis, or a view of the database that writes when it is read, is a failed call (`SQLSTATE 25006`), and not a tool that changed something behind the hint.

What the hint does not cover: a text the program returns can still ask the model to do something, reading can be expensive or tell a caller what it should not know (the line above it says `can show secret values` of an entry that can `reveal`), a function of the database's own can do more than its name says, and `call` leaves its audit log and its line in the server's log.

### What the agent gets back

`tools/call` is one call, made in the same way as `POST /call/NAME`: the same strict reading of the arguments, from the text the client sent, a worker process, the limits, the sandbox, a place in the queue, and a log of its own.

```console
$ python3 agent.py examples/serving.sfr -- quote '{"plan": "Team", "seats": 12, "vat": "0.19"}'
{
  "_meta": {
    "sarfar/call": "ID"
  },
  "content": [
    {
      "text": "{\"ok\":true,\"status\":\"returned\",\"function\":\"quote\",\"result\":{\"Ok\":{\"value\":{\"seats\":12,\"net\":{\"amount\":\"108.00\",\"currency\":\"EUR\"},\"vat\":{\"amount\":\"20.52\",\"currency\":\"EUR\"},\"total\":{\"amount\":\"128.52\",\"currency\":\"EUR\"}}}},\"stdout\":\"\",\"diagnostics\":[]}",
      "type": "text"
    }
  ],
  "isError": false,
  "structuredContent": {
    "ok": true,
    "status": "returned",
    "function": "quote",
    "result": {
      "Ok": {
        "value": {
          "seats": 12,
          "net": {
            "amount": "108.00",
            "currency": "EUR"
          },
          "vat": {
            "amount": "20.52",
            "currency": "EUR"
          },
          "total": {
            "amount": "128.52",
            "currency": "EUR"
          }
        }
      }
    },
    "stdout": "",
    "diagnostics": []
  }
}
```

`structuredContent` is the report of the call, and the last text says the same for clients that know no other. `_meta` has the id of the call, which the server's log and the name of its audit log have too.

| How the call ended | `isError` | What the agent is told |
| --- | --- | --- |
| `returned`, `returned_err` | `false` | The result. An `Err` is an answer of the rule, as everywhere. |
| `refused`, `failed` | `true` | The report with its diagnostics. After `refused` nothing ran, and the agent can correct what it passed. After `failed` the program may have done some of its work. |
| `stopped` | `true` | First, in words, that the call may have done some or all of its work and is not to be made again before that is known; or, when no worker could be started, that nothing ran. Then the report. |
| `needs_approval`, `denied` | `true` | First, in words, the question or the no, and that the agent cannot answer it; then the report. |
| There was no place for it in time, or the server is ending | `true` | In words, and with no report, that nothing ran and when to call again. |

The question for a person comes first, because a model may read no further:

```console
$ head -c 32 /dev/urandom > key; python3 agent.py examples/approval.sfr --approvals asked --approval-key-file key -- pay "$(cat large-payment.json)" --first
stopped for the approval of a person: "Pay EUR 1250.00 to Nordlicht GmbH, IBAN DE02120300000000202051?": nobody has approved it yet

Only a person can answer this. You cannot approve it, and no tool can. Show the question to the person you work for, word for word, and wait. Once it is approved on the server's machine, make this call again with exactly the same arguments in the same order; until then it stops here each time.
```

The person answers with `sarfar approve`, and the agent makes the same call again. The yes is for the text of the arguments, byte for byte, so the same values in another order are another question.

No answer names the directory of the logs, that of the approvals, a key, the token, or the address of a database. Where a call could not be made because one of them is gone, `/call` says which, and a tool only that the server's log knows. What `/call` shows of the program itself, a file's name, a line of its source, the values in a message, a tool shows too: `--private-errors` keeps that inside for both. The question of an approval then stays inside too: the agent is given its digest, and told not to guess the question.

### The protocol

The revisions are those of `sarfar mcp`: 2026-07-28, which has no handshake, and 2025-11-25, 2025-06-18, 2025-03-26, and 2024-11-05, which have ([mcp.md](mcp.md#protocol-revisions)). The methods are `initialize`, `ping`, `server/discover`, `tools/list`, and `tools/call`. `ttlMs` is five minutes and `cacheScope` `private`: the tools change when the server is started again, and no cache is to show them to someone without the token.

- **One message in, one JSON answer out.** There is no stream of events and no session: `GET` and `DELETE` on `/mcp` are 405, `initialize` gives no `Mcp-Session-Id`, and a request without a revision is taken for one of a client that did the handshake. A notification is answered with 202 and nothing else, and does nothing, also when it is a `tools/call` without an `id`.
- **No batch.** An array of messages, which the 2025-03-26 revision alone allows, is refused with `-32600`. It would make any number of calls of one request.
- **Over HTTP, 2026-07-28 repeats the revision, the method, and the tool's name in headers** (`MCP-Protocol-Version`, `Mcp-Method`, `Mcp-Name`), for a gateway to go by. They must be there and say what the body says, or it is `-32020` and nothing runs: a gateway that lets `quote` through must not have let `pay` through. The older revisions have no such headers for the method and the name, so a request of one may leave them out, and a gateway that goes by them has to refuse what comes without; where they are there, they have to be true in every revision.
- **What is wrong with a message** is an error of the protocol: `-32700` for what is not JSON, `-32600` for what is no request, a key written twice included, `-32601` for a method there is not, `-32602` for a tool there is not or arguments that are no object, `-32022` for a revision there is not. The HTTP status is 400, but for `-32602` (200) and `-32601` (404 for 2026-07-28, 200 before it, where a 404 means a session that is over). What is refused before the message is read, for its token, its origin, or its size, is answered as at every path.
- **A message has at most `--max-body` bytes** (1 MiB), and at most 64 KiB besides the arguments. The server reads only that little; the arguments go to the worker as they came. An `id` goes back as it was written.
- **Over standard input** a message is one line. Calls are made at the same time, `--max-calls` of them, and each is answered when it ends, so a short one does not wait for a long one; everything else is answered at once. After 128 messages without an answer the server reads no further until one is answered. One worker is kept ready (`--ready-workers`), not one for each core.

In the server's log a call of a tool is a line like any other, with `/mcp:tools/call:NAME` as its route, and for `--stdio` with `stdio` in the place of the HTTP method, `-` in that of the status, and the `id` of the message as `request`, when it is short and plain. With `--stdio` standard output has the messages of the protocol and nothing else; what the program prints is in the report.

## Ending the server

On Linux and macOS, Ctrl-C or `SIGTERM` ends the server after the calls that run: new requests get a 503, the calls have eight seconds, or until the server is asked a second time, and what still runs then is stopped, its log ended and its client told. The exit code is 0. A third request ends the process at once. With `--stdio` (v0.90) the end of the input ends the server in the same way, on every platform: what was sent is still done and answered, for up to eight seconds. On Windows the process ends at once; so it does everywhere when it is killed. A worker that waits ends when its server is gone, and on Linux one that works does too; elsewhere it ends with its call or its limits.

## How fast

A request that makes a call takes a few milliseconds, and nearly all of it is the worker: a process that starts, checks the program, makes one call, and ends. With the default workers kept ready a client waited 2.0 ms (median) for a small call that came every 20 ms, and 6.4 ms with none; under full load four cores made about 530 to 600 such calls a second either way. The numbers, how they were measured, and what they do not say are in [benchmarks.md](benchmarks.md#entries-over-http-v085). A service that needs thousands of calls a second for each machine is not what this version is for.

## What it does not do

- No TLS, no users, no permissions for single entries, no rate for each client: a proxy does these.
- No keep-alive, no HTTP/2, no compression, no `chunked` body, no streaming, no files.
- No reload: a changed program is served by a new server. To change it without a pause, start the new server on another port and let the proxy switch.
- No sessions, no transactions across calls, no queue that outlives the server. A call whose client went away is made all the same, and nobody gets its answer: the audit log has it.
- Over the Model Context Protocol: no batches, no streams, no progress, no cancelling, no list of who may call which tool.
- No sandbox for the server itself, nor on macOS and Windows. On 64-bit Linux every call is in one since v0.88, from the moment its program runs: the kernel refuses it files outside the granted directories, sockets but to the granted databases, and other processes ([security.md](security.md#the-sandbox-v088)). `--sandbox=required` starts no server where any of it is missing; by default the server says at its start what is. Either way, run it as a user that can do little, in a container.
- The memory of the machine is not shared out: `--max-calls` times `--hard-memory` is what a hostile set of calls could take.

## For an AI model: the serving card

```text
## Serving entries over HTTP

- `sarfar serve file.sfr` serves the `@entry` functions of the file on http://127.0.0.1:7370. The last line of its start names the address; `--listen 127.0.0.1:0` takes a free port.
- Call one: `POST /call/NAME`, `Content-Type: application/json`, body `{"param": value, ...}` as for `sarfar call --args`. The answer is the report of `sarfar call --output json`: read `ok`, `status`, `result`, `diagnostics`.
- `GET /openapi.json` or `GET /entries` lists what can be called, with JSON Schemas, what each call can do outside the program (`reach`), and the author's note.
- Write `/// ...` above an entry and above fields whose names do not say enough: the agent that is offered the tool reads it.
- 200: returned, also an `Err` (`"status": "returned_err"`). 400: the body is not JSON. 422: the arguments are refused; `diagnostics[0].message` says which one, and nothing ran. 404: no such entry. 401: send `Authorization: Bearer TOKEN`. 500: the program stopped, and it may have done some of its work. 503: nothing ran; send it again after `Retry-After` seconds.
- After you change the file, start the server again: it serves the program as it was when it started.
- For an agent that speaks MCP: `http://ADDR/mcp`, or let its host start `sarfar serve file.sfr --stdio`. Each entry is a tool; a result's `structuredContent` is the same report. After `needs_approval` show the person the question and wait: no tool can answer it.
```
