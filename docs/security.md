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
- **Known limit: a check-then-open race.** The path is resolved and checked, then opened. Another process that can change the allowed directory at that moment could swap in a link. The program cannot do this itself, since SARFAR has no way to create links. Closing the race needs OS-level `openat`-style resolution, which is planned with the sandbox.
- **Failures are values.** A missing file, a denied path, or an OS error is a `Result.Err` with a message. It does not crash the program.
- **The person running it decides.** Permissions are flags on `sarfar run`, so a program cannot grant itself access. Since v0.52 a program may also declare in its source the access it expects, with `@allow(...)` (below). A declaration grants nothing: it lets the checker compare the code with what it asks for, and the run compare it with what the person granted.

Imports (v0.20) are read by the compiler, not by the program, so they need no grant. An aliased import, `import "path" as name` (v0.53), and one with a list, `import "path" (name)` (v0.60), are read and confined exactly like a plain one; `pub` decides which names other files may use, which is a matter of program structure, not a security boundary. They are confined to the directory of the file being run, after resolving `..` and symbolic links. An untrusted program therefore cannot use `import "/etc/hosts"` to make the checker read, and echo in its error output, a file outside the project. (Before v0.44, a file named without a directory, as in `sarfar run main.sfr`, was not confined; that is fixed and tested.)

Inside a package (v0.59) imports are confined to the package's root, and the files of each dependency to that dependency's root, by the same rule (see "Packages" below).

There is still no network or process access, so a program cannot reach those even with a grant. Environment variables can be read since v0.67, only with a grant (below).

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

The declarations cover files and, since v0.67, environment variables, because those are all a program can reach: there is no network or process access to declare.

## Packages (v0.59)

A package depends on other packages by local path (`packages.md`). What that means for safety:

- **No network, no registry.** A dependency is a directory on the same disk, named in `sarfar.toml` by a path relative to it. Nothing is downloaded, so nothing can be swapped in transit, and no name is looked up anywhere.
- **Each package stays in its directory.** A file of a dependency imports only files under that dependency's root, after `..` and symbolic links are resolved, and a file of the package only files under its root, or a dependency's by `name:`. A dependency cannot reach into the program that uses it, or into a sibling it does not declare.
- **A dependency cannot widen access.** Its `@allow(...)` declarations must be covered by the file you run, as any imported file's are (v0.52), and only the declarations of the file you run count at run time. Imported code, from a dependency or not, gets no grant of its own.
- **The lock notices changes, not attacks.** `sarfar.lock` records a SHA-256 over each dependency's `sarfar.toml` and `.sfr` files. When they change, `sarfar check`, `run`, and `test` say so and leave the lock as it was until `sarfar lock` writes it again. Nothing is signed, and whoever can change a dependency's files can usually change the lock too, so a current lock says the files are the ones last locked, not that anyone trustworthy wrote them. The command still runs with a stale lock: a note, not a refusal.
- **`sarfar mcp` reads only under `root` and writes no lock.** With a `root` that holds a `sarfar.toml`, the tools use the manifest, but a dependency whose path leads outside `root` is refused (`SFR-E0084`) without being read, and the lock is reported missing or stale in the result, never written: writing a file needs a grant, and the lock is not the program's.

## `sarfar mcp` (v0.44)

`sarfar mcp` lets an AI agent check, run, and test code it wrote (see `mcp.md`). The agent is not the person who started the server, so the server gives a program less than `sarfar run` does, and every widening is an argument of the call, visible where the client asks for approval:

- **Source as text, no files read.** The tools take the program as a string. `path` is only a name for diagnostics and is never opened. The `files` of the navigation tools (v0.57) are texts too, and their paths must be inside `root` after resolving `..` and symbolic links, like imports; the programs of those files read their own imports only under the file's directory.
- **Imports only under `root`.** Without the call's `root` argument every `import`, aliased (v0.53) or not, is refused (`SFR-E0051`) and nothing is read. With it, imports are resolved against that directory and confined to it, after resolving `..` and symbolic links, as for `sarfar run`. A `root` with a `sarfar.toml` is a package (v0.59): its dependencies must be inside `root` too, or they are refused, and its lock is reported, not written.
- **The server's environment stays with the server (v0.67).** `env` is refused (`SFR-E0094`) unless the call passes `allow_env`: `true` is `--allow-env` (every variable of the server's process) and a list of names is `--allow-env=NAME,...`. Without it nothing of the server's environment, which may hold the credentials of the person who started it, reaches the program or the tool result. The refusal names the `allow_env` argument, never the CLI flag. A program that declares `@allow(env...)` is compared with `allow_env` before it starts and narrowed to its names, as under `sarfar run`.
- **File access as for `sarfar run`.** `read_file` and `write_file` are denied unless the call passes `allow_read` or `allow_write`: `true` is `--allow-read` (any path) and a list of directories is `--allow-read=DIR` for each, with the rules above. A program that declares `@allow(...)` (v0.52) is compared with the grant before it starts and narrowed to its declarations, as under `sarfar run`; its declared directories are found under `root`. Since v0.54 the paths the tools show for them are relative to `root`, so a client is not told where `root` is on the server's disk (a link out of `root` is refused without its target), and a relative directory in `allow_read` or `allow_write`, like a relative path in the program's `read_file` and `write_file`, is relative to `root` when the call names one. That changes only where a relative path starts: the grant is checked on the resolved path, after `..` and links, as before.
- **No input, no arguments, no streaming.** `read_line()` returns `None` at once, so a program cannot read the protocol stream, and `args()` is empty. Output is collected, never written to the server's stdout, and returned cut at 64 KiB.
- **A step limit.** Each run, and each test, stops with `SFR-E0064` after 10,000,000 interpreter steps unless the call sets `max_steps` (at most 1,000,000,000). This bounds endless loops and recursion. It is the step limit of `sarfar test` (v0.40), so a copy, and a built-in that builds or reorders a value, also count its size. It is not a timeout: steps are counted, not seconds, and memory is not limited.
- **No network listener.** The server reads stdin and writes stdout and stderr, nothing else.

It is still not an OS sandbox. The server runs with the permissions of the user who started it, and a grant reaches whatever those permissions reach under the granted directories.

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

What it does not do: authenticate the host, limit memory or time (`sarfar_call` has the step limit of `sarfar_run`; `sarfar call` has none, like `sarfar run`), keep state between calls, or make several calls one transaction.

## What v0.1 actually enforces

SARFAR v0.1 programs have no filesystem, network, or process operations. They can compute and `echo`. The CLI reads the source path the user passed; that is the host tool opening a file, not a capability granted to the program.

Integer overflow, division by zero, and out-of-bounds indexes are reported as diagnostics. They do not wrap and they do not abort with a host backtrace. That is defined arithmetic, not a sandbox.

The interpreter refuses more nested calls than its heap-frame cap (default 100000, override with `SARFAR_RECURSION_LIMIT`). There is no timeout, no memory quota, and no CPU quota beyond that, except the step limit `sarfar test` sets for each test (v0.40) and `sarfar mcp` for the programs and tests it runs (v0.44). Under `sarfar run`, `repeat` of a huge count will run for a long time.

## What is not enforced

- Declarations are optional. A program without `@allow(...)` (v0.52) gets whatever the flags grant, and the static check is lexical: it proves that every call has a declaration, not which paths a call opens or which variables a call of `env` reads.
- Only files and environment variables can be declared, because there is nothing else to declare: no network or process access exists.
- No OS sandbox around the interpreter.
- No information-flow control. Since v0.76 a value declared `secret[T]` cannot be shown, written, or read as text or numbers by code whose file does not declare `@allow(reveal)` (above), but a value that is not declared secret, an environment variable read with `env` among them, is plain text the program may print, write to a granted file, or return to an MCP client. And a program may compare a secret with guesses and act on the plain `bool` it gets back. Which data is secret is what the declarations say, nothing more.
- No protection of memory against the host. A secret's content is plain in the interpreter's process, which runs in the host's process with its environment; nothing is encrypted or wiped, and `==` is not constant time.
- No dependency verification beyond noticing changes: since v0.59 `sarfar.lock` records a hash of each local dependency, which is not a signature, and a stale lock is a note, not an error.
- No audit log.
- No human-approval gate, because the language cannot yet transfer money, deploy, delete a database, or read credentials.

A program that `sarfar run` accepts is not a trusted program. v0.1 cannot compile one either. When native compilation exists, a successful build will still not mean the program is trusted to touch production systems.

## What is planned

Declared capabilities are checked by the compiler and enforced by the interpreter since v0.52. Environment variables joined them in v0.67. Still planned: requiring them of every program that touches files or the environment, capabilities for network and process access once those exist, and an OS sandbox behind them. Resource limits and timeouts belong with that work, described for agents in `ai-native.md`. They are not hidden flags. Secret values are v0.76 (above); information-flow control is not planned.
