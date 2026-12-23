# Packages (v0.59)

A package is a directory with a `sarfar.toml` at its root. It may depend on other packages on the same disk, named by a path. There is no registry, no network, and no version to resolve: a dependency is exactly the directory its path names, and `sarfar.lock` records what that directory held when it was locked, so a change is noticed.

```text
examples/packages/
├── geo/                 a library package
│   ├── sarfar.toml
│   ├── shapes.sfr
│   └── units.sfr
└── app/                 a program that depends on geo
    ├── sarfar.toml
    ├── sarfar.lock      written by sarfar
    ├── main.sfr
    └── rooms.sfr
```

```console
$ cd examples/packages/app
$ sarfar run
kitchen: 12 m2
hall: 4 m2
total: 16 m2
```

`sarfar new demo` makes a package: `demo/sarfar.toml` and `demo/main.sfr`. `main.sfr` stays at the root of the package, where it was before v0.59, so a script that runs `sarfar run demo/main.sfr` works as it did. `sarfar new` prints one `created` line per file, `demo/main.sfr` first, with the platform's separator.

## `sarfar.toml`

```toml
[package]
name = "app"
version = "0.1.0"
main = "main.sfr"          # optional; main.sfr when left out

[dependencies]
geo = { path = "../geo" }  # a local directory, relative to this file
```

| Table | Key | Value |
| --- | --- | --- |
| `[package]` | `name` | Required. A letter, then letters, digits, `_`, and `-` (the rule of `sarfar new`). |
| | `version` | Required. `major.minor.patch`, three whole numbers without leading zeros, such as `0.1.0`. |
| | `main` | Optional. The file `sarfar run` runs, relative to the package's root, ending in `.sfr`, with `/` between directories and no `..`. Default `main.sfr`. |
| `[dependencies]` | a package's name | `{ path = "DIR" }`: the directory that holds the dependency's `sarfar.toml`, relative to this manifest. The key is the dependency's own `name`, at least two characters long. |

The manifest is a small, strict part of TOML, read by SARFAR itself (no TOML library): comments with `#`, `[package]` and `[dependencies]` headers, and one `key = value` per line, where a value is a string in double quotes (with TOML's escapes) or single quotes (taken as written), or, for a dependency, an inline table on one line. Anything else is `SFR-E0083`, with the file, line, and column: a key or table the manifest does not take (`edition`, `[dev-dependencies]`), a dependency given as a version (`geo = "1.0"`) or with another key (`git`, `version`, `registry`), a missing `name` or `version`, a value of the wrong kind, and TOML that is malformed or outside the subset (dotted or quoted keys, arrays, booleans, multi-line strings, `[[tables]]`). The first problem of form stops the reading; every other problem is reported.

## Importing a dependency

```sfr
import "geo:shapes.sfr" as shapes
```

An import path that starts with the name of a dependency and a colon names a file of that dependency: the part after the colon is relative to the dependency's root, the directory of its `sarfar.toml`, so `geo:lib/shapes.sfr` is `lib/shapes.sfr` inside it. Everything else about the import is as before: an alias and `pub` (v0.53) work across packages exactly as within one (an item reached through the alias must be `pub`, `SFR-E0077`), a plain `import "geo:shapes.sfr"` adds the file's items to the program's shared namespace (v0.20), and each file is loaded once however it is reached.

**Why `name:`.** The name before the colon must be a dependency name, at least two characters long, made of letters, digits, `_`, and `-`, so the form never meets a path the import could already mean:

- a Windows drive is one letter (`C:\work\x.sfr`, `C:x.sfr`), and a name has at least two;
- a path with a directory before the colon (`./notes:v2.sfr`, `lib/a:b.sfr`) does not start with a name;
- Windows does not allow `:` in a file name. On Linux and macOS a file may be named `notes:v2.sfr`: outside a package such an import keeps its old meaning, a file, and inside a package it is written `./notes:v2.sfr`.

**Where files may come from.** Every file stays inside its own package, after `..` and symbolic links are resolved: a file of the package imports only files under the package's root (and dependencies by `name:`), and a file of a dependency only files under that dependency's root, by the rule `sarfar mcp` applies to `root` (v0.44). So `geo:../app/secret.sfr`, or `import "../app/x.sfr"` inside `geo`, is `SFR-E0051`. Inside a package the boundary is the package's root, not the directory of the file you run, so a file in `tools/` may import `../lib.sfr`; outside a package the v0.20 rule is unchanged.

**Single names (v0.60).** A dependency import takes a list like any import, `import "geo:shapes.sfr" (area, Circle)`, and its files may re-export names with `pub import`, as any library's may. See the grammar's single names and re-exports.

**Dependencies of dependencies.** A dependency may have dependencies of its own, which its files import by their names. They are its own: the program can import `units:` only when its own manifest declares `units`. Every package of a program has its own name; two different directories with the same package name are `SFR-E0084`.

**Errors.** `SFR-E0084` is a dependency that cannot be used: an import whose `name:` is not a dependency of the importing file's package (its fix lists the ones declared), `name:` in a file that is not in a package, and, pointing at the manifest line, a `path` that does not exist, is not a directory, has no `sarfar.toml`, is the package itself, names a package of another name, or, under `sarfar mcp`, is outside `root`. A dependency's own manifest problems are `SFR-E0083` in that manifest. A file that is not there inside a dependency that is, `geo:nope.sfr`, is an import problem like any other, `SFR-E0051`.

## Commands

A package is found the way Cargo finds one: the nearest `sarfar.toml` in the current directory or above it.

| Command | Inside a package, without a file |
| --- | --- |
| `sarfar run [-- args]` | Runs the package's `main` file. A library package without one is `SFR-E0024` (exit 3), whose fix names `main`. |
| `sarfar check` | Checks every `.sfr` file of the package, in order of path, as a file of the package: one without `main` is a library, so no `SFR-E0013`. One report, with a diagnostic in a file that several others import given once. `capabilities` lists every file's declarations. |
| `sarfar test` | Runs every test file of the package, as `sarfar test <dir>` (v0.40) on its root, with `--filter`, `--skip`, `--list`, and the grants. |
| `sarfar lock` | Writes `sarfar.lock` from the dependencies as they are now (below). |

The files of a package are the `.sfr` files under its root, except in hidden directories and in directories that hold a `sarfar.toml` of their own, which are other packages. Paths are shown from the current directory: `rooms.sfr` at the root, `../rooms.sfr` from a directory below it.

**With a file named, nothing changes.** `sarfar run main.sfr`, `sarfar check rooms.sfr`, `sarfar test tests/`, and `sarfar fmt` work on what they name, exactly as before: `sarfar check rooms.sfr` is still `SFR-E0013`, because the named file is the program. (Since v0.64 a file named alone that has a `pub` item is a library under `sarfar check`, in a package or not; `rooms.sfr` has none.) They never read or write the lock, except that `--strict` compares it (below). What a package adds is only what an import can reach: dependencies by `name:`, and the package's root as the boundary of imports.

**Outside a package, nothing changes.** Without a `sarfar.toml` here or above, `sarfar run`, `check`, and `test` without a file are the usage error (exit 2) they always were, and the message says a package would do; `sarfar lock` is a usage error too.

## `sarfar.lock`

```toml
# sarfar.lock: the dependencies this package was last checked with (v0.59).
# Written by `sarfar lock`, and by `sarfar check`, `run`, and `test` when it is missing and they succeed.
# A hash notices a change to a dependency's files; it is not a signature.
version = 1

[packages]
geo = { version = "0.1.0", path = "../geo", hash = "sha256:..." }
```

One line per package the program depends on, directly or through another dependency, sorted by name: its `version`, its `path` from the locking package's root with `/` between directories on every platform, and a `hash`. The format is stable: the same dependencies give the same bytes, and `version = 1` names the format, so a later one can be told apart.

The hash is SHA-256 (written in SARFAR's own code, `sarfarc::package`, without a dependency), over the dependency's `sarfar.toml` and its `.sfr` files (those `sarfar check` would check there), in order of their path relative to its root. Each file contributes its path, a zero byte, its length as 8 bytes (big-endian), and its bytes, with `\r\n` read as `\n`, so a checkout with Windows line ends locks the same. Renaming, adding, or removing a file changes it; files that are not `.sfr` (notes, data) do not.

**When it is written.** `sarfar check`, `run`, and `test` in a package, without a file, write it when it is missing and the command succeeded, and say so on stderr: ``note: wrote `sarfar.lock`, locking 1 dependency``. Since v0.63 that means:

- `sarfar check` writes it only when the check passes;
- `sarfar run` only when the program checked and ran without an error, after it ran (so the note follows the program's output);
- `sarfar test` only when at least one test file ran and every test passed, after the tests; `sarfar test --list` never writes it;
- and none of them for a package with no dependency, which has nothing to lock: no file is written and nothing is said. `sarfar lock` still writes one when asked.

When a command fails, the lock stays missing and the note says so, and when it will be written:

```text
note: `sarfar.lock` is missing, so the dependencies are not locked; it is written when the check passes, or by `sarfar lock`
```

So a broken package, a library package with no dependency such as `examples/packages/geo`, or `examples/errors/unknown-dependency`, whose check fails, leaves no new file behind. (In v0.59 a failed check, or a package with no dependency, wrote one.)

When it exists and a dependency no longer matches it (its version, its path, its files, or a dependency added or removed), they say what changed and leave it as it is:

```text
note: a dependency changed since `sarfar.lock` was written: `geo`: its files changed; run `sarfar lock` to accept the change, which writes it again
```

The command still runs: the note is for the person, who decides whether the change is wanted. `sarfar lock` writes the lock again and lists the changes it accepted (``updated `sarfar.lock`: 1 dependency``), or says it is up to date. A lock that is up to date but has an older header (before v0.63, it said a missing lock is always written) is written again in the current form, and still reported as up to date. A lock that is not in the format counts as changed. With `--output json` the same note is the report's `lock` field, `{"status": "written" | "missing" | "stale", "file", "message"}`, left out when the lock is current, and when it is missing in a package with no dependency; `sarfar test` puts it in the suite report.

**Under `--strict` (v0.82).** `sarfar run`, `call`, `test`, and `check` with `--strict`, with a file named or without, and the tools of `sarfar mcp` with `"strict": true`, run and check only dependencies that are locked. When a dependency does not match `sarfar.lock`, or the package has a dependency and no lock, the one diagnostic is `SFR-E0123`, exit code 1, and nothing runs, also when the package has no tests:

```text
error[SFR-E0123]: the dependencies of the package `app` are not the ones `sarfar.lock` records: `geo`: its files changed; strict mode runs only dependencies that are locked, so nothing ran
  --> sarfar.toml:1:1
  |
  = suggested fix: Restore the dependency as it was locked; or have a person review the change, then run `sarfar lock` in the directory of `sarfar.toml`, which records the dependencies as they are now.
```

A strict command never writes the lock: a missing one is refused, not made, since only a person can say that what is there now is what was reviewed. The dependencies are compared as they were loaded for this command, not read a second time. An import can also name a file of a dependency that the lock does not hash: one in a hidden directory, one whose name does not end in `.sfr`, or one of a package inside the dependency that the program does not depend on. Under `--strict` such an import is `SFR-E0123` too. A package with no dependency needs no lock. The package's own files are not in its lock: the header of an audit log names them with their hashes (`audit.md`).

**What it protects against.** The lock notices changes; it does not stop attacks. Whoever can change a dependency's files can usually change the lock beside them, and nothing is signed. It tells a person that the code they depend on is not the code they last locked, as when a sibling directory moved on to another branch. Dependencies are read from the local disk only, so no network fetch can swap them.

## Capabilities

A dependency's `@allow(...)` declarations (v0.52) follow the rule for any imported file: the file you run must cover each of them. `geo/cache.sfr` with `@allow(read: "cache/")` needs `@allow(read)`, or a directory that contains `cache/`, in the file you run, and a declared directory is relative to the program's directory, not the dependency's. A dependency cannot widen what a program may touch. See `security.md`.

## `sarfar mcp`

The tools take source as text and read imports only under `root`. When `root` holds a `sarfar.toml`, it is a package: `sarfar_check`, `sarfar_run`, and `sarfar_test` read the manifest there, and `name:` imports resolve. Nothing outside `root` is read, so a dependency whose path leads outside `root` is `SFR-E0084` with a clear message, and its fix says to put it inside the package (for example `vendor/geo`) or use the CLI. The server never writes `sarfar.lock`, since writing a file needs a grant and the lock is not the program's to write: instead each result has a `lock` field, `{"status": "missing" | "stale", "file": "sarfar.lock", "message"}`, when the lock is missing or a dependency changed, and none when it is current or, since v0.63, missing in a package with no dependency. With `"strict": true` a lock that is missing or stale is `SFR-E0123`, as for the CLI. Paths in these messages are relative to `root`. See `mcp.md`.

## Editors

The language server reads imports the way `sarfar check` does, so in a file inside a package, `name:` imports resolve: go to definition opens the dependency's file, hover shows its types, completion after `shapes.` lists its `pub` items, and references and rename reach it like any imported file. A missing dependency is `SFR-E0084` as you type. The server never reads or writes the lock. See `editors.md`.

## Not yet

A registry, fetching over a network, version requirements and choosing among versions, renaming a dependency (its key is its package's name), workspaces of several packages, `sarfar fmt` over a whole package, a flag other than `--strict` that fails a command when the lock is stale, signed locks, publishing, and development-only dependencies. These are on `roadmap.md`, phase 13.
