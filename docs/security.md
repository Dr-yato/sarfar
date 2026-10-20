# Security

## Files and input (v0.18)

Since v0.18 a program can read its arguments (`args()`), read standard input (`read_line()`), and write output (`echo`, `print`). It can read and write files only with permission from the person who runs it:

```console
$ sarfar run tool.sfr                           # no file access at all
$ sarfar run --allow-read=data tool.sfr         # read files under ./data only
$ sarfar run --allow-read --allow-write=out t.sfr  # read anywhere; write under ./out
```

- **Denied by default.** Without a grant, `read_file` and `write_file` return `Result.Err("permission denied: ... needs --allow-read ...")`. Nothing is opened. The library default (`RunOptions::default()`, and `run_source`) grants nothing.
- **Grants are directories, resolved.** `--allow-read=DIR` allows paths inside `DIR` after `..` and symbolic links are resolved on both sides, so `DIR/../secret` and a link inside `DIR` that points outside are denied. `--allow-read` with no directory allows any path the process can reach. Both flags may be repeated.
- **No writing through links, no special files.** `write_file` refuses a path that is a symbolic link, including a dangling one, which would otherwise create a file wherever it points. `read_file` reads only regular files of at most 64 MiB, so a FIFO, a device, or a huge file inside an allowed directory is an error, not a hang.
- **Known limit: a check-then-open race.** The path is resolved and checked, then opened. Another process that can change the allowed directory at that moment could swap in a link. The program cannot do this itself, since SARFAR has no way to create links. Closing the race needs OS-level `openat`-style resolution, which is planned with the sandbox.
- **Failures are values.** A missing file, a denied path, or an OS error is a `Result.Err` with a message. It does not crash the program.
- **The person running it decides.** Permissions are flags on `sarfar run`, not declarations inside the program, so a program cannot grant itself access. Declaring the access a program expects in its source, with `@allow(...)`, which the checker would compare against the grant, is still planned.

Imports (v0.20) are read by the compiler, not by the program, so they need no grant. They are confined to the directory of the file being run, after resolving `..` and symbolic links. An untrusted program therefore cannot use `import "/etc/hosts"` to make the checker read, and echo in its error output, a file outside the project.

There is still no network, process, or environment access, so a program cannot reach those even with a grant.

## What v0.1 actually enforces

SARFAR v0.1 programs have no filesystem, network, or process operations. They can compute and `echo`. The CLI reads the source path the user passed; that is the host tool opening a file, not a capability granted to the program.

Integer overflow, division by zero, and out-of-bounds indexes are reported as diagnostics. They do not wrap and they do not abort with a host backtrace. That is defined arithmetic, not a sandbox.

The interpreter refuses more nested calls than its heap-frame cap (default 100000, override with `SARFAR_RECURSION_LIMIT`). There is no timeout, no memory quota, and no CPU quota beyond that. `repeat` of a huge count will run for a long time.

## What is not enforced

- No `@allow(...)` syntax. File access is granted per run with `--allow-read` and `--allow-write` (v0.18), not declared in the program.
- No OS sandbox around the interpreter.
- No secret isolation. The process environment is the host's.
- No dependency verification, because there is no package manager.
- No audit log.
- No human-approval gate, because the language cannot yet transfer money, deploy, delete a database, or read credentials.

A program that `sarfar run` accepts is not a trusted program. v0.1 cannot compile one either. When native compilation exists, a successful build will still not mean the program is trusted to touch production systems.

## What is planned

Capabilities such as `@allow(filesystem.read)` checked by the compiler and, later, backed by an OS sandbox. Resource limits, timeouts, and secret isolation belong with that work, described for agents in `ai-native.md`. They are not hidden flags in v0.1.
