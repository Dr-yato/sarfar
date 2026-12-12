# SARFAR roadmap

v0.1 is a front end plus a temporary tree-walking interpreter. Phases below are the planned compiler. A phase is not done just because the interpreter can imitate part of it.

Nothing here is a schedule. It is the order of the technical work.

## Language and compiler

### 1. Compiler project

Workspace, CLI, diagnostics, examples, and the decision that `sarfarc` is a library and `sarfar` is the command.

**v0.1:** the workspace, CLI, and docs exist. `build` and `test` are stubs. The pipeline stops at a tree-walking interpreter. There is no IR and no object file.

**v0.55:** the whole test suite runs on Windows in CI, in the `test` matrix beside Linux and macOS, through the same `scripts/ci.sh test` step, which now runs every test binary even after one fails (`--no-fail-fast`); the `build-tests` step, which only compiled the tests for Windows, is gone. The code was fixed, not the tests loosened. `sarfar lsp` converts between `file://` URIs and Windows paths (`file:///C:/x/y.sfr` and VS Code's `file:///c%3A/x/y.sfr` are `C:\x\y.sfr`, and a share is `file://server/share/x`), with percent-encoding, by string logic that takes the platform as an argument, so both spellings are tested on every host. Resolved paths drop the `\\?\` and `\\?\UNC\` prefixes `canonicalize` gives on Windows when the plain path names the same file (`sarfarc::paths`, written for SARFAR rather than taken from the `dunce` crate), so imported files, the directories `@allow` names, and the MCP tools' `root` are shown and compared without them. One rule for printed paths: as the platform spells them, the typed part kept as typed and what SARFAR adds joined with the platform's separator, so `sarfar test examples` prints `examples\sub\b.sfr` on Windows. Under `sarfar mcp` the `allow_read` / `allow_write` value a fix suggests is a JSON string, so a Windows path's `\` is escaped. `.gitattributes` keeps every text file LF on checkout, as the examples and README fixtures need with Git for Windows' `core.autocrlf`. The tests that make symbolic links, take a directory's permissions away, make a named pipe, or run `/bin/sh` stubs stay Unix-only, each with its reason (`CONTRIBUTING.md`); the tests of arguments and file names that are not Unicode now also run on Windows, with an unpaired surrogate. Symbolic links on Windows and a CI job that runs clippy for Windows remain. No new ids.

**v0.48:** continuous integration. GitHub Actions (`.github/workflows/ci.yml`) runs on every pull request and every push to `main`: `cargo fmt --check`, clippy with warnings as errors, `cargo test` on Linux and macOS, the tests compiled on Windows, a check with the minimum Rust version, the README's console transcripts re-run against a release build, and `sarfar fmt --check` on the examples. `scripts/ci.sh` runs the same steps locally (`CONTRIBUTING.md`). `rust-version = "1.82"`: 1.81 lacks `Option::is_none_or` and `iter::repeat_n`. `scripts/check_readme.py` replaces the integrator's private script; the files the README names without a directory are in `scripts/readme-files/`. The test for a path that is not UTF-8 skips macOS, whose file systems refuse such names. The language server problem the macOS runs found, an imported file named by its resolved path under a directory reached through a symbolic link, was fixed in v0.47, so the LSP tests keep the temporary directory as the system names it, behind `/var` on macOS as an editor sees it. Running the tests on Windows arrived in v0.55.

**v0.47:** known gaps from v0.37 to v0.46, fixed. A lone `\r` ends a line everywhere a position is computed, as in the lexer and LSP: one line index (`sarfarc::lines`) now serves diagnostics' snippets, the formatter, navigation, references and rename, and the language server's UTF-16 positions. An argument that is not UTF-8 no longer panics the CLI: a path is `SFR-E0024` (exit 3), anything else a usage error (exit 2). `cargo build` and `clippy` print no manifest warnings (the unused `workspace.package.description` and `serde_json` dependency of `sarfarc` are gone). Under `sarfar mcp` a refused `read_file` or `write_file` names the `allow_read` / `allow_write` argument, not the CLI flag (`RunOptions::interface`). In the language server an import that is open in the editor is read from its text, also when it was never saved; opening, changing, or closing a file checks the open files that import it again; and files are compared by resolved path but answered with the editor's URIs, so a workspace behind a symbolic link works. Hover on a closure's `fn` or parameter list shows the closure, also over several lines. A file with `test` blocks and no `main` is a test file, which `check`, the language server, and `sarfar_check` accept; `run` still reports `SFR-E0013`, pointing at `sarfar test`. No new ids.

**v0.54:** known gaps from v0.47 to v0.53, fixed, with no new language features. Fixes that work when pasted: `SFR-E0010` for a built-in used as a value suggests a closure with the built-in's own types (`fn(path: string) -> Result[string, string] { read_file(path) }`), of the form the expected function type asks for when one is known (`map(&rows, len)` over `[[int]]`, `f: fn(float) -> float := abs`); writing a loop variable (`SFR-E0012`), which cannot be declared `mut`, suggests looping over `&mut` where the loop goes over an array or a map's values in a place that can be lent, with the part to write for a tuple pattern, or copying the value into a `mut` local with a free name, and writing the element of a loop over `&` (`SFR-E0033`) suggests the `&mut` loop. After `SFR-E0043` for a tuple pattern in a loop over `&mut`, writing one of its names is not reported again. `sarfar test <dir>` labels a file stopped by `SFR-E0076` `does not start`, not `does not check`, in human output and JSON alike: reports have a `status` (`ran`, `does_not_check`, `does_not_start`, `cannot_be_read`), the suite counts `files_not_started`, and `sarfar_test` returns the same field. Under `sarfar mcp`, capability paths and `SFR-E0076`'s messages and fixes are relative to `root`, never the absolute path it resolves to, and a relative directory in `allow_read` / `allow_write`, like a relative path in the program's `read_file` and `write_file`, is relative to `root` when the call names one, so the fix works when pasted; the CLI keeps its paths. Completion works in a line whose call, index, or array is not closed yet (`map(&points, Point.`, `echo(to_string(p.`), by completing in a copy whose line is closed at the cursor. In the language server alone, a file with no `main` that declares items is a library and gets no `SFR-E0013`; `check` and `run` keep it. `cargo doc --workspace --no-deps` prints no warnings, and `scripts/ci.sh doc` and a `rustdoc` CI job keep it so with `RUSTDOCFLAGS="-D warnings"`. Completion in a call opened on an earlier line arrived in v0.57. No new ids.

### 2. Lexer

Turn source into tokens with stable spans.

**v0.1:** implemented for the grammar in `grammar.md`, including interpolated strings. Tested.

### 3. Parser and AST

One grammar, one AST, diagnostics instead of panics.

**v0.1:** implemented for that grammar. Tested. The formatter prints this AST back out.

### 4. Variables, arithmetic, and printing

Bindings, checked arithmetic, and `echo`.

**v0.1:** implemented in the interpreter, with overflow and division by zero as runtime diagnostics. Tested. Not yet lowered to machine code.

### 5. Functions, conditions, and loops

Functions, `if` / `else`, `repeat`, arrays, and `for`.

**v0.1:** implemented in the interpreter for the forms in `grammar.md`. Tested. No closures, no methods, no `break`.

**v0.50:** methods and associated functions as values. `Type.name` without a call is a function value: `Point.origin` is a `fn() -> Point`, and a method takes its receiver first, typed as `self` is, so `Point.norm` is a `fn(&Point) -> int`. It works for structs and enums (the prelude's `Option` and `Result` included), for trait methods through an implementing type (`Square.describe`, default methods too), and for the trait methods of `int`, `float`, `string`, `bool` (now also `int.label(&n)` as a call), and `money`. Where the expected function type takes a parameter by value and the function borrows it, the value lends each argument for the call, so `map(&points, Point.norm)` and `sort_by(&mut people, Person.older)` work although the prelude passes copies; a `&mut` parameter is never lent a copy (`SFR-E0008`). A generic function or method (`Pair.swap`, `same[T]`) takes its type arguments from the expected function type, and is `SFR-E0010` where nothing fixes them; one with trait bounds is never a value. A by-value `self` consumes its argument at each call. Nothing changes after type checking: a method value is a reference to the plain function `Point.norm`, so ownership and the interpreter need no new rules, a closure still never holds a loan (`SFR-E0060`), and references stay second-class. `value.method` without a call is the new `SFR-E0073`, with a fix that names the method through its type or wraps the call in a closure; a variant with fields is not a function value (`SFR-E0041`, with the closure as the fix). Hover shows a method value's own type, and definition, references, and rename include it. Bound methods, variant constructors as values, method values through a trait name or a type parameter, and generic functions with bounds as values remain. New id `SFR-E0073`.

**v0.28:** ranges in `for` loops, `for i in 0..n` and `for i in 1..=n`, with bounds evaluated once and no overflow at `int`'s limits, and indexed loops, `for i, x in xs` (also over `&xs` and `&mut xs`). Ranges as values, steps, and iterating maps remain.

**v0.25:** functions are values. Function types `fn(int) -> int`, closures `fn(x: int) -> int { x * 2 }` that copy or move in what they capture, declared functions passed by name, calls of any expression of a function type, and the prelude's `map`, `filter`, `fold`, `any`, and `all`. A closure never holds a loan (`SFR-E0060`), so references stay second-class. Closures that change their captures remain; inferred signatures arrived in v0.45 and methods as values in v0.50.

### 6. Static typing and inference

Reject type errors before execution. Infer local bindings. Require explicit types on function signatures.

**v0.2:** a dedicated pass in `crates/sarfarc/src/types.rs` types every expression before `check` or `run` will execute. Locals are inferred. Function signatures stay explicit. Rules are in `docs/types.md`. This is not a general inference engine, and a failed check does not run the program.

**v0.56:** trait objects. `dyn Shape` is a type, usable wherever one is: a local, a parameter, a result, a field, an array element or map value, `Option[dyn Shape]`, a tuple, a constant; `dyn A + B` names several traits, in any order, and converts to `dyn A`. A value converts to it where it is expected, and only there, when its type implements the traits (`SFR-E0008` otherwise, with the `impl` as the fix); `&Circle` converts to `&dyn Shape`, but `&mut Circle` does not convert to `&mut dyn Shape`, and a container of `Circle` does not convert to one of `dyn Shape`. `xs := [Circle(r: 1), Square(side: 2)]` stays `SFR-E0008`, now with the fix `xs: [dyn Shape] := [...]`, and `x: &Shape` stays `SFR-E0039`, with `&dyn Shape` in the fix. A call runs the method of the value's own type, found when the program runs, defaults and overrides included; only the traits' methods can be called (`SFR-E0040`). A `dyn` owns its value and moves like any value that is not copied; `&dyn` and `&mut dyn` borrow with the existing rules, and no reference is stored. A trait can follow `dyn` only when every method takes `self` first and mentions `Self` nowhere else (`SFR-E0079`, naming the method, with a bound as the fix), and a name after `dyn` that is not a trait is `SFR-E0053`. There is no downcasting: `match` on a `dyn` is `SFR-E0080`, with an enum as the fix. `echo` prints the concrete value; `==`, ordering, and map keys or set values are `SFR-E0008`. A `dyn` satisfies a bound on its traits, and generic code compares dyn values by their concrete values. In the interpreter a `dyn` is the value itself, which already knows its type, and a call on one is the only lookup at run time. `dyn` is a keyword only at the start of a type, so a name `dyn` still works. The formatter keeps `dyn` types as written; hover shows them, definition on the trait's name after `dyn` goes to the trait, and completion after a `dyn` value offers its traits' methods. Downcasting, `&mut` conversion, conversion of containers, `==` through a trait, and traits with associated or generic functions as objects remain. New ids `SFR-E0079` and `SFR-E0080`.

**v0.51:** loops over `&mut m`, `for key, value in &mut m`, which change a map's values in place, in key order. `value` is a `&mut` loan of the entry's value, with every right of the `v` in `for v in &mut xs` (v0.5): assignment, field and element writes, lending on as `&mut value`, `&mut` methods, and nested `&mut` loops, so a map of arrays, structs, sets, or maps is updated where it lives. `key` is a read-only copy (`SFR-E0012`), and the map is hidden from the body (`SFR-E0035`), so no entry is added or removed while the loop runs and every loan stays on a live entry. One name over `&mut m` would lend only keys, and giving it the values would make one form mean two things, so `for key in &mut m` stays `SFR-E0011`, with `for key, value in &mut m` as the fix; a tuple pattern for the value stays `SFR-E0043`, as over `&mut xs`; and `for x in &mut s` over a set stays `SFR-E0011`, now with the reason (order) and the fix (build a new set). In the interpreter a loan's path may end in a map key, and the loop takes the keys once at the start, charged to the step limit (v0.40) like a copy. Adding or removing entries during a loop, and `&mut` loops over sets, remain. No new ids.

**v0.45:** closures with inferred signatures. A closure may leave out its parameter types and its result type, `map(&xs, fn(x) { x * 2 })`, `opt.map(fn(n) { n + 1 })`, `sort_by(&mut people, fn(a, b) { a.age < b.age })`, wherever a function type is expected: an argument (of a generic function too, whose type parameters come from the other arguments first, with closures that need an unknown one waiting for the rest), a `:=` with a declared type, an assignment, a `return`, a struct field, or an element of a typed array or map. Written and left-out types may be mixed, and a written one must match. A left-out result type is the expected one, or else the type of the body's value and its `return`s. A parameter type nothing gives is the new `SFR-E0069`; a closure with the wrong number of parameters is `SFR-E0009`. Ownership is unchanged: an inferred borrow parameter follows every rule of a written one. The formatter prints closures as written, and hover shows the inferred types. Generic closures, inference from a later use, and closures that change their captures remain. New id `SFR-E0069`.

**v0.42:** or-patterns, range patterns, and `@` bindings in `match`, at the top of an arm, inside fields, and inside the tuple patterns of v0.37, as in `(n @ 1..=9, "a" | "b")`. `a | b | c` matches when one alternative does, tried left to right; every alternative must bind the same names at the same types (`SFR-E0065`), and a guard applies to the whole. Range patterns match `int`s with the bounds of `for` loops, `1..=9` and `0..10`, or with one end open, `..0`, `..=0`, `10..`; a range that matches nothing or is not on an `int` is `SFR-E0043`. `name @ pattern` binds an owned copy of the whole matched value beside its parts, so ownership needs no new rule, and `match (a, b)` still reads `a` and `b`. The row-based exhaustiveness check of v0.37 takes an or-pattern as one row per alternative, so `(true, _) | (_, true)` and `(false, false)` cover a `(bool, bool)`; ranges never cover every `int`, and a literal or range alternative that earlier patterns of a `match` on an `int`, `string`, or `bool` already match is `SFR-E0043`. `for (a, b) in ...` and `(a, b) := ...` still take only names, `_`, and tuple patterns, so an or-pattern, `@`, or range there is `SFR-E0043`. Constants in patterns, ranges of other types, and parentheses that group alternatives remain. New id `SFR-E0065`.

**v0.41:** default field values, `port: int := 8080`, which a struct literal may leave out (constant expressions by the rule for a `const` value, so they may name constants; checked once, a fresh copy per use), and update literals, `Settings(debug: true, ..base)`, which take the fields not written from a moved base. Defaults for enum variant fields and computed (non-constant) defaults remain.

**v0.38:** `Set[T]` of `int` or `string` values, kept in order: `{1, 2}` literals (`{}` where a `Set` is expected), `insert` / `remove` / `has` / `len` / `values`, `union` / `intersection` / `difference` with a borrowed other set, and `for x in &s`. A set literal of constant values may be a `const`. Sets of other types and in-place set operations remain.

**v0.37:** tuple patterns. `for (a, b) in xs` and `for i, (a, b) in &xs` take each element apart (in a borrowed loop the names are copies), `(a, (b, _)) := t` nests, and `match` takes a tuple, or a borrow of one, with arms like `(0, y)`, name arms, and guards; `match (a, b)` reads `a` and `b`, so they stay usable. `(a, b)` and `_` also work after `field:`, and `_` matches anything without binding. Constant tuples are taken apart like any other. Exhaustiveness now checks arms together across several fields, for tuples and enum variants alike, and `SFR-E0044` names one missing value, such as `(false, _)`. No new ids. Struct and variant patterns in `for` and `:=`, constants and ranges in patterns, or-patterns, and `@` bindings remain.

**v0.36:** top-level constants, `const NAME := value` and `const NAME: type := value`, in any file of the program. A constant's value is a constant expression (literals, other constants, operators, interpolation, and array, tuple, map, struct, and variant literals built from them), computed once before `main` or a test starts and copied fresh at every use, so a constant never moves and never changes. A value that is not a constant expression, or a cycle between constants, is `SFR-E0062`. Calls in constants and constants folded at compile time in a native build remain. New id `SFR-E0062`.

**v0.35:** combinator methods on `Option` (`map`, `and_then`, `filter`, `ok_or`, `unwrap_or_else`, `expect`) and `Result` (`map`, `map_err`, `and_then`, `unwrap_or_else`, `expect`), written in SARFAR in the prelude, and the built-in `panic(message)`, which stops the program with `SFR-E0061` and has the type its place expects. A stop inside the prelude is reported at the program's call. New id `SFR-E0061`.

**v0.33:** loops over maps, `for key in &m` and `for key, value in &m`; the prelude's `count`, `position`, and stable `sort_by`; and, in the interpreter, reading `xs[i]` or `p.f` from a variable now copies only that element instead of the whole value. Looping over `&mut m` arrived in v0.51.

**v0.32:** tuples: `(int, string)` types, `(1, "a")` values, `t.0` reads, writes, and borrows, and `(a, b) := t` to take one apart. Tuples move like structs. Tuple patterns in `match` and `for` remain.

**v0.12:** structs. `struct Point { x: int, y: int }`, named-field literals `Point(x: 1, y: 2)`, field reads `p.x`, and field writes through any place (`shape.corners[0].y = 1`). Structs move like arrays, and a field loan is a loan of the whole value, so the borrow rules carry over unchanged. New ids `SFR-E0039` to `SFR-E0042`. Methods and generics remain.

**v0.13:** enums with named-field variants (`Shape.Circle(r: 2)`, `Shape.Empty`) and an exhaustive `match` statement that binds variant fields. Recursive enums are allowed when some variant can be built without recursion. New ids `SFR-E0043` (invalid arm) and `SFR-E0044` (non-exhaustive). Methods and generics remain. `match` became an expression in v0.22.

**v0.23:** traits. `trait Name { method(self: &Self) -> T }` declares signatures, `impl Trait for Type` implements them for a struct or enum (generic ones and the prelude's `Option` and `Result` included), and a function bounds a type parameter, `show[T: Name](x: &T)`, or several, `[T: A + B]`. The impl is checked for missing, extra, and mismatched methods, and a call checks that its type arguments implement the bounds. Dispatch is static: a call on a known type is the plain `Type.method` call of v0.14, and each function with bounds is copied per list of type arguments before the program runs, so no lookup happens at run time. Ownership and borrowing need no new rules, and references stay second-class. New ids `SFR-E0053` to `SFR-E0058`. Default methods, associated functions and generic methods in traits, bounds on structs and enums, and traits for built-in types remain; trait objects arrived in v0.56.

**v0.29:** default methods in traits, checked once and copied per type that uses them, so dispatch stays static; and trait impls for `int`, `float`, `string`, and `bool`, which then satisfy bounds. Associated functions in traits, generic traits, and traits for arrays and maps remain; trait objects arrived in v0.56.

**v0.22:** `if` / `else` and `match` as expressions. `x := if c { a } else { b }` and `return match s { Circle(r) { 3 * r * r } ... }` give a value. Branches are blocks whose last expression is the value, with statements allowed before it, all of one type. Exhaustiveness and arm rules are the statement's (`SFR-E0043`, `SFR-E0044`). A branch may `return` or use `?`; `break` and `continue` may not leave the expression (`SFR-E0038`). Ownership treats each branch as a block, so a value moved out of a branch is moved afterwards. New id `SFR-E0052` for a missing `else` or a branch without a value. Pattern guards, nested patterns, and matching on `int`, `string`, or `bool` remain.

**v0.30:** `decimal`, an exact base-10 number for money: literals `19.99d`, exact `+ - * %` that keep their places, `/` rounded to 18 places, checked overflow and division by zero, `to_decimal`, `round_to`, `parse_decimal`, and `abs` / `min` / `max` / `sort`. It never mixes with `int` or `float`. Arbitrary precision and a money type with currencies remain.

**v0.46:** `money`, an exact amount in one currency from a fixed table written from ISO 4217 (33 currencies, from `JPY` with 0 places to `KWD`, `BHD`, and `TND` with 3; not live ISO data). `money(amount, code)` never rounds: an unknown code or an amount finer than the minor unit stops the program with `SFR-E0071`, and `parse_money` reads `USD 19.99` text into a `Result`. `+` and `-` within one currency, `*` by an `int` (exact) or a `decimal` (half to even), comparison, `abs`, `min`, `max`, and `sort`; two currencies meeting is `SFR-E0070` at run time. `split(m, n)` and `allocate(m, ratios)` (largest remainder) give parts that always add up to the whole, negative amounts included; `convert(m, to, rate)` takes the rate from the program. `amount`, `currency`, printing as `USD 5.00`, copy semantics, and trait impls like `int`. Money literals, money in constants, exchange-rate data, and a currency table that can grow without a release remain. New ids `SFR-E0070` and `SFR-E0071`.

**v0.26:** `float`, a 64-bit binary floating-point number that is always finite: literals `1.5`, `2e10`; arithmetic and comparison on two floats, never mixed with `int` (`to_float`, `to_int`); and `floor`, `ceil`, `round`, `sqrt`, `parse_float`, `to_fixed`, with `abs`, `min`, `max`, `pow`, and `sort` working on floats too. Division by zero, overflow to infinity, and NaN are runtime errors, so `==` and `<` are total. An exact decimal type for money stays on the enterprise track.

**v0.31:** nested patterns after `field:`: literals, variants (including unit variants by name), and struct patterns, to any depth, with exhaustiveness that looks inside them. Or-patterns, `@` bindings, and positional fields remain.

**v0.27:** `match` on `int`, `string`, and `bool` values with literal arms (`0`, `-1`, `"quit"`, `true`) and name arms that bind the value, and `if` guards on any arm, including enum arms. Guarded arms do not count toward exhaustiveness, guards only read, and unreachable or duplicate arms are `SFR-E0043`. Nested patterns, or-patterns, and ranges remain.

**v0.17:** a prelude with `Option[T]` and `Result[T, E]`, the `?` operator (propagate, or stop `main` with `SFR-E0050`), `parse_int`, and `find`. `&self` methods accept temporaries. New ids `SFR-E0049` and `SFR-E0050`.

**v0.16:** generic functions, structs, and enums (`first[T]`, `Pair[A, B]`, `Option[T]`) with inferred type arguments, methods on generic types, and no bounds yet (bounds arrived in v0.23). A type argument may not be a borrow, which keeps references second-class. New id `SFR-E0048`.

**v0.14:** `impl` blocks with methods (`self: T`, `&T`, `&mut T`) and associated functions. A method call is rewritten into a plain call after type checking, so ownership and borrowing need no new rules. New id `SFR-E0045`. Methods on built-in types remain; generics arrived in v0.16, traits in v0.23, and methods as values in v0.50.

### 7. Memory safety

Ownership, borrowing, and regions, without a mandatory garbage collector.

**v0.3:** moves for `string` and `[T]`, copies for `int` and `bool`, and `clone(expr)`. The checker is `crates/sarfarc/src/ownership.rs`, after types and before the interpreter. Borrows and regions are not in this increment. See `memory-safety.md`.

**v0.4:** second-class borrows. `&x` / `&mut x` at a call argument or a `for` source, and `&T` / `&mut T` as parameter types only, so no loan outlives its call or loop and no lifetime annotations are needed. The same pass checks exclusivity of `&mut` within a call and freezes an array borrowed by a `for` loop (`SFR-E0031` to `SFR-E0035`). Reading a `string` or array element no longer moves it. Stored references, `for v in &mut xs`, borrowing an element (`&xs[i]`), and regions are the remaining work in this phase.

**v0.5:** element borrows (`&xs[i]`, `&mut grid[r][c]`), checked as a loan of the whole array and bounds-checked when made, and `for v in &mut xs`, which writes elements in place and hides `xs` from the body. Stored and returned references and regions remain.

**v0.6:** returned borrows. A function may return `&T` / `&mut T` rooted in a borrowed parameter (`SFR-E0036` otherwise). The caller reads the result or passes it straight on; it cannot be stored, so no lifetime syntax is needed. Storing references in locals and data structures, and regions, remain.

**v0.7:** borrow locals. `r := &xs`, `r := &mut xs[i]`, and `r := f(&xs)` keep a loan until the end of the declaring block (lexical lifetimes); bare `{ ... }` blocks end loans early. The owner is frozen while the loan lives. References inside data structures, non-lexical lifetimes, and regions remain.

**v0.12:** places include struct fields, so `&p.x`, `&mut shape.corners[0]`, and `push(&mut p.items, v)` are loans of the whole struct. References still cannot be stored in a struct field (`SFR-E0031`).

**v0.11:** `while`, `break`, and `continue`. `break`/`continue` close every block they leave, so loans and scopes end exactly as on normal exit. New id `SFR-E0038` for either one outside a loop.

**v0.10:** the first standard library built-ins beyond `len`: `push(&mut xs, v)`, `pop(&mut xs)`, `contains(xs, v)`, `slice(x, start, end)`. Mutating built-ins take `&mut`, so the borrow checker covers them with no special cases. New runtime error `SFR-E0037` (pop from an empty array).

**v0.9:** loans end at their last use. A borrow local's loan is released after the last statement of its block that uses it or a borrow derived from it, so `r := &mut xs[0]; r = 5; xs[1] = 7` is accepted. References inside data structures and regions remain.

**v0.8:** two usability gaps from v0.1: nested index assignment (`grid[r][c] = v`, also through `&mut`), and the first built-in, `len(x)`, the start of roadmap phase 10.

### 8. Native code generation

Lower a checked IR through LLVM to a native executable. `sarfar build` is the command reserved for this.

**v0.1:** not started. `sarfar build` exits 2 and says so. The interpreter is not a compiler backend and does not transpile to Rust.

### 9. Optimization passes

Run only after there is an IR to optimize, and measure them. No pass lands on a claim.

**v0.1:** not started.

### 10. Standard library

Core operations that are not syntax: collections beyond arrays, strings, I/O behind capabilities, and formatting.

**v0.1:** not started. `echo` is a statement, not a library function.

**v0.34:** more string built-ins: `lines`, `words`, `pad_start`, `pad_end`, `repeated`, `last_find`, `strip_prefix`, `strip_suffix`, `char_code`, `from_char_code`, `is_digit`, `is_alpha`, and `is_space`. Bad arguments are `SFR-E0047`. Formatting numbers into templates and regular expressions remain.

**v0.15:** a string and number library: `split`, `join`, `trim`, `chars`, `upper`, `lower`, `starts_with`, `ends_with`, `replace`, `to_string`, substring `contains`, `abs`, `min`, `max`, checked `pow`, and in-place `sort` and `reverse`. `+` joins strings. New runtime id `SFR-E0047`. Functions that can fail without a crash (`parse_int`, `find`) wait for `Option` and `Result`, which need generics.

**v0.19:** `Map[K, V]` with `int` or `string` keys, `{k: v}` literals, and `insert` / `remove` / `get` / `has` / `len` / `keys` / `values`, kept in key order for deterministic output.

**v0.18:** input and output: `args()`, `read_line()`, `print(x)`, `read_file(path)`, and `write_file(path, text)`, with output streamed as the program runs.

### 11. Concurrency and capability security

Structured concurrency, and permissions such as `@allow(read: "data/")` enforced by the language and, later, by an OS sandbox.

**v0.1:** not started. See `security.md`.

**v0.52:** capabilities declared in source. `@allow(read)`, `@allow(read: "data/")`, `@allow(write)`, and `@allow(write: "out/")` are top-level items, one capability each, that grant nothing: the person who runs the program still grants access. They are opt-in, so a program none of whose files declares anything is checked and run as before; a later version may require them. Once a program declares, the checker requires a declaration in the same file for every call of `read_file` or `write_file`, reachable or not, and the file you run must cover each imported file's declaration, so a library states what it needs and the file you run states everything the program may touch; unused and redundant declarations, and directories that are empty, absolute, or use `..`, are `SFR-E0075`. Before the program or any test starts, `sarfar run`, `sarfar test`, and the MCP run and test tools compare the declarations of the file you run with the grant: each one not covered is `SFR-E0076` with the exact grant, the CLI's flag or, under `sarfar mcp`, the tool argument (as v0.47's refusals), and nothing runs. A wider grant is narrowed to the declared directories, resolved against the program's directory, and a kind not declared gets nothing. `sarfar check --output json` and `sarfar_check` list the declarations under `capabilities` (left out when there are none), `sarfar check` prints them with their flags, and the language server hovers and completes them. Network and process capabilities, which wait for network and process access, requiring declarations, reachability-based checking, and an OS sandbox remain. New ids `SFR-E0075` and `SFR-E0076`.

**v0.18:** the first capability. File access is denied unless `sarfar run` grants it with `--allow-read[=DIR]` or `--allow-write[=DIR]`, after resolving `..` and symbolic links. Denials are `Result.Err` values. Network access and an OS sandbox remain; declarations in source arrived in v0.52.

### 12. Benchmarking

A reproducible suite against optimized Rust. Publish a result only after the suite has actually run.

**v0.1:** not started. This repository contained no performance numbers until v0.49.

**v0.49:** the first suite. Eight programs in `bench/` exercise integer loops, recursion, arrays and sorting, strings, maps and sets, `match` over enums, closures with `map`, `filter`, and `fold`, and `decimal` and `money`; each takes its size as an argument, prints a checksum recorded in `bench/suite.json`, and has an idiomatic Rust counterpart in `bench/rust/` that prints the same one, built with `rustc -C opt-level=3`. The runner, `sarfar-bench` (`crates/sarfar-bench`), is a separate tool, not a `sarfar` subcommand: it builds the release `sarfar` binary and the Rust programs, checks every checksum at two sizes before timing anything and every timed run again, refuses to report a timing for a wrong or failed run, and writes the median, minimum, and maximum wall time of each program, with the machine, its load average, the commit, and the toolchains, to `bench/results/<date>-<commit>.json` and a markdown table. `benchmarks.md` publishes the first results, of the v0.46.0 interpreter (commit `35413bc`), from one shared VPS: the tree-walking interpreter prototype against native code, not a native SARFAR build, which does not exist yet. `cargo test` runs each program at a tiny size, never the timed suite. A native SARFAR build to measure, more and larger programs, memory use, compile time, and dedicated machines remain.

### 13. Package manager

**v0.20:** the first step: `import "file.sfr"` builds one program from several files, each loaded once, with errors reported against the file they are in. Packages and lockfiles remain; namespaces and visibility arrived in v0.53.

**v0.53:** namespaced imports and `pub`. `import "geo/shapes.sfr" as shapes` reaches that file's items as `shapes.area(c)`, `shapes.Circle(r: 2)`, `shapes.Shape.Square(side: 1)`, and `shapes.PI`, and its types as `shapes.Circle` in signatures, annotations, bounds, and `impl` headers. A file only ever imported with an alias keeps its own namespace, so two libraries and the program may each declare `area`; inside it a bare name means its own item first. Only `pub` functions, structs, enums, traits, and constants can be used through an alias (`SFR-E0077`); a `pub` type brings its fields, variants, and methods, and a plain `import` keeps its v0.20 meaning and ignores `pub`. An alias that clashes with a name its file sees, with a local of that file, or with another alias, or one used as a value, is `SFR-E0078`. Methods and trait impls stay global, with v0.20's coherence rule. Names are resolved when the files are loaded, so the type checker, the ownership checker, and the interpreter need no new rules; printed values keep their declared names. Go to definition, hover, completion after `shapes.` (the `pub` items only), references, and rename work through aliases, including renaming the alias itself, and `sarfar_check` reports the new ids under the same `root` rule. Re-exports, importing single names (`import ... { area }`), private fields and methods, packages, and lockfiles remain. New ids `SFR-E0077` and `SFR-E0078`.

Packages, lockfiles, and checksums. `sarfar test` runs a program's tests, which is separate from `cargo test` on this compiler.

**v0.1:** not started. `sarfar test` exits 2 and says so.

**v0.24:** `test "name" { ... }` blocks, the `assert` and `assert_eq` built-ins, and `sarfar test <file>`, which checks the program without requiring `main` and runs each test in a fresh interpreter, in the main file and every file it imports, with `--filter`, the file permissions of `run`, and a JSON report. New id `SFR-E0059`. Running a whole package's tests, fixtures, and benchmarks remain.

**v0.40:** `sarfar test <dir>` runs every test file under a directory and reports them together, `--list` names the tests without running them, `--skip TEXT` leaves tests out, and a step limit (`--timeout-steps N`, 50,000,000 by default, counted per test after the constants, with copies and built-in results counted by size) fails a test that never ends with the new id `SFR-E0064` instead of hanging. Unreadable files and directories are reported rather than skipped, and only regular files are read. Packages, fixtures, parallel runs, and benchmarks remain.

### 14. 1.0

The language is stable when the phases above have a native compiler, a memory model, a capability story, a standard library, a package manager, and a benchmark suite that has been run. v0.1 is not that language.

## Enterprise track

These are libraries and tools on top of the language, not secret compiler features.

| Piece | v0.1 |
| --- | --- |
| Exact decimal / money types | v0.30: `decimal`, exact base 10 with up to 18 places, checked. v0.46: `money` with a fixed ISO 4217 currency table, exact allocation, and half-even rounding; exchange-rate data remains |
| Database access | Not started |
| HTTP | Not started |
| Authentication | Not started |
| SARFAR Enterprise framework | Not started |
| An ERP example built on that framework | Not started |

## AI-native track

Specified in `ai-native.md`. v0.1 ships the pieces an agent can already use: a formal grammar, stable diagnostic ids, JSON diagnostics, and a canonical formatter. The rest of that document is design, not code.

**v0.44:** `sarfar mcp`, a Model Context Protocol server over stdio (`mcp.md`). It speaks the current revision, 2026-07-28, where each request carries its version in `_meta`, and the `initialize` handshake of 2024-11-05 to 2025-11-25. Five tools take source as text: `sarfar_check`, `sarfar_run`, `sarfar_test`, `sarfar_fmt`, and `sarfar_explain`, with input and output schemas and the same JSON as the CLI. Runs get no input, file access only through `allow_read` / `allow_write` (the `--allow-read[=DIR]` model), imports only under `root`, output cut at 64 KiB, and a step limit, 10,000,000 by default, through `RunOptions::max_steps` and the runtime id `SFR-E0064`: the test step limit of v0.40, which also charges the size of what is copied. `sarfar run` stays unlimited. Also fixed: imports of a file named without a directory (`sarfar run main.sfr`) were not confined to its directory. Resources, prompts, progress notifications, cancelling a running call, and a tool for dependencies remain; tools for symbols and types arrived in v0.57.

| Piece | v0.1 |
| --- | --- |
| SARFAR Agent Protocol (inspect, symbols, types, deps, analysis, tests, compile, profile, security, tool schemas) | Partly: JSON diagnostics, `fmt`, and, since v0.44, MCP tools with schemas for analysis, running, tests, formatting, and diagnostic lookup; since v0.57, for symbols, types, definitions, and references. Inspect, deps, compile, profile, and security not started |
| LSP and MCP integration | v0.21: `sarfar lsp` with diagnostics, formatting, and hover; v0.39: go to definition, completion, and document symbols; v0.43: find references and rename (see `editors.md`); v0.47: unsaved imports read from the editor, lone `\r` line ends, and workspaces behind symbolic links; v0.55: Windows paths and `file:///C:/` URIs; v0.57: signatures in the outline, workspace symbols, signature help, and completion in a call opened on an earlier line. v0.44: `sarfar mcp`, an MCP server over stdio with check, run, test, fmt, and explain tools (see `mcp.md`); v0.57: symbols, type at a position, definition, and references tools |
| Fast agent loop, incremental compilation, artifact cache, selective tests, deterministic native builds | Not started |
| Agent security: sandbox, filesystem and network permissions, resource limits, timeouts, secret isolation, dependency verification, audit log, human approval for dangerous actions | Partly: the recursion cap, file grants (v0.18), a step limit for each test of `sarfar test` (v0.40), for `sarfar mcp` (v0.44) a step limit, no input, and imports and files only where the call grants them, and file access declared in source with `@allow(...)`, checked against the code and the grant (v0.52). No network permissions, OS sandbox, memory limit, timeout, secret isolation, audit log, or approvals |
| SARFAR AI framework (models, tools, MCP, workflows, memory, RAG, human-in-the-loop), kept out of the compiler | Not started |
| Enterprise AI libraries for ERP, CRM, and accounting | Not started |
| Agent-productivity benchmark versus Rust, Go, Python, TypeScript, Java, and C# | Method only. No results |

**v0.39:** editor navigation in `sarfar lsp`: go to definition (`textDocument/definition`) for functions, types, traits, constants, variants, fields (also in assignments and `match` patterns), methods (default trait methods, built-in types' trait methods, and through a bound), locals (also the names tuple patterns bind), and parameters, following scopes and shadowing, into imported files; completion (`textDocument/completion`) of the names in scope, constants with their types, built-ins, and keywords, and after `.` of fields, methods (also of maps and sets), variants, and associated functions; and nested document symbols (`textDocument/documentSymbol`), constants included. Positions are UTF-16, as LSP requires, with `\n` or `\r\n` line ends; a request without a usable position gets `null`, and a declaration's own name is its definition. The library calls are `sarfarc::definition_at`, `completions_at`, and `document_symbols`. Going into the prelude remains; rename and find references arrived in v0.43, workspace symbols and signature help in v0.57. No new ids.

**v0.43:** find references (`textDocument/references`) and rename (`textDocument/rename`, with `textDocument/prepareRename`) in `sarfar lsp`. References are exactly the places whose definition is the declaration, by v0.39's resolution: functions, types, traits, constants, variants, fields and methods per type (also through a bound), locals, and parameters, following shadowing, in interpolations but never in comments or string text. Searched: the open file and everything it imports, and for anything but a local, the programs of the other open files that contain the declaring file, so open importers are covered; open files are read from the editor's text. A name bound in every alternative of an or-pattern (v0.42) is one local, with its bindings in each alternative as references. Rename keeps `Circle(r)` patterns right (`Circle(radius: r)` or `Circle(r: radius)`, in every alternative that binds the local), renames a trait's method in every impl, and is refused with a reason for a name that is not a name, a keyword, `self`, a built-in, a prelude item, a name declared twice in one scope or namespace, a use whose meaning would change, or a new type error. The library calls are `sarfarc::references_at`, `prepare_rename_at`, and `rename_at`. Searching files that are neither open nor imported, and going into the prelude, remain; workspace symbols and signature help arrived in v0.57. No new ids.

**v0.57:** symbols for editors and agents. One symbols API in `sarfarc` (`file_symbols`, `file_symbols_open`, `file_symbols_with`, `workspace_symbols`) serves both servers: a file's top-level items and their members, each with its kind, its signature as SARFAR writes it (`norm(self: &Point) -> int`, `x: int`, `const LIMIT: int` with the checker's type when none is written), and the spans of the declaration and of its name; an import alias is a module symbol listing the `pub` items it reaches. `sarfar lsp` shows the signatures in the outline and adds `workspace/symbol`, which ranks exact, prefix, substring, container, and in-order matches over the open files, the files they import, and every `.sfr` file under the workspace's roots, found as `sarfar test <dir>` finds files and never outside a root, and `textDocument/signatureHelp` after `(` and `,`, for functions, methods (with `self` taken from the value), associated functions, struct and variant literals, the prelude, the built-ins in the form the first argument calls for, map and set methods, and closures in locals, also in a call opened on an earlier line. Completion now closes brackets opened on earlier lines too, so `max(` on one line and `p.` two lines below completes. `sarfar mcp` adds four read-only tools, `sarfar_symbols`, `sarfar_type_at`, `sarfar_definition`, and `sarfar_references`, with 1-based positions in Unicode scalars as in diagnostics, a `files` argument for unsaved texts under `root`, paths shown relative to `root`, and the `root` rule for every file read. Going into the prelude, doc comments (the grammar has none), an index for workspace symbols (files are read again for each search), and a dependencies tool remain.
