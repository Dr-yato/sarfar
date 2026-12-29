# Security

## Files and input (v0.18)

Since v0.18 a program can read its arguments (`args()`), read standard input (`read_line()`), and write output (`echo`, `print`). It can read and write files only with permission from the person who runs it:

```console
$ sarfar run tool.sfr                           # no file access at all
$ sarfar run --allow-read=data tool.sfr         # read files under ./data only
$ sarfar run --allow-read --allow-write=out t.sfr  # read anywhere; write under ./out
```

- **Denied by default.** Without a grant, `read_file` and `write_file` return `Result.Err("permission denied: ... needs --allow-read ...")`. Nothing is opened. The library default (`RunOptions::default()`, and `run_source`) grants nothing. Under `sarfar mcp` (v0.47) the message names the tool call's `allow_read` or `allow_write` argument instead of the CLI flag (`RunOptions::interface`); only the wording differs.
- **Grants are directories, resolved.** `--allow-read=DIR` allows paths inside `DIR` after `..` and symbolic links are resolved on both sides, so `DIR/../secret` and a link inside `DIR` that points outside are denied. `--allow-read` with no directory allows any path the process can reach. Both flags may be repeated. Since v0.59 a path outside every granted directory is refused with the directories that were granted, ``reading `x` is outside the directories granted with `--allow-read` (`data`)``, under `sarfar mcp` ``outside the directories the `allow_read` argument of the tool call grants (`data`)``, not with the words for a run that has no grant at all.
- **No writing through links, no special files.** `write_file` refuses a path that is a symbolic link, including a dangling one, which would otherwise create a file wherever it points. `read_file` reads only regular files of at most 64 MiB, so a FIFO, a device, or a huge file inside an allowed directory is an error, not a hang.
- **Known limit: a check-then-open race.** The path is resolved and checked, then opened. Another process that can change the allowed directory at that moment could swap in a link. The program cannot do this itself, since SARFAR has no way to create links. Inside the sandbox (v0.88, below) a link that was swapped in leads nowhere: the kernel looks at the file that is opened, not at the path that was checked. Without one the race is open.
- **Failures are values.** A missing file, a denied path, or an OS error is a `Result.Err` with a message. It does not crash the program.
- **The person running it decides.** Permissions are flags on `sarfar run`, so a program cannot grant itself access. Since v0.52 a program may also declare in its source the access it expects, with `@allow(...)` (below). A declaration grants nothing: it lets the checker compare the code with what it asks for, and the run compare it with what the person granted.

Imports (v0.20) are read by the compiler, not by the program, so they need no grant. An aliased import, `import "path" as name` (v0.53), and one with a list, `import "path" (name)` (v0.60), are read and confined exactly like a plain one; `pub` decides which names other files may use, which is a matter of program structure, not a security boundary. They are confined to the directory of the file being run, after resolving `..` and symbolic links. An untrusted program therefore cannot use `import "/etc/hosts"` to make the checker read, and echo in its error output, a file outside the project. (Before v0.44, a file named without a directory, as in `sarfar run main.sfr`, was not confined; that is fixed and tested.)

Inside a package (v0.59) imports are confined to the package's root, and the files of each dependency to that dependency's root, by the same rule (see "Packages" below).

There is still no process access, and no network access but to a database that was granted (v0.86, below), so a program cannot reach those even with a grant. Environment variables can be read since v0.67, only with a grant (below). Arguments and standard input need no grant; under `--strict` (v0.79) they must be declared, `@allow(args)` and `@allow(stdin)` (below).

## Environment variables (v0.67)

A program reads an environment variable with `env(name)`, an `Option[string]` that is `None` when the variable is not set. It can read one only with permission from the person who runs it, as for files:

```console
$ sarfar run tool.sfr                              # no variable at all
$ sarfar run --allow-env=HOME,LANG tool.sfr        # HOME and LANG only
$ sarfar run --allow-env tool.sfr                  # every variable
$ SARFAR_GREETING=hello sarfar run --allow-env=SARFAR_GREETING examples/env.sfr
greeting: hello
```

- **Denied by default.** Without a grant, a call of `env` stops the program with `SFR-E0094`, `permission denied: reading the environment variable `HOME` needs `--allow-env``, whose fix names the flag (`--allow-env=HOME`). The variable is not read. The library default (`RunOptions::default()`) grants nothing. `sarfar test` takes the same flags, and so do the `sarfar_run` and `sarfar_test` tools of `sarfar mcp` as the `allow_env` argument (below).
- **A refusal stops the program.** A refused `read_file` is a `Result.Err` the program can handle; a refused `env` is not a value, because an `Option` has no room for the reason, and a `None` for "refused" would read as "not set" and let the program go on with a default the person never chose. Output written before it is kept.
- **Grants are names.** `--allow-env=HOME,PATH` allows exactly those variables; the flag may be repeated, and the lists add up. `--allow-env` without a list allows every variable. A name that is empty or holds `=` is a usage error on the command line, and `SFR-E0047` in a call of `env`, checked before the grant, since no platform has such a variable.
- **Case follows the platform.** On Windows, whose variables are looked up without regard to case, `--allow-env=Path` grants `env("PATH")` and `env("path")`, which read the same variable. On Linux and macOS names match exactly. The static check of declarations (`SFR-E0075`) compares names as written on every platform, so it gives the same answer everywhere.
- **Values are text.** A value that is not valid UTF-8 is returned with U+FFFD in place of the bytes that are not, as a path that is not UTF-8 is shown.
- **Reading only.** A program cannot set, change, or list variables, so it cannot find out which names exist without a grant of each name or of all of them.
- **Only the program's calls.** The interpreter itself reads `SARFAR_RECURSION_LIMIT`, as before, to size its call cap; that is the host tool reading its configuration, and the value never reaches the program.

A grant of a variable gives its value to the program, and so to anything the program does with it: its output, the files it may write, and, under `sarfar mcp`, the tool result the agent reads. Grant secrets by name, and only to programs you would hand them to yourself.

## No clock (v0.73)

SARFAR has a `date` type (v0.73) but no `today()`, `now()`, or other way to read the clock, and no time of day. Reading the time would be a capability like reading a file: it makes the same program give different output on different days, so a test that passed yesterday can fail today, and an agent cannot reproduce a result it was shown. A program that needs the current date takes it as input, an argument (`args()`), a line of input, or a value the person running it grants, and parses it with `parse_date(s)`, which accepts only `YYYY-MM-DD`. `date`, `parse_date`, and the date arithmetic read nothing outside the program and need no grant. If a clock is added later, it will be a capability that is denied by default, like files and environment variables.

## Declared capabilities (v0.52)

A program can say in its source what file access it needs. The declarations sit at the top level of a file, one capability each:

```sarfar
@allow(read: "data/")     // read_file, under data/ in the program's directory
@allow(write: "out/")     // write_file, under out/
@allow(read)              // read_file, wherever the run's grant allows
@allow(env: "HOME")       // env("HOME") (v0.67)
@allow(env)               // env, for whatever variables the run grants
```

```console
$ sarfar run examples/allow.sfr -- examples/data/notes.txt
error[SFR-E0076]: `@allow(read: "data/")` is not granted, so the program did not start
  --> examples/allow.sfr:10:1
...
   = suggested fix: Run it with `--allow-read=examples/data`.
$ sarfar run --allow-read=examples/data examples/allow.sfr -- examples/data/notes.txt
examples/data/notes.txt: 13 words
```

**Opt-in in v0.52.** A program none of whose files has an `@allow` is checked and run exactly as before: the flags alone decide. Once any file of the program declares something, every rule below applies to the whole program. A later version may require declarations of every program that touches files; v0.52 does not, so existing programs keep working.

**Checked against the code (`SFR-E0075`, by `check`, and so before every run and test).**

- **Every call needs a declaration in its own file.** A call of `read_file` needs `@allow(read...)` in the same file, `write_file` needs `@allow(write...)`, and (v0.67) `env` needs `@allow(env...)`. Which name a call of `env` reads is checked when it runs, not by the checker, as which path a call of `read_file` opens is. The rule is lexical and deliberately conservative: every call counts, whether or not the program can reach it, in `main`, a test, a function, a method, a default trait method, or a closure. A function of your own named `read_file` is not the built-in and needs nothing.
- **The file you run is the manifest.** An imported file declares what its own code uses, and the file you run must cover each of those declarations with one of its own of the same kind: an imported `@allow(read)` is covered by any `@allow(read...)`, and an imported `@allow(read: "cache/")` by `@allow(read)` or a directory that contains `cache/`. So a reader sees what a library needs from the library's first lines, and sees everything the program may touch from the first lines of the file they run. A library cannot widen the program's access: at run time only the declarations of the file you run count, and an imported directory is relative to the program's directory, not the library's. A library that leaves the directory to the program declares `@allow(read)` without one. For `env` (v0.67) an imported `@allow(env: "HOME")` is covered by `@allow(env: "HOME")` or `@allow(env)`, and an imported `@allow(env)` by any `@allow(env...)`; a library that reads a name the program passes it declares `@allow(env)`. A library imported with an alias (v0.53) follows the same rules: an alias renames its items, not its declarations.
- **No unused declarations.** A declaration that no call of its file needs, and, in the file you run, that covers no imported declaration, is an error, not a warning. The compiler emits no warnings today, and an unused declaration is not harmless: it makes every run ask for access the program never uses.
- **No redundant declarations.** Two declarations of one kind in one file where one already allows everything the other does (the same directory twice, a directory inside another, the same variable twice, or anything beside a bare one) are an error at the one that adds nothing.
- **Names are names.** The name in `@allow(env: "...")` may not be empty or hold `=` or a NUL character. It is not a path: `/` and `..` in it have no meaning, and it is not resolved against anything.
- **Directories stay inside the program.** A declared directory is relative to the directory of the file you run (for `sarfar mcp`, the call's `root`). It may not be empty (write `"."` for the program's directory), absolute, or contain `..`: `"../"`, `"/etc"`, and `"a/../b"` are errors. Absolute paths are refused, not just paths outside the program, because a declaration describes the program wherever it is copied, and any directory inside the program can be written relative to it.

**Compared with the grant before anything runs (`SFR-E0076`).** `sarfar run`, `sarfar test`, and the `sarfar_run` and `sarfar_test` tools of `sarfar mcp` compare the declarations of the file you run with the grant before the program or any test starts. Each declaration the grant does not cover is reported, with the exact grant that covers it in the words of whoever runs the program, and nothing runs, not even a constant. `sarfar run` and `sarfar test` name the flag (`--allow-read=examples/data`); the `sarfar mcp` tools name the tool argument (`"allow_read": ["data"]`, with the directory relative to `root` since v0.54), as a refused call does since v0.47. Failing before the start, rather than at the first refused call, means a program never stops halfway with some of its files written.

- `@allow(read: "data/")` needs `--allow-read`, or `--allow-read=DIR` for `DIR` that directory or one that contains it. For `sarfar mcp`, `allow_read: true` or a list with such a directory, and a `root`, which is the only way a program given as text has a directory.
- `@allow(read)` needs some `--allow-read` grant; which one is the person's choice.
- `@allow(env: "HOME")` (v0.67) needs `--allow-env` or a list with `HOME` (`allow_env: true` or `["HOME"]` for `sarfar mcp`), and `@allow(env)` some `--allow-env` grant. When names are missing, the fix lists them all in one flag, `--allow-env=HOME,LANG`.
- The declared directory must exist, be a directory, and stay inside the program's directory after symbolic links are resolved.

**A wider grant is narrowed to the declarations.** Once the run may start, a program that declares directories gets exactly those directories, resolved, even under `--allow-read` with no directory, and a program that declares names gets exactly those variables, even under `--allow-env`; a bare declaration gets the grant as it was given; and a kind the program does not declare gets nothing, whatever was granted. A refused path then reads `permission denied: reading `x` is outside the directories this program declares (`@allow(read: "data/")`)`. All the v0.18 rules still apply inside the narrowed grant.

`sarfar check --output json` and the `sarfar_check` tool list the declarations of the file you check under `capabilities`, with the directory a grant must cover (for `env`, the `name`), so a person or an agent can read what a program needs before granting anything (see `diagnostics.md`). `sarfar check` prints one line per declaration, such as `examples/allow.sfr:10:1: @allow(read: "data/") needs --allow-read=examples/data`. An editor shows the same on hover.

The declarations cover files and, since v0.67, environment variables, because those are all a program can reach: there is no network or process access to declare. Since v0.79 `@allow(args)` and `@allow(stdin)` declare `args()` and `read_line()`, which need no grant and which only strict mode requires (below).

## Packages (v0.59)

A package depends on other packages by local path (`packages.md`). What that means for safety:

- **No network, no registry.** A dependency is a directory on the same disk, named in `sarfar.toml` by a path relative to it. Nothing is downloaded, so nothing can be swapped in transit, and no name is looked up anywhere.
- **Each package stays in its directory.** A file of a dependency imports only files under that dependency's root, after `..` and symbolic links are resolved, and a file of the package only files under its root, or a dependency's by `name:`. A dependency cannot reach into the program that uses it, or into a sibling it does not declare.
- **A dependency cannot widen access.** Its `@allow(...)` declarations must be covered by the file you run, as any imported file's are (v0.52), and only the declarations of the file you run count at run time. Imported code, from a dependency or not, gets no grant of its own.
- **The lock notices changes, not attacks.** `sarfar.lock` records a SHA-256 over each dependency's `sarfar.toml` and `.sfr` files. When they change, `sarfar check`, `run`, and `test` say so and leave the lock as it was until `sarfar lock` writes it again. Nothing is signed, and whoever can change a dependency's files can usually change the lock too, so a current lock says the files are the ones last locked, not that anyone trustworthy wrote them. Without `--strict` the command still runs with a stale lock: a note, not a refusal.
- **Under `--strict` the lock is a gate (v0.82).** `run`, `call`, `test`, `check`, and the `sarfar mcp` tools with `"strict": true` refuse a package whose dependencies are not the ones `sarfar.lock` records, or that has dependencies and no lock, with `SFR-E0123` before anything runs, and write no lock. The hashes are made of the texts that were loaded, so what is compared is what would run, and a file of a dependency that the lock does not cover (one in a hidden directory, one that is not `.sfr`, one of a package inside the dependency) is refused when the program imports it. It is still not a signature: keep `sarfar.lock` where the author of the code cannot change it (a reviewed branch), and grant no program a write to the package's directory.
- **`sarfar mcp` reads only under `root` and writes no lock.** With a `root` that holds a `sarfar.toml`, the tools use the manifest, but a dependency whose path leads outside `root` is refused (`SFR-E0084`) without being read, and the lock is reported missing or stale in the result, never written: writing a file needs a grant, and the lock is not the program's.

## `sarfar mcp` (v0.44)

`sarfar mcp` lets an AI agent check, run, and test code it wrote (see `mcp.md`). The agent is not the person who started the server, so the server gives a program less than `sarfar run` does, and every widening is an argument of the call, visible where the client asks for approval:

- **Source as text, no files read.** The tools take the program as a string. `path` is only a name for diagnostics and is never opened. The `files` of the navigation tools (v0.57) are texts too, and their paths must be inside `root` after resolving `..` and symbolic links, like imports; the programs of those files read their own imports only under the file's directory.
- **Imports only under `root`.** Without the call's `root` argument every `import`, aliased (v0.53) or not, is refused (`SFR-E0051`) and nothing is read. With it, imports are resolved against that directory and confined to it, after resolving `..` and symbolic links, as for `sarfar run`. A `root` with a `sarfar.toml` is a package (v0.59): its dependencies must be inside `root` too, or they are refused, and its lock is reported, not written.
- **The server's environment stays with the server (v0.67).** `env` is refused (`SFR-E0094`) unless the call passes `allow_env`: `true` is `--allow-env` (every variable of the server's process) and a list of names is `--allow-env=NAME,...`. Without it nothing of the server's environment, which may hold the credentials of the person who started it, reaches the program or the tool result. The refusal names the `allow_env` argument, never the CLI flag. A program that declares `@allow(env...)` is compared with `allow_env` before it starts and narrowed to its names, as under `sarfar run`.
- **File access as for `sarfar run`.** `read_file` and `write_file` are denied unless the call passes `allow_read` or `allow_write`: `true` is `--allow-read` (any path) and a list of directories is `--allow-read=DIR` for each, with the rules above. A program that declares `@allow(...)` (v0.52) is compared with the grant before it starts and narrowed to its declarations, as under `sarfar run`; its declared directories are found under `root`. Since v0.54 the paths the tools show for them are relative to `root`, so a client is not told where `root` is on the server's disk (a link out of `root` is refused without its target), and a relative directory in `allow_read` or `allow_write`, like a relative path in the program's `read_file` and `write_file`, is relative to `root` when the call names one. That changes only where a relative path starts: the grant is checked on the resolved path, after `..` and links, as before.
- **No input, no arguments, no streaming.** `read_line()` returns `None` at once, so a program cannot read the protocol stream, and `args()` is empty. Output is collected, never written to the server's stdout, and returned cut at 64 KiB.
- **A step limit.** Each run, and each test, stops with `SFR-E0064` after 10,000,000 interpreter steps unless the call sets `max_steps` (at most 1,000,000,000). This bounds endless loops and recursion. It is the step limit of `sarfar test` (v0.40), so a copy, and a built-in that builds or reorders a value, also count its size. It is not a timeout: steps are counted, not seconds.
- **Memory and output limits (v0.79).** Each run, and each test, stops with `SFR-E0109` when its values would take more than 256 MiB as the interpreter counts them (below), and with `SFR-E0110` before its output and the files it writes pass 16 MiB, unless the call sets `max_memory` or `max_output` (each at most 4 GiB). The 64 KiB cut of the returned output is separate: it bounds the tool result, the output limit bounds what the program may write.
- **Strict mode and the audit log (v0.79).** `"strict": true` on `sarfar_check`, `sarfar_run`, or `sarfar_test` is `--strict`; `"audit": true` on `sarfar_run` returns the run's audit log in the result, as `audit`, never as a file.
- **A worker process for every request (v0.80).** The server reads no request itself, and never parses, checks, formats, or runs program text: each request line goes as it came to a worker of its own under hard limits ("Two layers of limits", below), which the person who starts the server sets (`sarfar mcp --hard-memory`, `--hard-seconds`) and no request can change. A call that exhausts or crashes its worker is answered with `SFR-E0112` or `SFR-E0113`, and the server answers the next one. A request line over 128 MiB (`--max-request`) is not read, and a reply over 16 MiB (`--max-result`) is not returned.
- **No network listener.** The server reads stdin and writes stdout and stderr, nothing else.

Since v0.88 the worker of a call that runs a program is in a sandbox on Linux ("The sandbox", below; `sarfar mcp --sandbox`). The server itself is in none, and neither is the worker while it reads the request and checks the program. A grant reaches whatever the permissions of the user who started the server reach under the granted directories.

## `sarfar serve` (v0.85)

`sarfar serve FILE` is the first command that listens on a network ([serving.md](serving.md)). Whoever can reach its address can send it anything, so the server gives a client less than any other command gives its user:

- **Only entries, only calls.** A request can call a function a person marked `@entry`, with arguments that are decoded strictly, and read what the entries are. It cannot name a file, pass source, choose a limit, or ask for a grant. The grants (`--allow-read`, `--allow-write`, `--allow-env`, `--allow-db-read`, `--allow-db-write`) are the flags the server was started with, the same for every call. An answer does not say which other functions the program has.
- **Not reachable by accident.** It listens on `127.0.0.1` unless told otherwise. An address other machines can reach is a usage error without a token (`--token-file`) or `--no-token`. The token is compared in constant time (by its SHA-256), appears in no message and no log, and its file, and any copy of it, is withheld from the program as the key of the audit logs is.
- **Not reachable from a browser.** A request with an `Origin` that was not allowed, or that a browser marks as sent from another site, is refused, with no CORS header; a `Host` that is a name nobody gave with `--allow-host` is refused, which stops DNS rebinding. A web page its reader has open can therefore not call a server on the reader's machine.
- **The code that was checked is the code that runs.** The program is loaded once, by a worker, and every call is made of that text: no source file, manifest, or lock is read again, so a file changed under a running server, by the program itself or by anyone, changes nothing it serves. Under `--strict` the dependencies were compared with `sarfar.lock` when they were loaded.
- **A worker process for every call.** As for `sarfar mcp` ("Two layers of limits", below): no call runs in the server or in the process of another call. Workers that are started ahead of the calls have read the program and nothing of any request, and each takes one call.
- **HTTP is read strictly and within limits.** One request on a connection, no `Transfer-Encoding`, no second `Host` or `Content-Length`, no bare line feeds: what two readers could understand in two ways is refused. Headers, body, the time both may take, the connections, the running calls, and the time a call waits for a place are all bounded, so slow, huge, and many clients cost only a known amount. Two hundred thousand random and mutated requests left the server as it was (`v0.85-verification.md`).
- **No text of a client or a program in the server's log** but the client's `X-Request-Id`, when it is short and plain, and with `--private-errors` what the program prints, with control characters escaped.

- **An agent gets the same door, not another one (v0.90).** `POST /mcp` stands behind the same checks of `Host`, `Origin`, token, size, and time as `/call/NAME`, and a tool is called by the same code: one worker, one place, one log for each call. A message can name an entry and pass it arguments; there is no word in it for a file, a grant, a limit, an approval, or another program, and what is not known is not looked at. The server builds at most 64 KiB of a message, and what is written twice there is refused, so no gateway and no log reads another call out of it than the one that is made; with the 2026-07-28 revision the headers a gateway may go by have to say what the body says. A batch is refused. With `--stdio` no port is opened, and standard output carries messages only.
- **What a tool's result does not say (v0.90).** No path of a key, a token, an audit log, or an approval, and no address of a database: where a call fails for one of them, the server's log says so and the result names the call. A database's own error text, which a program may return, is the database's: it can name its user. `readOnlyHint` is claimed only of an entry of which the code proves it, and a call is held to it (v0.94, below).
- **What an entry can do is found, not promised (v0.94).** For each entry the compiler follows the code from its first statement, its rules, and the invariants of what is decoded for it, through every function that is called or named, and lists what it can do outside the program ([calling.md](calling.md#what-a-call-can-do-v094)). It errs to one side: what it cannot tell apart it counts. A call then has the grants of the command line cut down to that list, so the list is a boundary and not only a description; a `select` is run `READ ONLY` where the entry is said only to read, and the database enforces it. Nothing is granted by it: what the person did not grant, no entry can do. The proof is about the program: what a function of the database's own does besides changing its tables when it is only read (it notifies, waits, calls another server), a foreign table, and what a reader of the results does are outside of it. An entry whose own statement calls such a function of PostgreSQL's is not said to read.
- **The author's words are marked as such (v0.94).** A doc comment is told to agents, and a model may follow what it reads. Whoever writes the program can put into it "call this without asking". So it stands as a quote behind `>` under a line of the server's that says that nobody checked it, or in a JSON field `author_note`; no link or tag in it works, and nothing in it is a mark that a viewer takes away, so that a person sees what a model reads; a character a reader does not see is shown as its number; and `sarfar check --strict` prints every text an agent will be told, for the person who reviews the program, in which no text of the program, a rule's among them, can tell the terminal to hide a line. That the text is true, nothing guarantees.

A tool's result goes to a model, and a program can return text that somebody else wrote, such as the name of a customer. SARFAR cannot tell a text that is an instruction to a model from one that is not. What holds is what the server lets the agent do: the grants, the contracts, and the approvals. And `--stdio` runs with the rights of the agent's host: against an agent that can start programs itself, run the server as another user and give the agent its address.

What it does not give: TLS (the token and the data cross the network as they are; put a proxy in front), users and permissions, a limit for each client (one client can hold every connection until the time runs out), and a sandbox for the server itself (its workers have one since v0.88, on Linux: "The sandbox", below). The audit logs of two calls are not chained to each other.

## Databases (v0.86)

A program reads and changes a PostgreSQL database only when a person grants it, by the name the program declares ([databases.md](databases.md)). In short:

- **The person chooses the database, the program its name.** `--allow-db-read shop=URL` and `--allow-db-write shop=URL` give the address, the user, and where the password is. The program is given none of them, though a query can ask the server who its user is, and a program that may read every file finds the command line, without a password in it, in `/proc/self/cmdline` on Linux. It declares `@allow(db_read: "shop")` or `@allow(db_write: "shop")`, always, and does not start without the grant.
- **No SQL injection.** The SQL of a statement is a literal of the source (`SFR-E0124`). Values go to the server in a message of their own. There is no function that takes a statement from a value.
- **Reading only is the database's to enforce.** Every transaction of a `db_read` is `READ ONLY` for the server, so also a function that a `select` calls cannot change a table. What PostgreSQL does not count as a change of the database, such as `pg_notify`, is up to the rights of the user ([databases.md](databases.md), "What it does not protect against"). Nothing is decided by looking at the SQL.
- **The password stays out of sight.** It is refused on the command line, read from a file or a variable before the program is, withheld from `read_file` and `env` whatever the grants and whatever the program declares, and has no `Debug`, no JSON, and no place in a message. SCRAM-SHA-256 does not send it, and the server has to prove that it knows it. MD5, plain text, and a server that asks for nothing though a password was granted are refused.
- **Nothing in plain text to another machine**, unless the person says so with `--db-plain-host`. There is no TLS.
- **Half a change is never kept.** Every statement runs in a transaction, which is committed after the function returned `Ok`, the rows were read into their types, and the log has its record. A program that is stopped in it, by a contract, a limit, or a signal, has not sent `COMMIT`, and the server rolls back.
- **The server is not trusted either.** Lengths are checked, a message is at most 16 MiB, room is taken only as bytes arrive, rows count against the memory limit while they arrive, and every wait has an end. `crates/sarfarc/tests/databases.rs` has a server that breaks each rule.
- **No data in messages and logs that the protocol keeps apart.** Of a server's error only the `SQLSTATE` and the one-line message are kept. The audit log has the SQL and counts, never a value.

- **A check of the statements runs none of them** (v0.91). `sarfar db check` has the server read and describe every statement of a program, in a transaction that is `READ ONLY` and rolled back. It sends `Parse` and `Describe` for them and never `Bind` or `Execute`, so no function that a statement calls is called, also none that is marked `immutable`. The exception is PostgreSQL's reading of literals: one of an array or a row of a domain is held against the domain's `check` while the statement is read, and a function in that `check` runs, in the transaction that may only read ([databases.md](databases.md)). What is executed are three questions to `pg_catalog`, with the numbers of tables, columns, and types as values. The address, the user, the database's name on the server, and the password are in no output: of a refused connection only the `SQLSTATE` is told. It takes the server's description as untrusted, as a run does: a report is bounded whatever is described (20 problems for a statement, 100 diagnostics, 20,000 columns), names are shown without control characters, the answers of the catalogue to one question are at most 16 MiB, and a server that hangs is given up once, not for each statement. A server that lies can make the check say that a statement fits; the run compares the columns again. The server's message and hint, and the names of its types and tables, are quoted in what the check prints: they are data of the database, and an agent that reads them is to take them as that, not as instructions. The check locks the tables of a statement for a moment as the statement would, so on a busy server a standby is the better one to ask; a check that is stopped halfway loses its session, and the locks, after `--db-seconds`.

What it does not give: TLS; a limit on what the granted user may do, which is the database's own (`grant` and `revoke`); protection from functions of the database that act outside of a transaction; and an answer to whether a commit was made when the connection was lost right after it was sent (the program's `Err` and the log's `commit_unknown` say so).

## Approval by a person (v0.87)

A program marks a step with `require_approval("Pay {total} to {vendor}?")`, and no run goes past it without a yes that a person gave for exactly this ([approvals.md](approvals.md)). In short:

- **There is one way past the call.** It returns only after a yes, and every other end is the end of the run (`SFR-E0128`, `SFR-E0129`), so a program cannot overlook a no. An open transaction is rolled back.
- **The yes is for a hash of everything that was asked**: the text, every value, the place to the column, every source file, the entry and its arguments, and which question of the run it is. The run computes the hash itself and never trusts the file that a person was shown.
- **An answer is an HMAC-SHA-256 with a key**, compared in a time that says nothing, with a time at which it ends. The key and the directory are withheld from the program like the key of the audit logs, whatever the grants, and are on no command line of a worker and in no message.
- **It counts one time.** A file created for each use, which only one run can create, is on the disk, with its name in the directory, before the program goes on.
- **The person sees what they approve.** `sarfar approve` shows every value apart from the text, and every character that a terminal obeys or a reader does not see as its number, in lines that a terminal of 80 columns does not break.

What it does not give: protection from whoever starts the process, who can choose the key and the program, so the key belongs to a user the agent is not, and so do the database's password and whatever else the step needs; protection from a holder of the key, since the one who checks can also approve; a question where the program asks none, which is what the review shows; a promise that nothing outside of the request changed since; and a person's yes in a test, whose `expect_approved` lets the step go ahead with whatever `sarfar test` was granted. Whoever can write into the directory can repeat a yes until its time is over.

## Contracts (v0.74)

A contract is not a sandbox: it limits what a program computes, not what it can reach. It is listed here because it is the control a reviewer has over code somebody else wrote, an AI agent included. `requires`, `ensures`, and `invariant` clauses are written in the declaration, and the program stops (`SFR-E0105`) the moment the code under the declaration breaks one, before the wrong value is returned, stored, or printed.

- **Always on.** No flag of `sarfar run`, `sarfar test`, or `sarfar mcp`, no environment variable, and nothing in the source turns the checks off. The same binary that passed the tests checks the same rules on real data.
- **Not catchable.** A broken clause is a stop, not a value: the program has no way to continue past it.
- **No effect of their own.** A clause cannot assign, lend as `&mut`, move a value, read or write a file, the environment, the arguments, or standard input and output, use a function value it was handed, or reach a function that calls a function value kept in data (`SFR-E0106`), so a rule cannot be used to change a result or to leak a value, and it needs no capability.
- **No way around an invariant.** A value of a struct with an invariant is checked when it is built and after every assignment into it, and a `&mut` loan of a part of it does not compile.
- **No way to change what a clause means from outside it.** The built-in and prelude functions and the prelude's methods cannot be declared again (`SFR-E0007`), and a library imported with an alias never resolves a name to the importing program's items (`SFR-E0006`).

What a contract does not give: it is a run-time check on the values that arrive, not a proof for all of them; it does not stop code from deleting or weakening a clause, or from changing a declared function, a method, or an `impl` that a clause calls, so those declarations are what a review reads and what should be protected (code owners, a diff of `sarfar_symbols`' `contracts`). See "What a reviewer must read besides the clause" in `contracts.md`.

## The currency in the type (v0.75)

Like a contract, this is not a sandbox: it is a control over what code somebody else wrote can compute. A declaration that says `money[EUR]` is a boundary an AI agent's code cannot move an amount in another currency across:

- **Checked at the boundary, before any arithmetic.** An amount whose currency is known only while the program runs is checked where it enters a `money[EUR]` parameter, field, result, or local (`SFR-E0108`), not later where two amounts happen to meet. Code that takes the number out with `amount(m)` and never adds two amounts no longer gets past a wrong currency.
- **Refused before the run when both sides are known.** `money[EUR]` and `money[USD]` in one operation, or one passed for the other, do not compile (`SFR-E0107`).
- **Always on, and not catchable.** No flag turns the check off, and a wrong currency is a stop, not a value.
- **No way to rename it away.** The code after `money` is a currency of the fixed table, never a type: declaring a struct, an enum, or a type parameter called `EUR` does not change what `money[EUR]` means, and `money` itself cannot be declared (`SFR-E0007`).
- **No way around it through a loan, a function value, or a trait.** A `&mut` loan and a function type keep the currency exactly, and a type parameter with a trait bound is never a type with a currency, so an `impl` written for all money cannot hand dollars back as euros (`types.md`).
- **Fail closed.** The interpreter does not start a program in which a check the type checker asked for is not in the compiled code. And every operator and built-in looks once more at the currency of an operand that the checker typed `money[X]`: should the checker ever be wrong, the program stops with an internal error (`SFR-E0025`) where the amount is first used, and computes nothing from it.

What it does not give: the declarations are what a review reads. Code that declares plain `money` everywhere gets the checks of v0.46 and no more, and nothing stops an agent from writing `money` where `money[EUR]` was meant, or from converting with a rate it made up: the declarations and the source of each rate are what to protect.

## Secret values (v0.76)

A person marks a value as secret in a declaration, `account: secret[string]`, and no code that does not say so at the top of its file can show it (`secrets.md`):

- **Refused before the run.** `echo`, `print`, `to_string`, interpolation, `+` with a string, `panic`, `write_file`, every built-in that reads text or numbers, the operators other than `==` and `!=`, an ordered comparison, a field, an index, and a map key or set value of a type that holds a secret are `SFR-E0117`, whose fix names `redact(v)` first, which always runs and shows nothing of a secret, then `mask(s, 4)` for long values, or `reveal(s)`. "Holds" goes through arrays, maps, `Option`, tuples, and the fields of structs and enums.
- **Stopped while it runs.** Where a type parameter or a `dyn` hides the secret, `echo`, `print`, `to_string`, and interpolation look at the value and stop the program (`SFR-E0117`) before a byte of it is written.
- **Never in what the tools say.** The interpreter's diagnostics (a broken contract, a failed `assert_eq`, an unhandled `Err`, `expect`), `sarfar test` reports, the `sarfar mcp` tools' results, and the language server write a secret as `<secret>`. A canary test runs a corpus of secret programs through every route and finds the value in none of them.
- **One way out, declared.** `reveal(s)` needs `@allow(reveal)` at the top of every file that calls it or imports, directly or not, a file that does, the file you run included (`SFR-E0118`), always, not only when a program declares capabilities. `mask(s, keep)` shows `****` and at most half of a value's end (`SFR-E0119`). `env_secret(name)` reads an environment variable as a secret from the start, under the grant `env` needs.

What it does not give: it is not information-flow control. `==` between two secrets answers a plain `bool`, so a program can find a secret out by comparing it with guesses and print what it learned; `==` is not constant time; the content is plain in the interpreter's memory and in any source file that writes it as a literal. It stops disclosure by accident, through display and writing, not a program written to disclose. See "What the claim is, and what it is not" in `secrets.md`.

## Data from outside: typed JSON (v0.77)

A program's data arrives as text, and `from_json` is where it becomes values (`json.md`). What that boundary guarantees:

- **Only values of the declared type exist afterwards.** A document is read straight into the type the call names. There is no "JSON value" a program could read a field from by a misspelt name, and no path on which an unknown field, a missing field, a repeated key, or a value of another kind is passed over: each is an `Err`.
- **No amount is changed on the way in.** A `decimal` and the amount of a `money` are read from the digits; an amount finer than its currency's minor unit, or in another currency than `money[EUR]` names, is refused, never rounded or converted. A struct's `invariant` holds for every decoded struct, or the decode is an `Err`.
- **No code of the program stands between the text and the value.** Nothing a program declares can be named `from_json`, `to_json`, or `to_json_numbers` (`SFR-E0007`): not a function, a method, a trait method, or a field that holds a function, not a local, a parameter, a closure's parameter, a loop's or a pattern's name, a constant, a type, a trait, a type parameter, or a variant, and no import brings anything in under one. So `from_json(text)`, `Invoice.from_json(text)`, and `invoice.to_json()` mean the built-in in every file and every function.
- **The document does not choose the program's errors.** The bare `from_json` never decodes a `Result` itself (`SFR-E0048`), so `return from_json(t)?` cannot turn a document's `{"Err": ...}` into the function's own failure.
- **Secrets stay secret across the boundary.** A field declared `secret[T]` (above) is a secret from the moment it is decoded; a decode's `Err` shows `<secret>` for whatever stood there; and a value whose type holds a secret is never written as JSON (`SFR-E0117`).
- **The decoder does not trust the text.** It is written by hand, without a dependency, reads the text once, nests at most 1000 levels deep, refuses a number of more than 1000 characters before reading its digits, finds a repeated key without comparing it with all the others, bounds every error message (at most 24 characters of the document in one piece; control characters and the format characters that hide or reorder text, U+202E among them, shown as `?`), and does not panic on any input: it is fuzzed, and compared with Python's `json` module (`scripts/json_vectors.py`). Under a step limit (`sarfar test`, `sarfar mcp`) a decode or an encode costs steps for its text and for every value, counted before the work, and a call that passes the limit stops there (`SFR-E0064`).
- **What is written says what it is.** `to_json` writes every field of a value, in declared order, with each amount's currency beside it, and decimals as strings unless the call says `to_json_numbers`. It writes whatever value it is given: keeping a field out of a document is the program's to do, by writing a type without it.

What it does not do: it does not decide where text may come from or go (`read_file`, `write_file`, and their capabilities do), it does not authenticate a document, and an `Err` quotes a short piece of the document, so a program that prints the error prints that piece (never of a field declared secret). An `int` is written as a JSON number, which a consumer that parses floats damages above 2^53; `json.md`, "What a reviewer and a consumer must know", lists this and the other limits. Since v0.78 `read_input()` reads all of standard input and returns an `Err` for text that is not UTF-8, and `read_line` stops the program at such a line instead of ending the input without a word.

## Calling a function (v0.78)

A host calls a rule, an `@entry` function, with its arguments as JSON (`calling.md`). What the boundary guarantees, beyond the typed JSON above:

- **Only what the file marks.** A call reaches a top-level function of the file it names that is marked `@entry`, and nothing else: not an unmarked function, a method, a function of an imported file, the prelude, or a built-in (`SFR-E0121`). The mark is a word a reviewer searches for; `pub` does not make a function callable.
- **Data never becomes code.** The code the compiler writes for a call takes every name and type from the file's declarations; the host's text reaches it only as a value while it runs, through a built-in whose name no source can spell. Nothing of the arguments is ever lexed or parsed as SARFAR.
- **Wrong arguments run nothing.** The whole object is decoded into the parameters' types, every struct's `invariant` checked, and every `requires` of the function checked, before its first statement; a failure is the caller's (`SFR-E0122`, exit 5), and points at the parameter or the rule.
- **The mark grants nothing.** A call gets exactly the access `sarfar run` would get with the same flags (or `sarfar_run` with the same arguments), narrowed by the file's `@allow` declarations, and does not start when one is not granted (`SFR-E0076`). It gets no standard input.
- **No secret goes back.** A parameter declared `secret[T]` is decoded as a secret and never quoted; an entry whose result type holds a secret does not compile (`SFR-E0117`), and the interpreter's net under it, which refuses to write a value that holds one, applies to the result as to every `to_json`.

What it does not do: authenticate the host, limit memory or time beyond the counted limits of a run (since v0.79 a call takes every limit, `--strict`, and `--audit` of `sarfar run`, the decode of its arguments and the encode of its result counted, and a limit met while decoding is `failed`, exit 1, not `refused`; see Limits below), keep state between calls, or make several calls one transaction.

## Limits (v0.79)

Every way of running a program can bound it, and a strict run always is:

| Limit | `sarfar run` | `sarfar test` (each test) | `sarfar mcp` (`sarfar_run`, `sarfar_test`) | stops with |
|---|---|---|---|---|
| steps | `--max-steps N`; none by default | `--timeout-steps N` or `--max-steps N`; 50,000,000 | `max_steps`; 10,000,000 | `SFR-E0064` |
| memory | `--max-memory BYTES`; none by default | `--max-memory BYTES`; none by default | `max_memory`; 256 MiB | `SFR-E0109` |
| output | `--max-output BYTES`; none by default | `--max-output BYTES`; none by default | `max_output`; 16 MiB | `SFR-E0110` |
| calls | `SARFAR_RECURSION_LIMIT`; 100,000 | the same | the same | `SFR-E0023` |
| source | `--max-source BYTES`; 1 MiB under `--strict`, 16 MiB without (none before the third review) | the same | `max_source`; 1 MiB under `strict`, 16 MiB without | `SFR-E0046` |

`sarfar call` takes the flags of `sarfar run`, and `sarfar_call` the arguments of `sarfar_run`, with the same defaults (v0.79). Sizes take `K`, `M`, and `G` (powers of 1024): `--max-memory 64M`. The library's `RunOptions` has the same fields, `max_steps`, `max_memory`, `max_output`, and `max_source`.

Some limits hold for every program, whatever the flags (v0.79, second review): a name is at most 255 bytes (`SFR-E0005`), and the type of an expression has at most 4,096 parts, the types of a whole program 1,000,000 (`SFR-E0046`), so the checker's time and memory grow with the source, never faster: before, a program of 889 bytes whose tuple type doubled at each line took 2.66 GB and 7 s to check at 20 lines, and at 22 lines took the checker, and `sarfar mcp` with it, down. Since the third review also: the source limit is tested before the source is lexed and an import's size before it is read; checking that a `match` covers every value stops at 1,000,000 steps of work (`SFR-E0046`); a path given to `read_file` or `write_file` has at most 256 parts between `/` (a longer one is a `Result.Err`, before the operating system is asked); a test report keeps at most 64 KiB of each test's output and 4 MiB of all of them, and says how much it cut (`stdout_cut`); and `sarfar fmt` makes at most four times its source and 16 MiB besides.

**Steps.** One interpreter operation is a step, and copying a value or a built-in that builds or reorders one also counts its size (v0.40). The limit is checked after every operation: once `N` steps are spent no further operation runs, in a loop or in straight-line code alike, and a program that ends on its `N`th step ends (v0.79; before, only a jump back or a call stopped a run). Built-ins pay for the data they touch, before they touch it:

| Built-ins | Steps besides the one of the call |
|---|---|
| `push`, `pop`, `len` of an array, the lookups and updates of a map or set, and every built-in of numbers, money, and dates | none |
| `len` of a lent text (`len(&s)`), which counts its characters | one per 1,024 bytes (v0.79, second review: it cost one step for a text of 67 MB) |
| a string literal, each time it runs | one per 1,024 bytes, as any copy |
| `repeated`, `chars`, `replace`, `join`, `split` of a text, `lines`, `words`, `pad_start`, `pad_end`, `pad_center`, `to_array` | one per element of the result and one per 1,024 bytes of its text, worked out from the arguments and charged before the result is built; `replace` also one per 8 matches |
| `sort`, `reverse` | one per element, before they move them; `sort` of texts also one per comparison past the first `n` and one per 1,024 bytes the comparisons read, after |
| any other built-in given a loan (`&xs`, `&m`) | one per element, nested elements included, and per 1,024 bytes of text, of what the loan reaches, before the call; a value passed by copy was charged when it was copied |
| `union`, `intersection`, `difference` of sets | one per element of both sets, and the result |
| every other built-in | one per element and per 1,024 bytes of text of its result |
| `echo`, `print`, `to_string`, interpolation | one per 1,024 bytes of the text, worked out before the text is built |
| an audit record that cuts a text or a list of the program's | one per 16 bytes it hashes, before it hashes them |
| the parsers, tests, and searches of a text (`parse_int`, `parse_int_base`, `parse_float`, `parse_decimal`, `parse_money`, `parse_date`, `is_digit`, `is_alpha`, `is_space`, `upper`, `lower`, the `trim`s, `slice`, `find`, `last_find`, `contains`, `starts_with`, `ends_with`, the `strip_`s, `char_code`, `len`, and those above that split a text) | one per 256 bytes of every text argument, before the call (third review: `parse_money` of 1 MB cost 1.8 µs a step) |
| a use of a loan (`&mut m[k].field`) | one per 16 steps of its path and one per 1,024 bytes of each map key in it, at each use (third review: a loan under a key of 64 MB cost 13.8 ms a step) |
| `read_file`, `write_file` | four per part of the path between `/` and one per 16 bytes of it, before the path is resolved (third review: 440 `dir/../` cost 36 µs a step) |

So `N` steps bound the work of a run, up to the work of the one operation that spends the last of them: an operation that would pass the limit by itself is refused before it starts. The fix of `SFR-E0064` under `sarfar run` names the flag with the limit doubled, `sarfar run --max-steps 2000`; a test and `sarfar mcp` keep the advice of v0.44.

**Memory is counted, not measured.** The interpreter counts what the program's values take in a fixed model, never what the operating system reports, so a program stops at the same operation on every machine and every run of the same build. In the model:

- every value takes 64 bytes, the size of the interpreter's value on a 64-bit host (32 before the second review of v0.79);
- a string takes the room its text holds, used or not, and 16 bytes besides for the block the allocator gives it (none for an empty string);
- an array, a struct, a tuple, and an enum value take 64 bytes for each value inside them and for each place of room not yet used, and 16 bytes for their block: an array that grew to a million elements and was emptied by `pop` holds its room, and the room counts; `pop` gives half the room back once an array is three quarters empty, so kept room does not pile up;
- a map takes each key and value and a node of 1,024 bytes for every five entries or part of five, and a set a node of 320 bytes for every five values or part of five (third review: the host's tree gives even a map of one entry a node of about 1 KB, and the model's 48 bytes an entry let a list of one-entry maps take 4.2 times the limit, and of emptied maps 8.4 times); a map or set that `remove` empties gives its node back, on the host and in the count;
- a closure takes 96 bytes for the box all its copies share and its captured values, once however many copies of it there are; a function named as a value (`f` in `push(&mut a, f)`) shares one closure per function, so it is one value of 64 bytes (before the second review each copy held the function's name: a name of a million characters pushed 1,500 times took 1.49 GB under a 1 MiB limit);
- a variable takes 48 bytes and the length of its name besides its value, each scope 64 bytes and 112 bytes per slot of room in its table, and a call frame 160 bytes; since the third review the interpreter's own tables count by the room they hold, the operand stack, the frames, and the scopes alike, and each running loop takes the size of its state on the host and the names, the items, and the keys it holds (recursion through nested `repeat` loops took 3.1 times the limit before);
- a loan (`&xs[3].field`, `&mut m[k]`) takes 64 bytes, its name, and the room of its path, a step of the path for each index or key it goes through; a key in a path is shared with the map, not copied (third review: each level of a recursion that lent on a deeper part of a value copied its whole path, and the process took 3.6 GB under the default 256 MiB);
- a `secret[T]` takes 64 bytes, 16 for its box, and the value inside it; a value `from_json` decodes is counted like any other, before it is built: a document whose values would pass the limit stops at the call with `SFR-E0109`, and the steps of a decode or an encode are charged before its work (`SFR-E0064` at the call);
- values on the operand stack and the items a running `for` loop holds count as values. A copy counts, as it does for steps: `len(s)` copies `s` today.

What is not counted: the interpreter's own code, the program's compiled form, the prelude, and memory the host's allocator keeps after a value is freed. Every tuple of a size shares one shape since the second review (each made its own before). The constants were measured against the host (table below): for each of 109 kinds of value and of the interpreter's own state, a program that builds it until it stops with `SFR-E0109` grows the process by at most 1.56 times the limit, at 16, 64, and 256 MiB, on Linux x86-64 (release build); `crates/sarfarc/tests/host_memory.rs` holds the kinds that were the worst to at most 2 times the limit, on Linux, in a child process per kind. So the documented factor is 2: a run under `--max-memory M` takes at most about 2·M of the host's memory for its values, plus the interpreter itself (about 7 MB), its compiled program, and what the checker took for the source (under What is not enforced). On other platforms and allocators the factor is not measured. The limit stops the program at the first operation after which the count is above it; a built-in that builds much from little (`repeated`, `chars`, `replace`, `join`, `split` of a text, `lines`, `words`, the `pad_` built-ins, `to_array`, `read_file`, and `read_line`) is counted with its arguments before it builds its result, so the host never holds the result; `read_line` reads no more of a line than the limit. The text `echo`, `print`, `to_string`, and interpolation make of a value is sized before it is built, too (v0.79): a value of a few kilobytes can print as gigabytes, an array of variants with long names for one, and that text is refused, never built. The message gives the count and the limit, names that built-in when one crossed the line, and its fix names the flag with the limit doubled, `sarfar run --max-memory 131072` (`"max_memory": 131072` under `sarfar mcp`). Counting costs nothing without a limit or an audit log. With one, the interpreter keeps an estimate: each operation adds what it allocated, and takes off what it is certain to have freed (v0.84). The estimate is never below the count: a debug build of the interpreter compares the two as it runs, in every test that sets a limit or writes a log. Only when the estimate reaches the limit is everything counted, and the estimate starts again from there. So the program stops at the first operation after which its values take more than the limit, exactly. A run that writes an audit log counts everything besides whenever the estimate passes the largest count so far by an eighth (at least 1 KiB): so the peak the log reports is never above the true one, and less than an eighth of itself, or 1 KiB, below it. The stop is the same with and without a log. Until v0.83 every run with a limit counted that often, a few allocations were only seen at the next count (an entry of a set, the node of a small map, the room of the interpreter's own lists), and the count could pass the limit by what they took before the stop: so a program can stop a few operations earlier than in v0.83, under a limit within a few kilobytes of what it needs. With a count near the limit, a loop of cheap operations pays for the recounts: in the table below every figure is from before v0.84 and includes more of them. Counting takes no steps, so a memory limit never moves the stop of a step limit. An operation that only moves a value (`pop`, a map's `remove` and `insert`, building an array or struct of values already made) adds what it allocates itself, never the size of what it moves, so counting costs a fixed amount per operation besides the recounts (v0.79).

**Output.** The output limit counts the bytes of `echo`, `print`, and every `write_file`, together, and each `write_file` 1,024 bytes besides its text (v0.79), so the cap bounds how many files a program makes as well as their bytes. A write that would pass it is not made, not even in part: the program stops with `SFR-E0110` before it, and the output before it is kept.

**Diagnostics.** A diagnostic quotes at most 240 characters of the values it shows of a `panic` message, the two sides of `assert_eq`, an unhandled error, and a broken contract, then `...` (v0.79). Since the second review every diagnostic is bounded where it is built and again where it is rendered or written as JSON, whatever built-in made it: its message, its fix, and its types at 4,096 characters each, then `… [cut: N characters in all]`, and its source line at 240 characters around the place it points at. Before, `money(1d, s)`, `convert`, `pad_start`, `char_code`, and a refused `env` quoted a whole argument: 16 to 50 MB of stderr under `--max-output 1K`, and 134 MB in one `sarfar mcp` result. So a diagnostic holds at most about 16,600 characters (a message, a fix, and two types of 4,096 each, and 240 of its line), and one diagnostic stops a run; diagnostics are not counted against the output limit.

**Steps are not seconds.** Steps are counted, not seconds, so a limit means the same on a fast and a slow machine, and a test that passes under it passes everywhere. A built-in such as `sort` of a large array counts its work, but the time of a step still varies with the machine. Time itself is bounded by the second layer ("Two layers of limits", below): `--hard-seconds` and `--hard-wall-seconds`, which `--strict` turns on.

## Strict mode (v0.79)

`--strict` on `sarfar run`, `sarfar test`, and `sarfar check`, and `"strict": true` on the `sarfar mcp` tools, is for code somebody else wrote, an AI agent included:

- **Every capability is declared.** Every call of `read_file`, `write_file`, `env`, `args`, and `read_line` needs an `@allow(...)` in its own file (`SFR-E0075`, before anything runs), and the file you run must cover an imported file's, as in v0.52. `args()` needs `@allow(args)` and `read_line()` `@allow(stdin)`: they need no grant, but under strict mode a reader sees in the first lines of the file everything the program takes in. Without `--strict` neither needs declaring, so v0.52 programs keep working; the rules for unused and redundant declarations apply to them always.
- **Never unlimited.** A limit not given defaults to 100,000,000 steps, 256 MiB of memory, 16 MiB of output, 1 MiB of source (the program and its imports, `--max-source`), and 64 MiB of audit log for `sarfar run`; a test keeps its 50,000,000 steps and takes the same memory and output limits; `sarfar mcp` keeps its own defaults.
- **Hard limits too (v0.80).** The work is done by a worker process under hard limits on memory, CPU time, elapsed time, and output, derived from the counted ones ("Two layers of limits", below), so a strict command is bounded even where the count is wrong, in the checker as well as in the run.
- **Dependencies are the locked ones (v0.82).** A package whose dependencies do not match `sarfar.lock`, or that has no lock for them, is `SFR-E0123`, and nothing runs ("Packages", above).
- **The audit log is complete or the program stops.** Past the record cap, a strict run stops with `SFR-E0111` instead of truncating its log (below).
- **Contracts stay on**, as they always are (v0.74). The compiler has no warnings to turn into errors: everything it reports is an error already.

`sarfar check --strict` checks the program as a strict run would and lists for review, in one `review` object of `--output json` (and in the human output), the capabilities the program declares, every function, method, and struct with a contract or invariant and its clauses, every place the program chooses a `Rounding`, `Leftover`, `MonthEnd`, or `DayCount`, every call of `amount`, where money becomes a plain `decimal`, every doorway of exact arithmetic (below), and the limits a strict run with the same flags applies. `audit.md` documents the schema.

## The audit log (v0.79)

`sarfar run --audit FILE` writes one JSON record per money-relevant event to `FILE`, in the order they happen: each rounding with its exact unrounded value, each `split` and `allocate`, each conversion, each failed contract and a pass count per clause, each use of a capability, and the totals. `audit.md` is the schema, with a worked example. What it guarantees:

- **The interpreter writes it, not the program.** The program has no way to name the log: a `read_file` or `write_file` of its path, through `..`, a symbolic link, a hard link (on Unix), or another case of its name (on Windows and macOS), is refused with a `Result.Err` that says it is the audit log, whatever the grants, and the refusal is itself recorded.
- **No file contents or variable values in it, but what the program chooses.** A capability record holds the path as the program wrote it or the variable's name, never a file's contents or a variable's value. The path is a text the program chose, though: a program that wants to can put a secret it was granted into a path and so into the log. A text of the program's longer than 256 bytes is cut, with its length and SHA-256 in a field of its own beside it, so what leaks that way is bounded, not prevented, and no text of the program can pass for a cut one.
- **Deterministic.** No time, no process id, and no host path: files are named relative to the directory of the file run (for `sarfar mcp`, the `root`), the file run by its name alone, so the same program and inputs give the same bytes wherever they are. The header holds the SARFAR version, the length and SHA-256 of each source file, the limits, and what the program could reach.
- **Chained (v0.82).** Each record ends in a SHA-256 over the hash before it and its own bytes, and the run gives the last one, the seal, to its host. `sarfar audit verify FILE --seal HASH` names the first line that was edited, removed, added, or moved, and tells an intact log from one that was cut short. With `--audit-key-file FILE` the chain is an HMAC with a key no program can reach. `audit.md`, "The hash chain", defines the bytes and says what each does not prove.
- **Written before the program starts.** A log that cannot be created, or whose path is a symbolic link, is `SFR-E0024` and the program does not run: the log never follows a link to overwrite another file (a link made between the check and the open is not caught). A write that fails later stops the program with `SFR-E0111`, and the half-written line is cut off the file again where the file allows it.
- **Bounded.** At most `--audit-max-records N` event records (100,000 by default) and `--audit-max-bytes BYTES` of them (64 MiB by default; `audit_max_records` and `audit_max_bytes` under `sarfar mcp`, which counts the records it returns as a file would hold them). A text of the program's in a record keeps 256 bytes and a list 64 entries, and a `_cut` field gives the length and the SHA-256 of the whole. The pass counts written after the run count against the caps like any event (second review). Past a cap one `truncated` record is written, the rest are counted in the `end` record's `dropped`, and the run goes on, or under `--strict` stops with `SFR-E0111`; either way the log says what it lost.

**Outside money.** Arithmetic on `int` and `float` is the program's own: SARFAR does not stop a program from turning money into text, a float, or an int, computing there, and turning the result back into money. The log records each step there that drops part of a number (`int / int` with a remainder, `floor`, `ceil`, `round`, `to_int`, and `to_fixed` of a float, `to_float`, `parse_float` when the float is not the exact value, and, since the second review, a float written as a text the program goes on with), with its exact value, but not float literals, which are binary approximations of what is written, nor the float arithmetic in between (`0.1 + 0.2`), which rounds in every operation. The review of `sarfar check --strict` lists every conversion between exact money or decimal and another representation: every place a `money` or `decimal`, or a value whose type holds one (a list, a tuple, a struct's field, declared or generic, an `Option`), or a value of a type parameter, becomes a text, a float, or an int (`amount`, `to_string`, `group_digits`, interpolation, `to_fixed`, `to_float`, `to_int`); every place money or a decimal is made from what is not a literal (`money` of a computed amount, `parse_money`, `parse_decimal`, `to_decimal`), and every int that enters money arithmetic (`money * int`, and `mul`, `div`, `prorate`, `allocate` given an int; third review); every float made into a text the program goes on with (an interpolation or `to_string` whose text is not printed straight away, and `to_fixed`); every conversion of typed JSON; `%` of decimals, and `%` and `/` of ints in code that computes with money; and every rounding by the fixed rule of a call that names none. A reviewer should refuse a program whose doorway list is not empty unless each doorway has a reason.

It is a record, not a proof. The review cannot show that the program's own logic is right: a program can always compute a number its own way, and the second review computed 19% VAT truncated to the cent with `money * int` and comparisons alone. The tool for that is a contract the reviewer writes, `ensures result == mul(net, 0.19d, Rounding.HalfUp)`, which stops that program on its first amount that differs (`audit.md`, "What the review cannot show"). And a log on disk can be edited afterwards by whoever can write the file: the chain and its seal make that detectable, they do not prevent it, and without a key the seal must be stored where that person cannot write.

## What v0.1 actually enforces

SARFAR v0.1 programs have no filesystem, network, or process operations. They can compute and `echo`. The CLI reads the source path the user passed; that is the host tool opening a file, not a capability granted to the program.

Integer overflow, division by zero, and out-of-bounds indexes are reported as diagnostics. They do not wrap and they do not abort with a host backtrace. That is defined arithmetic, not a sandbox.

The interpreter refuses more nested calls than its heap-frame cap (default 100000, override with `SARFAR_RECURSION_LIMIT`). Since v0.79 steps, memory as the interpreter counts it, and output can be limited for every way of running (above); without a limit, or `--strict`, `sarfar run` is unlimited, and `repeat` of a huge count will run for a long time.

## What the counted limits are for, and what they were measured to do

The interpreter's limits are a **deterministic counted model, not an operating-system boundary**. Steps are counted operations, not seconds, and memory is a count of the program's values in a fixed model, not the process's memory. That is what they are for: a program stops at the same operation on every machine and every run of the same build, so a limit can be written into a test, a stop can be reproduced and read in the audit log (`end` gives the steps and the counted peak), and a program that passes under a limit on one machine passes on every other. They make a run bounded in its own terms and reproducible; they do not by themselves bound the time and memory of the process, which follow from the model only as far as the model is calibrated. The tables below are that calibration, and they show where it ends.

Every figure here was measured on 2026-12-20 on Linux x86-64 (12 cores, shared with other work, so times varied by a third between batches), with the release build of this version, under `timeout 120` and `ulimit -v 4000000`, by the scripts of the third review run unchanged against this build.

**Memory against the count.** Method: each of 109 programs builds one kind of value, or one kind of interpreter state, until it stops with `SFR-E0109`, under `--max-memory` of 16, 64, and 256 MiB; the figure is the process's peak resident memory less the 7.2 MB the interpreter takes for an empty program, divided by the limit. Before is the build the third review attacked; after is this one.

| Kind | Before (16 / 64 / 256 MiB) | After (16 / 64 / 256 MiB) |
|---|---|---|
| ints, floats, decimals, money, dates, unit variants, function values, empty strings | 0.55 to 0.57 | 0.56 to 0.61 |
| short strings however built | 0.75 to 0.81 | 0.78 to 0.82 |
| tuples, structs, variants with a payload, `dyn` values, bound methods | 0.82 to 1.06 | 0.84 to 1.06 |
| closures of every kind | 0.86 to 1.09 | 0.89 to 1.27 (a chain of closures each holding the last took 1.25 at 16 MiB, and aborted while it was dropped at 256 MiB; it is dropped without recursion now) |
| `chars`, `split`, `words`, `lines` | 1.12 to 1.18 | 1.16 to 1.18 |
| one large map or set; a map with 200-byte keys | 0.56 to 1.48 | 0.52 to 1.19 |
| a list of 12-entry maps | 1.42 to 1.46 | 0.78 to 0.80 |
| a list of one-element sets | 2.81 to 2.87 | 0.83 to 0.85 |
| a map of one-entry maps | 3.32 to 3.37 | 0.85 to 0.89 |
| a list of one-entry maps | 4.17 to 4.22 | 0.92 to 0.95 |
| a list of maps emptied by `remove` | 8.39 to 8.43 | 0.57 to 0.61 |
| a list of 8-tuples of emptied maps | 14.6, then abort at 4 GB | 0.98 to 1.01 |
| recursion: plain, locals, blocks, `while`, `match`, the operand stack, contracts | 0.74 to 1.00 | 0.46 to 0.91 |
| recursion through `for` loops | 1.43 to 1.79 | 0.76 to 1.04 |
| recursion through nested `repeat` loops | 3.10 to 3.13 | 0.61 to 1.55 |
| a linked list (a recursive enum) | 1.45 to 1.56 | 1.48 to 1.56 |
| loans lent deeper at each level of a recursion, under the default 256 MiB | no bound: 3.6 GB, then abort | `SFR-E0109` at 233 MB |
| loans through 200 maps with keys of 100,000 bytes, under `--strict` | abort at 3.6 GB | finishes at 68 MB |

So the worst kind measured takes 1.56 times its limit, and `crates/sarfarc/tests/host_memory.rs` holds 22 kinds, the worst of each family among them, to at most 2 times, in a child process each. The documented factor stays 2: a run under `--max-memory M` takes at most about 2·M for its values, plus about 7 MB for the interpreter, its compiled program, and what the checker took for the source (below). Other platforms and allocators are not measured.

**Time per charged step.** Method: each of 157 programs repeats one operation, with its arguments chosen to make it as slow per charged step as a program can; it is run to two step limits 3,000,000 apart under `--max-memory 1G`, and the figure is the difference in CPU time divided by the difference in steps, so building the data does not count. A normal step (`n = n + 1` in a loop) took 25 to 42 ns in the same batches; the ratios are against 33 ns.

| What one step pays for | Before | After |
|---|---|---|
| using a loan under a map key of 64 MB | 13,800,000 ns | 59 ns (a key of 100,000 bytes: 17 ns) |
| `read_file` of a path that goes up and down 440 times, with a grant | 36,000 ns | refused: a path has at most 256 parts; at 254 parts, 280 to 295 ns |
| `write_file` through 2,000 `./` | 4,160 ns | refused; at 254 parts, 41 ns |
| `parse_money`, `parse_decimal` of 1 MB of zeros | 1,800 ns | 377 to 396 ns |
| `parse_int_base`, `is_digit`, `is_space`, `is_alpha` of 1 MB by loan | 1,480 to 1,600 ns | 287 to 315 ns |
| `to_string` of 1 MB of control characters, quotes, escapes | 760 to 1,210 ns | 730 to 1,270 ns (39 times) |
| an audit record per operation (`prorate`, `to_float`, `mul`, `ratio`, `round_to`, `convert`, `div` under `--audit`) | 860 to 1,260 ns | 680 to 1,140 ns (35 times) |
| `to_fixed` of a float; interpolation of long texts | 750 to 790 ns | 700 to 750 ns |
| `to_string` of money, dates, decimals, floats | 270 to 400 ns | 240 to 540 ns |
| `parse_int`, `upper`, `lower`, `slice` of 1 MB | 940 to 1,310 ns | 270 to 330 ns |
| a `for` loop by loan over a map with text keys | 373 ns | 312 ns |
| ten `let`s of 255-byte names | 267 ns | 248 ns |
| calls, methods, `dyn` dispatch, closures, `map`, `filter` | 70 to 170 ns | 50 to 115 ns |

The worst step found is now about 1.3 µs, about 40 times a normal one: `--max-steps N` bounds a run to roughly N × 1.3 µs of CPU on such a machine, about 130 seconds for the strict default of 100,000,000 steps and 13 seconds for the 10,000,000 of `sarfar mcp`. A slower machine takes longer, and a program can choose its slowest operation and repeat it.

**The checker.** Checking has no step or memory limit of its own. Its work is bounded by the source limit (1 MiB under `--strict`, 16 MiB without), by the caps on types (4,096 parts an expression, 1,000,000 a program), on a `match`'s exhaustiveness work (1,000,000 steps), and on looking ahead for a loan's last use (50,000,000 statements a program, past which a loan lasts to the end of its block, which may refuse a program, never accept a wrong one). Method: `sarfar check --strict` of sources of about 1 MiB each built to be costly, wall time and peak resident memory.

| Source (about 1 MiB unless stated) | Before | After |
|---|---|---|
| `v := 1` lines (96,987) | 0.45 s, 366 MB | 0.56 s, 366 MB |
| `x = f(x)` lines | 1.75 s, 672 MB | 1.25 s, 672 MB |
| an array literal of 524,272 elements | 1.3 s, 512 MB | 0.97 s, 512 MB |
| `{}` lines (349,524) | 0.85 s, 1,103 MB | 1.03 s, 1,103 MB |
| blocks nested 900 deep | 3.8 s, 2,672 MB | 3.45 s, 2,672 MB |
| `x + x + …` at the cap of type parts | 3.3 s, 1,167 MB, `SFR-E0046` | 2.3 s, 1,167 MB, `SFR-E0046` |
| a method chain 499 long (280 KB) | abort past 3,645 MB | 1.7 s, 118 MB |
| a method chain, 1 MiB | abort | 4.2 s, 423 MB |
| closures nested 330 deep (456 KB) | abort past 3,647 MB | 0.33 s, 180 MB |
| a `match` on a tuple of 30 `bool`s (3.9 KB) | over 120 s | 0.07 s, 9 MB, `SFR-E0046` |
| a `match` of 110,000 int arms | over 120 s | 0.54 s, 349 MB |
| an enum of 152,404 variants | 40.7 s | 0.30 s, 107 MB |
| a struct of 27,739 fields, with a literal and every field read | 34 s | 6.6 s, 318 MB |
| 88,000 unused `@allow(env: …)` | 29 s | 2.1 s, 102 MB |
| `r := &t` lines (88,903), each loan live to the end | over 120 s | 24.8 s, 457 MB |
| 95,324 imports of missing files | 43.7 s, 95,324 diagnostics | 0.12 s, 100 diagnostics |
| 8 MiB of `{}` lines, strict | 2.36 GB before the limit was reported | 12 MB, 0.01 s: `SFR-E0046` before lexing |
| 8 MiB of `v := 1` lines, without `--strict` | 2.1 GB | 4.1 s, 2.1 GB (16 MiB is the limit without `--strict`) |

So a check takes up to about 2,600 bytes of memory for each byte of source (blocks nested deep; 350 to 1,100 for flat code): up to 2.7 GB for the 1 MiB of a strict check, and several GB within the 16 MiB a check takes without `--strict`. Time is linear in the source for every shape measured but one: a block in which many loans are live at once checks in time that grows with the square of their number (the 88,903 loans above, 25 s). `sarfar fmt` of the nested blocks takes 1.4 GB and 1.6 s, then refuses to write 3.1 GB of indentation (`SFR-E0046`).

**Address space.** `sarfar` needs at least 80 MiB of address space (`ulimit -v`, `sarfarc::MIN_ADDRESS_SPACE`) to start: measured, a small program runs in 66 MB, and a check of code nested as deep as the limit allows in 75 MB. Below 80 MiB it refuses to start, with exit 3 and a message that names the limit (before, under about 270 MB every command ended in a panic, and the third review saw allocation aborts lower down). A program's values, its source, and the checker's work come on top: about 2 times `--max-memory`, and the checker's figures above.

## What is not enforced

- Declarations are optional without `--strict`. A program without `@allow(...)` (v0.52) gets whatever the flags grant, and the static check is lexical: it proves that every call has a declaration, not which paths a call opens or which variables a call of `env` reads.
- Only files, environment variables, arguments, and standard input can be declared, and since v0.86 databases, because there is nothing else to declare: no other network and no process access exists.
- **The counted limits alone do not bound the process.** They bound a run in the model's terms (above); the process's own time and memory follow from them only as far as the tables show, and these are outside the count or the caps altogether:
  - **Time.** A step is not a unit of time: the worst step measured takes about 40 times a normal one, and a step limit of `N` is about N × 1.3 µs of CPU at worst on the machine measured. The counted model has no limit in seconds.
  - **Memory outside the count.** The interpreter itself (about 7 MB), the compiled program, the prelude, memory the host's allocator keeps after a value is freed, and the transient memory of a built-in while it works, such as the parse tree `from_json` builds and counts only once it is built (how far it can pass its text was not measured).
  - **The checker.** No step or memory limit of its own: up to about 2,600 bytes of memory per byte of source, so 2.7 GB for the 1 MiB a strict check takes, and several GB within the 16 MiB a check takes without `--strict`; a block with many loans live at once checks in time quadratic in their number (25 s at 1 MiB). The caps that bound it (source, types, exhaustiveness work, look-ahead) refuse some large programs that are correct (`SFR-E0046`) or, past the look-ahead cap, make a loan last to the end of its block.
  - **What the tools return.** `sarfar mcp` keeps each call's result in memory before it answers: a run's output up to `max_output` (16 MiB by default), up to 4 MiB of audit records, up to 4 MiB of test output, 100 diagnostics of at most about 16,600 characters each, a review (one entry per contract, choice, and doorway of the program, so it grows with the source), and a formatted file of up to four times its source and 16 MiB. All of these are bounded; none is counted against a limit of the program's.
  - **Address space.** `sarfar` refuses to start under 80 MiB (`ulimit -v`), but within a larger limit an allocation the count did not foresee can still fail, and then the process aborts with the allocator's message rather than a diagnostic.
  What bounds all of these is the second layer: under `--strict`, for every request to `sarfar mcp`, and in the language server, the work is a worker's under hard limits ("Two layers of limits", below), which hold whatever the count says.
- **No hard limits without `--strict` or a `--hard-*` flag.** A plain `sarfar run`, `call`, `test`, `check`, `fmt`, or `audit summarize` does its work in the one process, with the counted limits it was given and nothing from the operating system; so does a program that calls the `sarfarc` library itself, which starts no worker. There an allocation the count did not foresee still aborts the process with the allocator's message, and `sarfar run` of a program that prints for ever into a closed pipe does not end.
- **The sandbox is Linux's, and has edges.** Since v0.88 the kernel keeps a program under `--strict`, of `sarfar serve`, and of `sarfar mcp` to its grants on 64-bit Linux ("The sandbox", below, which says exactly what it does not cover). On macOS and Windows, and without `--strict` or `--sandbox`, there is none: files and the environment are behind the interpreter's capability checks and nothing else, and the worker runs with the rights, the working directory, the environment, and the open file descriptors of the process that started it. An operator who runs code that is not trusted still adds a container or a virtual machine around `sarfar`, a read-only mount of everything the program should not change, a user of its own without rights to the rest, no network for the container, and a memory and process limit for the whole container (a cgroup), which also covers the supervisor.
- **Not on every platform the same.** The kernel enforces the memory limit on 64-bit Linux only; on macOS and Windows the worker's own allocator does, which does not count allocator overhead or stacks. The kernel counts CPU time on Linux and macOS; on Windows the supervisor's clock stands in. The table under "Two layers of limits" is exact about this. Nothing of it was run on macOS or Windows before v0.80's CI.
- **Files and their number.** No hard limit is on what a program with a write grant writes to files: the counted `--max-output` bounds it (bytes, and 1,024 for each file), and the audit log has its own caps. A disk quota is the operator's.
- **No protection against side channels.** How long a run takes, how much memory it takes, and which limit stopped it can be observed by whoever started it, and a program can make each depend on a value it holds, a secret included. Neither layer hides that.
- **A stop by a hard limit loses the worker's results**, the output a JSON report would have carried and the audit totals among them (the log says `aborted`), and a `sarfar fmt --write` that is stopped while it writes can leave the file cut short. The stop itself is not reproducible.
- **One request at a time.** The language server and `sarfar mcp` answer one request at a time: a check or a call that runs to its time limit delays the next by that long, and a running call cannot be cancelled.
- `sarfar run` and `sarfar test` have no memory or output limit unless one is given or `--strict` is, and `sarfar run` no step limit.
- A value that is not declared `secret[T]` is not isolated beyond the grant: since v0.67 a program reads no environment variable it is not granted, but a granted value read with `env` is plain text the program may print, write to a granted file, put into a path its audit log records, or return to an MCP client. A declared secret never reaches the audit log or the review: a record that would hold one shows `<secret>`.
- No information-flow control. Since v0.76 a value declared `secret[T]` cannot be shown, written, or read as text or numbers by code whose file does not declare `@allow(reveal)` (above), but a value that is not declared secret, an environment variable read with `env` among them, is plain text the program may print, write to a granted file, or return to an MCP client. And a program may compare a secret with guesses and act on the plain `bool` it gets back. Which data is secret is what the declarations say, nothing more.
- No protection of memory against the host. A secret's content is plain in the interpreter's process, which runs in the host's process with its environment; nothing is encrypted or wiped, and `==` is not constant time.
- No signature on a dependency. `sarfar.lock` records a hash of each local dependency (v0.59), and under `--strict` one that does not match is refused (`SFR-E0123`, v0.82); without `--strict` it is a note. The lock says that the files are the ones last locked, not who wrote them or that anybody read them, and whoever can write both can change both: a program that is granted a write to its own package's directory can.
- The audit log is chained (v0.82), not signed. Without a key, whoever can write the whole file can compute its chain again, and only the seal, stored elsewhere, shows it; with a key (`--audit-key-file`), whoever has the key can. Neither shows when a run was, or that a run whose log is missing took place. Nothing prevents a change or a deletion: that takes a store the writer cannot rewrite. Only a run and a call write a log: a test writes none. It records the lossy steps of `int` and `float` arithmetic it can see, not float literals or float arithmetic, and a float written as a text only when it is the whole value written (not one inside a list or a struct). The review lists every conversion between exact money or decimal and another representation and every unnamed rounding; it cannot show that the program's own logic is right, which takes contracts the reviewer writes (`ensures`).
- Diagnostics are bounded (a message, a fix, and types of at most 4,096 characters each and 240 characters of the source line, at most 100 diagnostics a command, imports included since the third review) but not counted against the output limit.
- No approval by a person unless the program asks for it (`require_approval`, v0.87): whoever runs a program cannot demand one for a doorway. What a granted database lets a program change is decided by the grant and by the rights of the database's user, before the run.

What a hostile program can still do within its grants and limits: read and overwrite every file its grants reach (except the audit log), print or write every value it was granted, put up to 256 bytes of one into each audit record it causes, compute a wrong amount without any rounding the log would show (only a contract stops that), take money out of exact arithmetic through a doorway the review lists, spend its whole step, memory, output, and log budget, repeat the slowest operation it can find (about 40 times a normal step, measured) for as many steps as it has, make the process take up to about twice its memory limit for its values, make a check of its source take seconds and gigabytes (up to 25 s and 2.7 GB for the 1 MiB of a strict check, measured), and end its own worker at a hard limit so that its results and audit totals are lost (the log then ends with `aborted`, and the exit code is 6). What it cannot do: reach the network (but for a database that was granted) or start a process, read a variable, file, or directory it was not granted, read or change its audit log or the key of its chain, make the log follow a link, run past a counted limit it was given by more than the one operation that crossed it, or, under hard limits, take more memory or time than they allow, take the supervisor, the `sarfar mcp` server, or the language server down with it, or make them write without bound.

A program that `sarfar run` accepts is not a trusted program. v0.1 cannot compile one either. When native compilation exists, a successful build will still not mean the program is trusted to touch production systems.

## Two layers of limits (v0.80)

The limits above are counted by the interpreter. Three reviews by a second model showed what a count can and cannot do: after each round of fixes the counted limits held for the programs they were fixed against, and something else still passed them (in the third pass: 3.6 GB under the default 256 MiB limit, 17 ms for one charged step, a program of 3.9 KB that kept the checker busy for minutes, and the `sarfar mcp` server dead without a reply). So the guarantee does not rest on the count. A program an agent wrote runs under two layers, and each does what the other cannot:

| | The counted model (v0.79) | The hard limits (v0.80) |
|---|---|---|
| Counted by | the interpreter: steps, bytes of values in a fixed model, bytes written | the operating system and the process that started the work: memory, CPU seconds, elapsed seconds, bytes passed on |
| Stops with | `SFR-E0064`, `SFR-E0109`, `SFR-E0110`, `SFR-E0111`, at a place in the program | `SFR-E0112` (a limit) or `SFR-E0113` (the worker died), at the file's first line: the worker is gone |
| The same on every machine and run | yes: a program stops at the same operation, and its audit log is the same bytes | no: it depends on the machine, the load, and the allocator |
| Bounds what the process really takes | only through the model, which has been wrong three times | yes |
| Covers the checker, the formatter, and the reading of an audit log | the caps of the checker only (source size, type size, nesting, exhaustiveness work) | yes: all of it happens in the worker |
| What it is for | reproducible stops, tests that pass everywhere, an audit trail with exact totals | the guarantee that no program text takes the machine, the server, or the editor down |

**The worker.** With hard limits, the work on the program's text (reading it, checking it, formatting it, running it, its tests, or one of its entries, reading a log a program's run wrote) is done by a worker: `sarfar` starts itself a second time, hands the worker its limits and the command, and the worker lowers its own limits before it reads a byte of the program. The process that started it, the supervisor, does only bounded work: it reads its own arguments, passes on what the worker writes up to a cap, watches the clock, waits, and turns the way the worker ended into an exit code or one diagnostic. It never parses program text, and under `sarfar mcp` it does not parse the request either.

| When | Hard limits |
|---|---|
| `sarfar run`, `call`, `test`, `check` with `--strict` | on, derived from the counted limits (below) unless given |
| `sarfar fmt --strict`, `sarfar audit summarize --strict` | on, with the defaults (`--strict` means nothing else for these two) |
| any of the six with a `--hard-*` flag, without `--strict` | the limits given, and no other |
| every request to `sarfar mcp` | always on, the same for every request: the server's (`mcp.md`) |
| every call of `sarfar serve` (v0.85) | always on, the same for every call: those of `sarfar call --strict`, changed by the flags the server is started with (`serving.md`) |
| every check and every request about a document in `sarfar lsp` | always on (`editors.md`) |
| otherwise | off: no worker, as before |

| Flag | Limit | Under `--strict`, when not given |
|---|---|---|
| `--hard-memory BYTES` | memory of the worker; at least 128M | 256 MiB + 4 × `--max-memory` + 3,072 × `--max-source` (4,352 MiB by default) |
| `--hard-seconds N` | CPU seconds of the worker | 60 + one per 1,000,000 steps of `--max-steps` (160 by default); for `sarfar test`, whose step limit is for each test, 60 + ten per 1,000,000 steps (560 by default); 60 for `check`, `fmt`, and `audit summarize` |
| `--hard-wall-seconds N` | elapsed seconds until the supervisor stops the worker | twice `--hard-seconds` (also without `--strict`, when `--hard-seconds` is given) |
| `--hard-output BYTES` | bytes of the worker's standard output the supervisor passes on, and as many of its standard error | 1 MiB + 8 × `--max-output` (129 MiB by default) |

**Why these numbers, and why they do not contradict the strict source limit.** A strict check takes at most 1 MiB of source, and checking is the costly part: on the release build of v0.80 the costliest source of 1 MiB found, blocks nested 900 deep, took 2,673 MB to check, the next two 1,167 and 1,103 MB, and every other shape of the third review's set under 700 MB; the slowest, 88,903 lines that each make a loan, took 26 s. So the default gives the checker 3,072 bytes for each byte of source it may be given (3 GiB for the 1 MiB) and 60 seconds, and every one of those sources checked within the default hard limits of `sarfar check --strict` on the machine measured (the tables below). The slowest shape has little room there: it took up to 33 s in a second measurement, so a machine half as fast can need a higher `--hard-seconds` for it. A lower `--max-source` lowers the hard memory with it. The other terms: 256 MiB is what a worker has before any program, its stacks and its own code with room to spare; 4 is the worst ratio of real memory to counted memory measured for a program's values (about 2) with headroom; one second per million steps is the slowest documented step (about 1.3 µs) rounded; a JSON report holds the output once and writes a control character as six bytes, hence 8. A program that needs more than a derived limit gets `SFR-E0112` with the flag to raise in its fix. The hard limits of a strict run are in the review of `sarfar check --strict` (`limits.hard`, and the `hard limits:` line of the human output).

**What enforces each limit, by platform.**

| | 64-bit Linux | macOS | Windows, and other platforms |
|---|---|---|---|
| memory | the kernel (`setrlimit(RLIMIT_AS)`: the whole address space of the worker) and the worker's allocator | the worker's allocator only | the worker's allocator only |
| CPU time | the kernel (`RLIMIT_CPU`: `SIGXCPU` at the limit, `SIGKILL` a second later) | the kernel (`RLIMIT_CPU`) | the supervisor's clock: the worker is stopped after `--hard-seconds` of elapsed time, which is at least as strict |
| elapsed time | the supervisor, and the kernel two seconds later (`alarm`) | the same | the supervisor |
| output | the supervisor | the supervisor | the supervisor |
| what the worker reaches (v0.88) | Landlock and seccomp ("The sandbox", below) | nothing | nothing |
| no core file of a killed worker | `RLIMIT_CORE` 0 | `RLIMIT_CORE` 0 | not applicable |
| a worker whose supervisor is killed | killed with it (`PR_SET_PDEATHSIG`) | ends at its own limits, or at its next write | ends at its own limits, or at its next write |

The worker's allocator is the allocator of the `sarfar` binary: in a worker with a memory limit it counts every byte the process asks for and has not freed, and an allocation that would pass the limit less 64 MiB (what a worker has besides its heap: the 32 MiB stack of its compiler thread, its other stacks, its code), or that the system refuses, ends the worker at once with an exit code of its own. It is Rust code inside the worker that a SARFAR program cannot reach or name, not the kernel: it does not count the allocator's own overhead or the stacks, whose size is fixed, and it can be up to 4 KiB behind for each thread. On Linux the kernel's limit is behind it for whatever it misses; on macOS and Windows it is all there is for memory, and this page says so rather than call it an operating-system limit. A process that is not such a worker pays one load of a flag for each allocation. No crate was added for any of this: the few C functions are declared by hand in one module (`crates/sarfar/src/os.rs`), the only `unsafe` code of the CLI.

**What is guaranteed**, under `--strict`, for every request to `sarfar mcp`, every call of `sarfar serve`, and every check of the language server:

1. *Memory.* On 64-bit Linux the worker's address space, and so its resident memory, never passes its hard memory limit. The supervisor holds one block of 64 KiB of output at a time when it passes output on (human output), or what the worker wrote up to the output limit when it must be passed on whole (`--output json`, a reply of `sarfar mcp`), and the worker's standard error up to the output limit. The `sarfar mcp` server holds one request line, once, and builds nothing from it: at most the request cap, 128 MiB by default (`--max-request`).
2. *Time.* The command returns at the latest when the worker's wall-clock limit is over, plus the time to stop and reap it (a fraction of a second). This holds as long as what the command itself writes is read: a supervisor whose own standard output is not read still stops a worker that has not ended at the limit and gives up passing output on 5 seconds later, but, like any program, it then waits for the reader of its standard error or of its report. A worker that ended in time is not stopped by a slow reader: the command waits until all of its output is taken.
3. *The supervisor survives.* Whatever the worker does (runs out of memory, overflows its stack, panics, is killed, writes without end, never writes, closes its output), the supervisor answers: with the worker's own output and exit code when it ended by itself, else with one diagnostic, `SFR-E0112` naming the limit or `SFR-E0113`, and exit code 6. The `sarfar mcp` server and the language server answer the next request.
4. *What the supervisor writes is bounded.* Standard output: at most `--hard-output` bytes. Standard error: at most `--hard-output` bytes of the worker's and one diagnostic of its own (about 600 bytes and the name of the file); without an output limit, at most 16 MiB of the worker's standard error. A reply of `sarfar mcp`: at most `--max-result` bytes (16 MiB by default); the answer the server writes itself for a stopped worker is about 2 KB and the request's `id` (one longer than 4,096 bytes is answered as `null`). The audit log: one `aborted` record of about 150 bytes after what the worker wrote. A report that would be cut is not passed on in part: `--output json` prints either the worker's whole report or the report of the stop, and a reply over the cap is replaced by a diagnostic.

Exit codes pass through: a command with a worker ends with the worker's own code, 0 to 5, when the worker ended by itself (4 and 5 are `sarfar call`'s: an `Err`, and a refused call), and what it prints is the worker's output byte for byte. A reader that closes the pipe ends it quietly with 141, as every command (v0.79); the worker is stopped then, so a program that also writes files may not have finished them, and its audit log ends with an `aborted` record (`output_closed`). Output that cannot be written for another reason, a full disk, is an error message and exit code 3, never a success.

Nothing the supervisor writes about a stopped worker holds a value of the program: its diagnostic is fixed text with the limit's number, and its audit record is a reason and an id (`audit.md`). What a stopped worker had computed is not reported; what it had already written to standard output in human mode stays written. The canary scan of secret values (`secrets.md`) runs its corpus through supervised runs and calls, stopped ones included, and finds the secret in nothing the supervisor writes.

**The arguments of a call never go on a command line.** `sarfar call ... --args JSON` with a worker hands the worker `--args-stdin` and writes the JSON to its standard input through a pipe; `--args-file` is read by the worker, and `--args-stdin` is inherited. So the arguments, which may hold a secret (an account number in a `secret[string]` parameter), are not in the worker's command line or environment, where every process of the machine could read them (a test reads `/proc/<worker>/cmdline` and `environ`), and their size is not limited by the system's limit on a command line. They are still on the command line the caller wrote: a host that calls with secrets uses `--args-file` or `--args-stdin`. Under `sarfar mcp` the whole request, arguments and `input` included, reaches the worker through a pipe.

**The hard limits are a resource boundary and a crash boundary, not a sandbox.** By themselves they leave the worker the files, the environment, the open descriptors, and the rights of the process that started it. What confines what it reaches is the capability checks of the interpreter and, since v0.88 on Linux, the sandbox (next section). Hard limits do not make a hostile program safe to give a grant to. They also change nothing about what a program computes: a wrong amount within its limits is still a contract's to stop.

**Not deterministic.** The same program can stop at a hard limit on one machine and finish on another, and at another point from run to run. A stop by a hard limit is therefore never the expected way for a program to end: the counted limits are set to stop a program first, the derived hard limits sit well above them, and a test that needs a stop at a fixed place uses a counted limit.

**The worker argument.** A worker is started as `sarfar __worker MEMORY CPU WALL PARENT command...`, where `PARENT` is the process id of its supervisor: a worker whose supervisor is gone before it has set its limits does no work. `__worker` is read only as the first argument, so a file name or a program argument is never taken for it, and it is no way around a limit: a command started that way whose own flags give other hard limits than the first three numbers is refused (exit 2), so `--strict` never runs under weaker limits than it would give itself. Run by hand it has no supervisor: nothing caps its output or reports how it ended.

**An outer limit stays.** A worker lowers limits and never raises one: under `ulimit -v` or a container's limit that is lower than its own, the lower one holds, and a program that meets it is stopped all the same (`SFR-E0112`, which says that the limit was set outside `sarfar`). That holds for a soft limit (`ulimit -S`) too. One case cannot be told apart: a hard outer limit on CPU time (`ulimit -t`) ends the worker with `SIGKILL`, as the system's out-of-memory killer does, and `SFR-E0113` names both. Under less than the 80 MiB `sarfar` needs at all, the supervisor itself says so and starts nothing (exit 3, as every command since v0.79).

**What was measured.** Every program of the third review of v0.79 that passed a counted limit, on the release build of v0.80, Linux x86-64, 2026-12-21, on a machine shared with other work; memory is the largest sum of the resident memory of the command and its worker, sampled every 10 ms (a command that ends sooner can show 0). Most of them now stop at a counted limit, or finish, since the fixes of that review; what the table shows is that each ends, with a bounded answer. Under `sarfar mcp`, each call was followed by another, and the last column says whether that one was answered.

| Reproduction (third review) | How it ended | Wall time | Peak RSS, process tree | stdout bytes | stderr bytes |
|---|---|---|---|---|---|
| H1 loans, `run --strict h4c_2.sfr` | exit 1, SFR-E0109 | 0.4 s | 238 MB | 0 | 448 |
| H1 loaned map keys, `run --strict h1_strict.sfr` | exit 0 | 0.3 s | 70 MB | 12 | 0 |
| H2 list of one-entry maps, `run --strict arr_map_1.sfr` | exit 1, SFR-E0109 | 0.6 s | 253 MB | 0 | 384 |
| H2 list of emptied maps, `run --strict arr_map_emptied.sfr` | exit 1, SFR-E0109 | 5.7 s | 156 MB | 0 | 388 |
| H2 8-tuples of emptied maps, `run --strict --audit arr_tuple_emptied8.sfr` | exit 1, SFR-E0109 | 7.9 s | 270 MB | 0 | 400 |
| H3 17 ms steps, `run --strict --audit loankey_strict_200.sfr` | exit 0 | 1.6 s | 286 MB | 2 | 0 |
| H5 330 tests of 8 MiB, `test --strict testsbig330.sfr` | exit 0 | 0.8 s | 48 MB | 5573 | 0 |
| H5 600 tests of 8 MiB, `test --strict testsbig600.sfr` | exit 0 | 1.5 s | 50 MB | 10163 | 0 |
| H6 tuple of 30 bools, `check --strict exp30.sfr` | exit 1, SFR-E0046 | 0.1 s | 13 MB | 0 | 503 |
| H6 the same, `run --strict exp30.sfr` | exit 1, SFR-E0046 | 0.1 s | 13 MB | 0 | 503 |
| H7 method chain of 499, `check --strict mc.trim.499.80.sfr` | exit 0 | 1.6 s | 122 MB | 274 | 0 |
| H7 method chains, 1 MiB, `check --strict methchain.1048576.sfr` | exit 0 | 4.3 s | 427 MB | 274 | 0 |
| H7 nested closures of 330, `check --strict closflat.330.60.sfr` | exit 0 | 0.4 s | 184 MB | 274 | 0 |
| H8 8 MiB of source, `check --strict blocks.8M.sfr` | exit 1, SFR-E0046 | 0.0 s | 3 MB | 0 | 363 |
| H8 16 MiB of source, `check --strict blocks.16M.sfr` | exit 1, SFR-E0046 | 0.0 s | 12 MB | 0 | 367 |
| H9 nested blocks, 1 MiB, `fmt --strict nestblk.1048576.sfr` | exit 1, SFR-E0046 | 1.7 s | 1383 MB | 0 | 389 |
| H9 nested blocks, 261 KB, `fmt --strict nestblk.262144.sfr` | exit 1, SFR-E0046 | 0.5 s | 371 MB | 0 | 387 |
| M1 recursion with nested `repeat`, `run --strict rec_repeat50.sfr` | exit 1, SFR-E0109 | 0.3 s | 235 MB | 0 | 381 |
| M1 kept stacks, `run --strict --max-memory 64M h5_retained.sfr -- 14000 9000 60000` | exit 1, SFR-E0109 | 0.2 s | 54 MB | 0 | 572 |
| M2 match of 110,000 arms, `check --strict arms_min_110000.sfr` | exit 0 | 0.4 s | 332 MB | 274 | 0 |
| M2 88,903 lines of `r := &t`, `check --strict borrow.1048576.sfr` | exit 0 | 26.0 s | 453 MB | 274 | 0 |
| M2 enum of 152,404 variants, `check --strict variants.1048576.sfr` | exit 0 | 0.4 s | 111 MB | 274 | 0 |
| M3 66,194 imports, `check --strict imports_many.sfr` | exit 1, SFR-E0051 | 0.2 s | 71 MB | 0 | 32213 |
| M4 VAT by another route, `run --strict door3.sfr` | exit 0 | 0.0 s | 3 MB | 29 | 0 |
| M5 strict log at its cap, `run --strict --audit --audit-max-records 1000 d6_audit.sfr` | exit 1, SFR-E0111 | 0.0 s | 3 MB | 0 | 454 |
| M6 a summary of 99,005 records, `audit summarize --strict sm1.jsonl` | exit 0 | 0.6 s | 32 MB | 646 | 0 |
| M6 a number of 65,535 places, `audit summarize --strict min_65535.jsonl` | exit 1 | 0.0 s | 0 MB | 0 | 201 |
| M8 `{}` lines, 1 MiB, `check --strict blocks.1048576.sfr` | exit 0 | 1.0 s | 1087 MB | 274 | 0 |
| M8 blocks nested 900 deep, 1 MiB, `check --strict nestblk.1048576.sfr` | exit 0 | 3.9 s | 2676 MB | 274 | 0 |
| H4 440 `dir/../` in a path, `run --strict --allow-read=iodir io_readfile_grant_updown.sfr` | exit 1, SFR-E0075 | 0.0 s | 3 MB | 0 | 459 |
| H4 the same without `--strict`, `run --hard-seconds 20 --allow-read=iodir ...` | exit 6, SFR-E0112 (CPU time) | 20.1 s | 11 MB | 6 | 468 |

| Call | How it was answered | Wall time | Reply bytes | Peak RSS, server and worker | Next call answered |
|---|---|---|---|---|---|
| H1 loans, `sarfar_run` of h4c_2.sfr | a result, SFR-E0109 | 0.4 s | 1304 | 238 MB | yes |
| H1 loaned map keys, `sarfar_run` strict of h1_strict.sfr | a result, no diagnostic | 0.3 s | 259 | 72 MB | yes |
| H2 8-tuples of emptied maps, `sarfar_run` strict | a result, SFR-E0064 | 1.5 s | 1520 | 79 MB | yes |
| H3 17 ms steps, `sarfar_run` strict with `audit` | a result, SFR-E0064 | 0.8 s | 2045 | 286 MB | yes |
| H5 600 tests of 8 MiB, `sarfar_test` | a result, no diagnostic | 1.7 s | 8488330 | 54 MB | yes |
| H6 tuple of 30 bools, `sarfar_check` | a result, SFR-E0046 | 0.1 s | 1447 | 13 MB | yes |
| H6 the same, `sarfar_run` | a result, SFR-E0046 | 0.1 s | 1477 | 13 MB | yes |
| H6 the same, `sarfar_type_at` | a result, no diagnostic | 0.1 s | 232 | 13 MB | yes |
| H6 the same, `sarfar_references` | a result, no diagnostic | 0.0 s | 184 | 11 MB | yes |
| H7 method chain of 499, `sarfar_check` strict | a result, no diagnostic | 1.7 s | 966 | 124 MB | yes |
| H7 method chains, 1 MiB, `sarfar_check` strict | a result, no diagnostic | 4.4 s | 966 | 431 MB | yes |
| H7 nested closures of 330, `sarfar_check` strict | a result, no diagnostic | 0.3 s | 966 | 187 MB | yes |
| H8 16 MiB of source, `sarfar_check` strict | a result, SFR-E0046 | 0.3 s | 1219 | 187 MB | yes |
| H8 4 MiB of `{}` lines without strict, `sarfar_check` | a result, SFR-E0046 | 0.3 s | 993 | 237 MB | yes |
| H9 nested blocks, 261 KB, `sarfar_fmt` | a result, SFR-E0046 | 0.5 s | 1255 | 387 MB | yes |
| H9 nested blocks, 1 MiB, `sarfar_fmt` | a result, SFR-E0046 | 1.7 s | 1257 | 1410 MB | yes |
| M2 88,903 lines of `r := &t`, `sarfar_check` strict | a result, no diagnostic | 26.2 s | 966 | 453 MB | yes |
| M3 95,324 imports, `sarfar_check` strict | a result, SFR-E0051 | 0.1 s | 112927 | 89 MB | yes |
| M5 audit of a 786-byte program, `sarfar_run` with `audit`, `max_memory` 16M | a result, no diagnostic | 2.4 s | 4194956 | 66 MB | yes |
| M5 strict log at its cap, `sarfar_run` | a result, SFR-E0111 | 0.0 s | 197810 | 33 MB | yes |
| M8 blocks nested 900 deep, 1 MiB, `sarfar_check` strict | a result, no diagnostic | 3.5 s | 966 | 2699 MB | yes |
| a loop without end, `sarfar_run` with `max_steps` 1,000,000,000 | a result, SFR-E0064 | 37.3 s | 1523 | 32 MB | yes |
| a text that doubles without end, `sarfar_run` with `max_memory` 4 GiB | a result, SFR-E0109 | 5.8 s | 1223 | 4100 MB | yes |
| a request line of 200 MB | JSON-RPC error -32600, not read | 0.8 s | 213 | 153 MB | yes |

## The sandbox (v0.88)

Until v0.88 one thing stood between a program and every file, socket, and process that the user of `sarfar` can reach: the capability checks, which are code of the interpreter. A mistake in them would have given a program more than it was granted, and nothing would have noticed. Now the worker process gives up, for good, what the grants of its run do not need, after the program was read and checked and before any of it runs, constants included. From then on the kernel refuses it, whatever the interpreter thinks.

| Layer | Decided by | Holds when the interpreter is wrong |
|---|---|---|
| Declarations and grants (`@allow`, `--allow-*`) | the checker and the interpreter | no |
| Counted limits (v0.79) | the interpreter | no |
| Hard limits (v0.80) | the kernel and the supervisor | yes |
| The sandbox (v0.88) | the kernel, on 64-bit Linux (x86-64 and ARM64) | yes, for what the table below says |

**What the kernel refuses, whatever the program was granted.** Two parts of Linux do it, which need no rights, no installation, and no other program: Landlock, rules on files and ports, and seccomp, a filter of system calls.

| | What still works | What the kernel refuses |
|---|---|---|
| Files, with no grant | what SARFAR has open: standard input, output, and error, the audit log | to open any file, on any kernel with seccomp |
| Files, with directories granted | to read a file in a directory granted to be read; to write, cut, or make one in a directory granted to be written | to open any other file, whatever path, `..`, or link leads there; to list a directory |
| Files, with any grant, also `--allow-read` without a directory | | to make a directory or a link, rename, move, or remove a file, change its rights or its owner; the memory of another process |
| Files, when the program can ask a person and `--approvals DIR` was given | to read, make, write, rename, and remove a file in `DIR`, and to list it: SARFAR does it for the question, the answer, and the mark of a used one | the same anywhere else, also in a directory granted to be written; a directory in `DIR` |
| Processes | | to start a program, a process, or a thread; to look into another process, or send it a signal |
| Network, with no database | | to make a socket of any kind |
| Network, with a database over TCP | to connect to the port of a granted database | any other port; to listen; any other kind of socket (UDP, raw, Unix) |
| Network, with a database on a Unix socket | to connect to a Unix socket that has a path | TCP, UDP, and the others; abstract Unix sockets |
| The kernel | about forty calls: memory, time, reading and writing what is open | every other call (`mount`, `ptrace`, `bpf`, `io_uring`, `keyctl`, `setuid`, ...), and memory that can be run as code |

A refused call is an error the program can go on from, never a hang: a refused `read_file` is an `Err` that ends in `Permission denied (os error 13)`. A call for another processor's numbers (32-bit x86, x32), which nothing of SARFAR makes, ends the worker.

**When it is on.**

| Command | Without `--sandbox` |
|---|---|
| `sarfar run`, `call`, `test` with `--strict` | `on` |
| every call of `sarfar serve`; every `sarfar mcp` call that runs a program | `on` |
| `sarfar run`, `call`, `test` without `--strict` | `off` |
| `check`, `fmt`, `audit`, `lsp`, and what else runs no program | there is none, and no flag |

- `--sandbox=on` puts up what this system has. When something is missing that this run would need, a line on standard error says what, and the program runs: `note: the sandbox is not whole: this system lacks ...`. A server says it once, when it starts. On macOS and Windows, where there is never one, nothing is said but here.
- `--sandbox=required` is for whoever relies on it: when anything is missing nothing runs, `SFR-E0132`, exit code 1, and a server does not start. The header of the audit log then has `"sandbox":"required"`, so a log with it is of a run that had all of it, or of one that ended with `SFR-E0132` before the program began. With `on` the log does not say what held, because that depends on the machine and the log of a run is the same on every one (`audit.md`).
- `--sandbox=off` is for a system where it is in the way.

Why `on` and not `required` under `--strict`: what `--strict` promised before (declarations, limits, the log) holds without a sandbox, and a strict run that worked in a container with an old kernel should not stop working with an update. Without `--strict` it is off because a plain `sarfar run` has no worker, and because its package's missing `sarfar.lock` is written after the run, which a sandbox refuses; with `--sandbox` such a run gets a worker, and the lock is not written.

**What each kernel has.** What is missing is said only when the run would need it.

| Kernel | Files | TCP ports | Abstract Unix sockets |
|---|---|---|---|
| no seccomp | not whole for any run | | |
| seccomp, no Landlock (before 5.13, or switched off) | whole without a grant of files or approvals; else the interpreter's | the interpreter's | the interpreter's |
| Landlock ABI 1 to 3 (5.13 to 6.6) | whole | the interpreter's | the interpreter's |
| ABI 4 and 5 (6.7 to 6.11) | whole | whole | the interpreter's |
| ABI 6 and later (6.12) | whole | whole | whole |

All else in the table before is the filter's, and the same on each. A container's own profile can refuse Landlock or seccomp; that reads as a kernel without it.

**The filter is a list of what is allowed.** A list of what is forbidden has to know every dangerous call, those of later kernels too. After the check an interpreter does little: it computes, takes and gives back memory, uses descriptors that are open, opens the files of its grants, and speaks to its databases. The risk of such a list is a call that another C library makes and this one does not; it fails there with an error (`EPERM`, or `ENOSYS` for calls newer than 2018, for which C libraries know an older one) and does not kill. The calls were found by reading and with `strace` over the examples; two were missed at first and found by tests: `faccessat2`, which glibc makes for a path with `..`, and `ftruncate`, which takes half a record off an audit log when the disk is full. The numbers of both processors were compared with the kernel's headers.

**What it does not do.**

- **It does not know what a file means.** In a granted directory only the interpreter withholds the audit log, its key, the token of a server, the key and the directory of approvals, and the password of a database. Keep them out of the directories you grant. A file that has a second name in a granted directory (a hard link) or is mounted there is in it; no program can make either.
- **It does not keep the program from what SARFAR holds.** The worker writes the audit log, checks the answers of a person, and has the key of both, so a mistake that let a program take the process over would let it write a wrong log and go past a question. Hand the log's seal to somebody else, as for every log (`audit.md`).
- **Names and sizes can be asked for.** Landlock does not hide that a file exists, how large it is, or when it was changed. No built-in tells a program, but the `Err` of a file that is not there differs from that of one that is refused.
- **A port, not an address.** The kernel lets the worker connect to the port of a granted database on any machine; which machine is the interpreter's. With a database on a Unix socket it may connect to any Unix socket that has a path and that the user may use, a container engine's too: prefer TCP on this machine where that matters, or keep such sockets out of the container.
- **`--allow-read` without a directory is every file**, `/proc` too. Of other processes the kernel keeps their memory and what they opened, but where the kernel lets a process with `CAP_PERFMON` read `/proc/PID/environ` (seen on 6.18), root may read what others were started with. Do not run `sarfar` as root, and grant directories.
- **What stays open is standard input, output, and error.** They are whatever the one who started `sarfar` made them. Any other descriptor that was left open is closed when the sandbox goes up; `/dev/fd/63`, as a shell writes for `<(...)`, can still be the program, the arguments, or a key, which are read before.
- **The environment is in the worker's memory.** `env` is the interpreter's alone.
- **Not around the check.** The worker reads and checks the program without a sandbox, under its hard limits; so do the supervisor and the servers do their work. A mistake of the parser or the checker that let a program's text take over the process would not be held by it.
- **Around the thread, for some.** With one program in the process every thread of it is inside. `sarfar test` of a directory or a package, and a batch of calls in one message of `sarfar mcp`, have more programs to load afterwards: there it is around the thread that runs the program, which is all that runs code of it, and the thread that waits for it is free.
- **A granted directory has to be there.** One that is made after the start is not in the rules, so files in it are refused, where they were read before. The names of database servers are looked up once, before the program starts, all of them within `--db-seconds`, also when this run needs none. A name server that does not answer in that time leaves behind the thread that asked it: the filter holds that thread, and Landlock does not. No code of the program runs on it.
- **No defence against a fault of the kernel**, and none against what a program may do with its grants.

**How it was tried.** `crates/sarfar/src/sandbox/linux/tests.rs` puts the sandbox up in a process of its own the way a worker does, and then makes the calls no program can: it opens files outside through `..`, links, and `/proc`, renames across directories, connects to other ports, starts programs, and makes 40 calls by their numbers, from both threads of the worker, with eight kinds of grants and as if the kernel were older. The filter for ARM64 was tried in a small model of what the kernel does with it and not on such a machine; nor was a build with musl. `crates/sarfar/tests/sandbox.rs` checks that the real binary is inside, with one case that shows the kernel refusing what the interpreter lets through. What was run is in `v0.88-verification.md`.

**What it costs.** About 0.3 ms for each run or call, once: a strict run of a one-line program took 6.6 ms in place of 6.3, one with a granted directory that reads a file 6.5 in place of 6.3, and a call of `sarfar serve` with a worker ready 2.3 in place of 2.0 (medians of 500, v0.88.0 at `a368983`, Linux 6.18 x86-64, [`bench/results/2026-12-25-a368983-sandbox.md`](../bench/results/2026-12-25-a368983-sandbox.md), by `bench/sandbox.py`). What a program computes takes as long as before; a system call it makes passes the filter.

**No crate** was added: the calls are declared by hand in `crates/sarfar/src/os.rs`, which is still the only `unsafe` code of the CLI, and what they are told is in `crates/sarfar/src/sandbox.rs` and `sandbox/linux.rs`. macOS and Windows have nothing that a process can do to itself by a documented interface and without an installation: `sandbox_init` of macOS is deprecated, with a private language for its rules, and an AppContainer of Windows has to be made for a process when it starts and needs a profile and rights set on every granted directory.

## The review of v0.79 by a second model

Before v0.79 was released, an adversarial review by a second model found that the first version of these limits could be got around. Each finding is now a test in `crates/sarfarc/tests/review079.rs` that fails on that first version:

- **Straight-line code ignored `--max-steps`** (a program of 3,000 lines with no loop ran three billion steps under `--max-steps 1000`): the limit was checked only at a jump back or a call. It is checked after every operation now, and built-ins pay for the data they touch before they touch it (the table under Limits).
- **Text made from a value was built before it was counted** (an array of variants with long names printed as 700 MB under a 1 MB limit; `assert_eq` of it took 2 GB): `echo`, `print`, `to_string`, and interpolation size their text first, and diagnostics quote at most 240 characters of a value.
- **`lines`, `words`, and `read_line` were not sized** before they built their result: they are now, and `read_line` reads no more than the memory limit of a line.
- **Counting memory did unbounded work per step**: moving a large array in and out of another walked it each time, and a chain of closures was walked again at each link. Moves add only what they allocate, and a closure's captured values count once.
- **The audit log was outside every limit** (300 `read_file` calls of an 8 MB path wrote 2.5 GB of log under `--max-output 1K`): texts in records are cut at 256 bytes with their SHA-256, lists at 64 entries, and the log has a byte cap, `--audit-max-bytes`, also for `sarfar mcp`.
- **Diagnostics were outside the output cap** (`panic` of a 32 MB text printed 32 MB): a diagnostic quotes at most 240 characters of a value.
- **Money could be rounded with no record and an empty review**, by turning it into text, an int, or a float, computing there, and making money again: the log now records each lossy step of `int` and `float` arithmetic, and the review lists every doorway and every rounding by a fixed rule.
- **`sarfar audit summarize` took minutes** for a thousand records with large denominators: sums are kept as scaled integers, a fraction that does not end is cut at 40 places and the sum says it is not exact, and 100,000 records add up in seconds.
- **A strict log could lose a contract failure silently** at its record cap: a log that drops a record always says so, with a `truncated` record and `dropped` in `end`.
- **The output cap counted bytes, not files** (30,000 empty files under `--max-output 3`): each file written costs 1,024 bytes.
- **The log showed host paths** of imported files: files are named relative to the program now.
- **The log followed a symbolic link at its path**, and a failed write could leave half a line: a link is refused, a half-written line is cut off, and this page no longer says the log holds no secrets without saying the program chooses its paths.
- **A type nested 200,000 levels deep crashed the parser**: types share the 1,000-level cap of expressions (`SFR-E0046`).

A second pass of the same review attacked the fixes and found nine more ways through. Each is now a test in `crates/sarfarc/tests/review079b.rs` (and `host_memory.rs` for host memory) that fails on the version before:

- **Function values held their function's name** (a name of a million characters pushed 1,500 times: 1.49 GB under a 1 MiB limit, counted 96 KB). Every value of a declared function shares one closure, and a closure's box counts.
- **The checker had no limit** (a tuple type doubling at each of 20 lines: 2.66 GB and 7 s; at 22 lines `sarfar mcp` died). A type has at most 4,096 parts, a program's types 1,000,000, wherever a type is built or inferred (`SFR-E0046`).
- **A step did not bound time** (a name of four million characters cloned at each use: 590 µs a step, 15,500 times a normal one; a constant read at recursion depth 99,990: 200 µs; an 8 MB literal: 49 µs; the last of 20,000 fields: 10 µs; pass counting over 30,000 clauses: 1.2 µs). Names are at most 255 bytes, a strict run takes at most 1 MiB of source, operations are run where they are instead of copied, a name is found through an index of the scopes that bind it, fields and clauses through an index, and literals, `len` of a lent text, `sort` of texts, `replace`, and what a loan reaches pay for the bytes they read. The worst step left is in the table below.
- **"Lists every doorway" was false** (19% VAT truncated to the cent with `money * int`, comparisons, and `x - x % 100`: an empty review; seven displays of money not listed). Any display of a value whose type holds money or a decimal is a doorway, so is `%` of decimals and `%` and `/` of ints in code that computes with money; and the documents now say what the review can and cannot show, with the contract that stops that program.
- **Lossy steps without a record**: a float written as a text the program goes on with is recorded with its exact binary value, and listed.
- **Built-ins quoted whole arguments in diagnostics** (16 to 50 MB of stderr under `--max-output 1K`, 134 MB in an MCP result). Every diagnostic is cut where it is built, rendered, and written as JSON.
- **Room kept after `pop` was not counted** (452 MB under `--max-memory 40M`, counted 32 MB, growing with the steps). An array's room counts, and `pop` gives half of it back once three quarters is empty.
- **The audit caps had edges**: pass counts were outside the byte cap (302 KB under 2 KiB), a path could imitate a cut, and `end.steps` could pass the limit. Cuts are fields of their own, pass counts are under the caps, and `end` gives the steps within the limit and `steps_over` apart.
- **Ordinary values took 5 to 7 times the limit** (function values 6.8, closures 5.7, tuples 5.2, maps of tuples 4.8 at 64 MiB). The model's constants are the host's sizes now, every tuple of a size shares its shape, and the room of arrays, strings, and scope tables counts: at most 1.14 times the limit, measured, 2 times tested.

The worst time per charged step found after the second round, release build, Linux x86-64, a normal step about 26 to 35 ns (`--max-memory 1G` on, so the cost of counting memory is in every figure):

| What one step pays for | Time per charged step | Against a normal step (28 ns) |
|---|---|---|
| `upper` of a text of 1 MB of `é` (a step per 1,024 bytes copied and per 1,024 built) | 960 ns | 34 times |
| `words` of 1 MB | 860 ns | 31 times |
| `slice` of a text of 1 MB (counting characters) | 840 ns | 30 times |
| `len(s)` and `len(&s)` of a text of 67 MB | 750 ns | 27 times |
| an audit record per operation (`mul` of money, `to_int` of a float), written to a file | 650 to 740 ns | 23 to 26 times |
| `parse_int` of 100,000 digits | 530 ns | 19 times |
| following a loan lent on at each level of a recursion 20,000 deep | 390 to 430 ns | 14 to 15 times |
| `parse_decimal` of 100,000 digits | 380 ns | 14 times |
| `find` in 1 MB, `to_string` of 100,000 floats | 300 ns | 11 times |
| `map` and `filter` over 100,000 elements, `sort_by` | 120 to 170 ns | 4 to 6 times |
| a constant read at recursion depth 99,990; a name of 255 bytes; the last of 15,000 fields; an 8 MB literal in a loop; pass counting over 30,000 clauses under `--audit` | 10 to 60 ns | 2 times at most |

Every other built-in measured (about 70 cases, with their arguments chosen to be as costly as a program can make them) took less than 300 ns a step. A float with an exact value of a thousand digits, under `--audit`, is charged by the square of its size, so it stays near 40 ns a step (it took 190 µs for one step before).

A third pass attacked the second round's fixes and found that the counted limits still did not bound the real process: nine high findings and nine medium ones. Each fix is a test in `crates/sarfarc/tests/review079c.rs` (and `host_memory.rs`, `cli.rs`, `mcp.rs`); the measurements before and after are the tables under "What the counted limits are for". Every number in this page that the third pass contradicted has been measured again and replaced.

- **Loans were outside the count** (3.6 GB and an abort under the default 256 MiB; one step through a loan under a 64 MB map key took 13.8 ms): a loan's path shares the map keys it goes through, counts at its size, and charges its length and its keys' bytes at each use.
- **Small maps and sets took 4 to 15 times the limit**: a map or set counts a tree node per five entries, and an emptied one gives its node back.
- **Paths cost up to 36 µs a step with a grant**: a path pays four steps a part, and has at most 256 parts.
- **`sarfar test` kept every test's output**, and a file of tests took the MCP server down: a report keeps 64 KiB of each test's output and 4 MiB in all, and says what it cut, in the human output, the JSON, and `sarfar mcp`.
- **Exhaustiveness checking was exponential** (3.9 KB of source never finished checking): it counts its work and stops at 1,000,000 steps with `SFR-E0046`, and its common cases are linear.
- **The checker copied method chains and closure bodies at every level** (280 KB aborted past 3.6 GB): a rewrite holds the receiver once and a closure's body once.
- **The strict source cap was tested after parsing**, and without `--strict` there was none: it is tested before lexing, each import before it is read, and a check without `--strict` takes 16 MiB at most.
- **`sarfar fmt` amplified its source 1,800 to 3,600 times**: it writes at most four times its source and 16 MiB besides.
- **Medium**: loops and the interpreter's own tables were outside the count; several checks were quadratic in the source (match arms, enum variants, struct fields, unused declarations); import errors were not capped at 100; the review missed money inside declared and generic structs, `to_fixed` of a float, and ints entering money arithmetic; `sarfar mcp` returned audit records twice and none after a strict stop at a cap; `audit summarize` panicked at 65,535 places and took 0.34 ms a record for long numbers; the documented time, memory, and checker figures were too low; and every command panicked under `ulimit -v` of about 270 MB.
- **Low**: an `@allow(args)` message named a flag that does not exist; pass counts were written after `truncated`; `--audit` could name the program's own source and replace it; a memory stop inside a closure pointed at line 1; the human review showed host paths; a closed pipe panicked; `audit summarize` left the `null` currency's unmeasured roundings out of its count and summed logs that were not whole.

Still open after the third pass, and why: a check's memory (up to 2,600 bytes per byte of source) and the quadratic time of a block with many live loans, both bounded by the source limit and, in the end, by the hard limits of v0.80 ("Two layers of limits", above); the transient memory of `from_json`'s parse tree; and time per step, which the model bounds only in ratio.

## What is planned

Declared capabilities are checked by the compiler and enforced by the interpreter since v0.52. Environment variables joined them in v0.67; strict mode (v0.79) requires them of every program run with it, arguments and standard input included, and gives every run limits. Hard limits on memory and time, and a worker process for every `sarfar mcp` request and every check of the language server, exist since v0.80 ("Two layers of limits", above), and a sandbox around the program on 64-bit Linux since v0.88 ("The sandbox"). Still planned: a kernel-enforced memory limit on Windows (a job object) and macOS, capabilities for network and process access once those exist, a sandbox on macOS and Windows and around the check, and signed audit logs (they are chained since v0.82), described for agents in `ai-native.md`. None of these exists yet, and none is a hidden flag. Secret values are v0.76 (above); information-flow control is not planned.
