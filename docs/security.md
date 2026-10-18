# Security

## What v0.1 actually enforces

SARFAR v0.1 programs have no filesystem, network, or process operations. They can compute and `echo`. The CLI reads the source path the user passed; that is the host tool opening a file, not a capability granted to the program.

Integer overflow, division by zero, and out-of-bounds indexes are reported as diagnostics. They do not wrap and they do not abort with a host backtrace. That is defined arithmetic, not a sandbox.

The interpreter refuses more nested calls than its heap-frame cap (default 100000, override with `SARFAR_RECURSION_LIMIT`). There is no timeout, no memory quota, and no CPU quota beyond that. `repeat` of a huge count will run for a long time.

## What is not enforced

- No `@allow(...)` syntax and no capability checker.
- No OS sandbox around the interpreter.
- No secret isolation. The process environment is the host's.
- No dependency verification, because there is no package manager.
- No audit log.
- No human-approval gate, because the language cannot yet transfer money, deploy, delete a database, or read credentials.

A program that `sarfar run` accepts is not a trusted program. v0.1 cannot compile one either. When native compilation exists, a successful build will still not mean the program is trusted to touch production systems.

## What is planned

Capabilities such as `@allow(filesystem.read)` checked by the compiler and, later, backed by an OS sandbox. Resource limits, timeouts, and secret isolation belong with that work, described for agents in `ai-native.md`. They are not hidden flags in v0.1.
