# Editor support (v0.21, navigation since v0.39, references and rename since v0.43, open imports since v0.47, symbols and signature help since v0.57, packages since v0.59, import lists since v0.60)

`sarfar lsp` is a [Language Server Protocol](https://microsoft.github.io/language-server-protocol/) server. It reads and writes LSP messages on stdin and stdout. Any editor with an LSP client can use it.

What it does:

| Feature | LSP method |
| --- | --- |
| Errors as you type, with their `SFR-E....` code and the suggested fix | `textDocument/publishDiagnostics` |
| Errors inside imported files, shown in those files | `textDocument/publishDiagnostics` |
| Format document (the same output as `sarfar fmt`) | `textDocument/formatting` |
| The type of the expression under the cursor, of a name a pattern binds, such as `age` in `for (name, age) in &people`, of a loop's names, such as `&mut decimal` for `price` and `string` for `name` in `for name, price in &mut prices` (v0.51), or of a closure parameter, including types a closure leaves out (v0.45). On a closure's `fn`, its parameter list, or its braces, the closure's own type, also when it spans several lines (v0.47). Of a method named as a value, `Point.norm`, its own function type, `fn(&Point) -> int` (v0.50). A trait object shows as written, `dyn Shape` or `&dyn Shape` (v0.56), and a value converted to one shows its own type where it is written | `textDocument/hover` |
| What an `@allow(...)` declaration lets the file do, and the flag a run needs for it (v0.52; `@allow(env...)` since v0.67) | `textDocument/hover` |
| Go to the declaration of the name under the cursor, also in an imported file (v0.39) | `textDocument/definition` |
| Complete names, and fields and methods after `.` (v0.39), also in a call opened on an earlier line (v0.57) | `textDocument/completion` |
| An outline of the file: types with their fields, variants, and methods, functions, constants, `main`, and tests (v0.39); each with its signature, and import aliases with the items they reach (v0.57) | `textDocument/documentSymbol` |
| Search the symbols of the open files, the files they import, and every `.sfr` file under the workspace's roots (v0.57) | `workspace/symbol` |
| The signature of the call being written and the parameter its argument is for, after `(` and `,` (v0.57) | `textDocument/signatureHelp` |
| Find every use of the name under the cursor, across the program's files (v0.43) | `textDocument/references` |
| Rename the name under the cursor everywhere it is used, or say why it cannot be renamed (v0.43) | `textDocument/rename`, `textDocument/prepareRename` |

The server syncs whole documents and checks the open file on every change. Positions are exchanged in UTF-16 units, as LSP requires, and lines may end in `\n`, `\r\n`, or (since v0.47) a lone `\r`, mixed in one file or not, as LSP and the lexer allow. A request about a document that is not open, or without a usable position, gets `null`.

**Open files are what imports read (v0.47).** An imported file that is open in the editor is read from the editor's text, saved or not, and even when it was never saved: `import "util.sfr"` of a new, unsaved `util.sfr` works in the editor, for diagnostics, hover, definition, completion, references, and rename. Other imported files are read from disk. The directory rule is the same as for `sarfar run`: an import, open or not, must stay inside the directory of the file being checked. Opening, changing, or closing a file checks again every open file whose program read it, or whose imports failed, so an error goes away as soon as the file it needs is open. An open file shows the diagnostics of its own check; an imported file that is not open shows the errors the files importing it find in it. `sarfar run`, `check`, and `test` read the disk only, and so does `sarfar mcp`, which has no editor.

A file that declares `test` blocks and no `main` is a test file (v0.47): the server, like `sarfar check`, does not report `SFR-E0013` for it.

**Packages (v0.59).** In a file inside a package, a directory with a `sarfar.toml` at or above it, imports are read as `sarfar check` reads them (`packages.md`): `import "geo:shapes.sfr" as shapes` reads the dependency `geo` that the manifest declares, so go to definition opens the dependency's file, hover shows its types (`shapes.Disk`), completion after `shapes.` lists its `pub` items, and references and rename reach its file, as for any imported file. Imports stay inside the package's root, and a dependency's inside its own. An unknown dependency, or a manifest problem, shows as you type (`SFR-E0084`, `SFR-E0083`); a file that failed that way is checked again when another file opens or changes. The server never reads or writes `sarfar.lock`. It reads the manifest again on each check, so an edit to `sarfar.toml` counts at the next change to an open file.

**Library files (v0.54).** A file with no `main` that declares a function, struct, enum, trait, `impl` block, or constant is a library, which another file imports, so the server does not report `SFR-E0013` for it either; it checks the file as before and shows its other diagnostics. The rule looks only at the file itself, not at which files import it, so a library is quiet before anything imports it. What it imports does not count, and neither do `import` lines, `@allow` declarations, or comments: an empty file, or one with only those, still shows `SFR-E0013`, which says how to start a program. `sarfar run` and `sarfar_run` always report `SFR-E0013` for a file with no `main`. Since v0.64 `sarfar check` and `sarfar_check` accept a library too, but by a narrower rule: the file must have a `pub` item (declared, or re-exported with `pub import`). The editor keeps the wider rule, because a library being written may have no `pub` item yet (see `SFR-E0013` in `diagnostics.md`).

Files are compared by their real path, with symbolic links resolved (v0.47), and answered with the URIs the editor uses: an open file by the URI it was opened with, and an imported file that is not open by its path inside the importing file's directory, spelled as the editor spelled that directory. So a workspace reached through a link (on macOS, `/var` is a link to `/private/var`) gets diagnostics, definitions, references, and edits under the editor's own URIs.

On Windows (v0.55) a `file://` URI names a Windows path: `file:///C:/Users/me/x.sfr`, and VS Code's `file:///c%3A/Users/me/x.sfr`, are `C:\Users\me\x.sfr`, and `file://server/share/x.sfr` is the share `\\server\share\x.sfr`. The URIs the server makes spell a path the same way, `file:///C:/Users/me/geo.sfr`, with every byte that is not a letter, a digit, `-`, `.`, `_`, `~`, or `/` percent-encoded (and the drive's `:` kept), and without the `\\?\` prefix that resolving a path gives on Windows. That prefix stays only on a path whose plain spelling would name something else, such as one with a device name (`CON`, `NUL`) or a name that ends in a dot or a space.

## Navigation (v0.39)

**Go to definition** works on any name in code, not in comments or in the text of a string (an interpolation, `"{name}"`, is code):

- functions, structs, enums, and traits, where they are called, written as types, named in `impl`, used as bounds, or named after `dyn` (v0.56);
- constants (v0.36), where they are used, in `main`, in functions, in interpolations, and in other constants' values;
- variants and fields: in literals (`Shape.Circle(r: 1)`, `Point(x: 1, y: 2)`), after a dot (`p.x`), in the target of an assignment (`line.b.y = 3`), and in `match` patterns, nested ones included (`Some(value: Circle(r))`, `value: None`), also inside tuple arms (`(Circle(r), _)`, v0.37) and the alternatives of or-patterns (`Circle(r: n) | Square(side: n)`, v0.42); since v0.66 also in the arms of a `match` on a struct (`Point(x: 0, y)`, `Point` alone goes to the struct) and in the struct and variant patterns of `for` and `:=` (`for Point(x) in ps`, `Seg(to: Point(x)) := s`), where a field alone goes to the field;
- methods and associated functions: the function in the type's `impl`, a trait's default method when the impl leaves it out, a method of an `impl Trait for int` (or `float`, `string`, `bool`, or, since v0.46, `money`), and for a value whose type is a type parameter, the method in the trait that bounds it, and for a trait object (`s: dyn Shape`, v0.56), the method in the trait that declares it; also where a method is named as a value without a call (v0.50), `Point.norm` or `int.label`, whose type's name goes to the type and whose method's name to the method; Since v0.65 a bound method, `p.norm` without a call, goes to the method too, and hover on `norm` shows the bound value's type (`fn() -> int`), with the method's parameters after `self`; references and rename of the method include it, and those of `p` include its receiver. A variant with fields named as a function (`Shape.Circle`, v0.65) goes to the variant, and hover shows `fn(int) -> Shape`. `SFR-E0091`, a bound method of a receiver that is not a local, shows as you type, as `sarfar check` and `sarfar_check` report it.
- locals, parameters, closure parameters (also those whose type the closure leaves out, v0.45, which completion lists with the type the checker inferred), loop variables (the key and value of `for key, value in &m` and, since v0.51, `&mut m` included), and pattern bindings, including every name a tuple pattern binds in `for (a, b) in xs`, `(a, (b, _)) := t`, and a `match` arm (v0.37), `name @` bindings (v0.42), and the names of struct and variant patterns in `for Point(x, y) in xs` and `Point(x, y) := p` (v0.66), by the scopes at the cursor: a name declared later or in a closed block is skipped, `x := x + 1` reads the earlier `x`, and a local named like a function or a constant hides it for the rest of its block. A name bound in every alternative of an or-pattern (v0.42) goes, from each alternative and from each use, to where the first alternative binds it.

On a declaration's own name (a function, method, type, field, variant, trait, or constant), go to definition stays there, even when another item has the same name.

A declaration in an imported file opens that file. Through an import alias (v0.53), the alias goes to its `import` line, and the name after it (`shapes.area`, `c: shapes.Circle`, `shapes.Shape.Square`, `{shapes.PI}`) to its declaration in the aliased file. A name in an import list (v0.60), the name after its `as`, and every bare use of a listed name go to the item's declaration; through a re-export, `lib.area`, to the file that declares the item. Hover on a name in a list shows the head of the item it imports (`pub area(s: &Shape) -> float` when the list also brings in `Shape`); a use shows its type, as any expression does. Since v0.64 both write an item the file's lists bring in by the name the file uses (`Shape`, or `Disc` after `(Circle as Disc)`), as diagnostics do, not by its file's prefix (`shapes.Shape`); an item the file reaches only through an alias, or does not list, keeps the prefix. The prelude (`Option`, `Result`, their methods, `map`, `filter`, ...) and the built-in functions have no source file, so there is nothing to go to for them.

**Completion** runs as you type and after `.`. For a name it offers the locals and parameters in scope at the cursor, the program's functions, types, traits, and constants (imported files and the prelude included), the built-in functions (`step` and `to_array` since v0.58; `mul`, `div`, `prorate`, `ratio`, `sign`, and `convert_div` since v0.70, when the prelude also gained the enums `Rounding` and `Leftover`, whose variants are offered after `Rounding.` and `Leftover.`; the date built-ins, `date`, `parse_date`, `days_between`, `add_days`, `add_months`, `day_count`, and the others, since v0.73, with the enums `MonthEnd` and `DayCount`, whose variants are offered after `MonthEnd.` and `DayCount.`), and keywords, filtered by what is already typed. After `value.` it offers the fields and methods of the value's type (also `0`, `1`, ... for a tuple, the map methods for a map, the set methods for a set (v0.38), `start`, `end`, and `step`, each an `int`, for a range (v0.58), and the bound traits' methods for a type parameter, and since v0.56 the methods of its traits for a `dyn Trait` value); after `Type.`, its variants, associated functions, and methods, also where a method value is being written as an argument (`map(&points, Point.)`, v0.50), and after `int.` (and `float.`, `string.`, `bool.`, `money.`, and since v0.73 `date.`) the methods of its trait impls. Import aliases (v0.53) are offered as modules, and after `alias.` only the `pub` items of the file it names; the items of a file imported only with an alias are offered by their bare names in that file alone. Inside the list of an import (v0.60), `import "geo/shapes.sfr" (` or `(area, `, it offers the `pub` items of that file, re-exports included, when the list is on the import's first line; elsewhere, the names the file's lists bring in are offered under the names the file uses for them. Since v0.72, after a value that is an array, a string, a number, or `money`, it also offers the built-ins that can be written as its methods, each with the call it stands for (`push(xs: &mut [int], value: int) -> int` after `nums.`); a function declared without `-> type` shows its signature without one. Each item says what it is and shows a signature or a type; a constant shows its type.

**Document symbols** list the open file's declarations: structs with their fields, enums with their variants, traits and `impl` blocks with their methods, functions, constants, `main`, and tests. Since v0.57 each symbol's detail is its signature (see below), and an import with an alias is a module symbol.

**Capability declarations** (v0.52). Hover on `@allow(read: "data/")` says which built-in it lets the file call, which directory it covers, and the flag that grants it (`--allow-read`, or `allow_read` for `sarfar mcp`), and that a wider grant is narrowed to it; on a bare `@allow(read)`, that any grant will do. After `@` at the start of a line completion offers `allow`, and inside `@allow(` it offers `read`, `write`, and (v0.67) `env`, even before the line parses. Hover on `@allow(env: "HOME")` says it lets the file call `env` for that variable, and the flag that grants it (`--allow-env=HOME`, or `allow_env`). The words of a declaration are not names: go to definition, references, and rename skip them, so a function named `read` is not renamed through `@allow(read)`. A call without a declaration, and the other `SFR-E0075` errors, show as you type, as `sarfar check` reports them; whether the run grants a declaration (`SFR-E0076`) is only known when it runs.

**Currencies in types** (v0.75). Hover shows a type with its currency, `money[EUR]`, `[money[EUR]]`, and so do signature help and completion details, since they print declarations as written; a built-in's own forms are shown with plain `money`, which takes any currency. Inside `money[`, completion offers the codes of the currency table that start with what is typed, each with its number of places, and nothing else, since nothing else may stand there; `[` is not a trigger character, so ask for it or type a letter. A code is not a name: go to definition on `EUR` in `money[EUR]` finds nothing, and the references and the rename of a struct called `EUR` leave it alone. `SFR-E0107` is published as `sarfar check` reports it; `SFR-E0108` belongs to a run.

**Typed JSON** (v0.77). `from_json`, `to_json`, and `to_json_numbers` are completed like every built-in, and `to_json` and `to_json_numbers` are offered after the dot of an array, a string, or a number, as `to_string` is (after the dot of a struct, an editor lists the struct's own fields and methods). Hover on a call shows what it gives, `Result[Invoice, string]` for `Invoice.from_json(text)` and for a `from_json(text)` whose place names the type. Signature help shows `from_json(text: string) -> Result[T, string]` and `to_json(value: T) -> string`: `T` is any type that is data. Completion does not offer `from_json` after a type's name, nor `to_json` after a struct value. `SFR-E0114`, `SFR-E0048`, `SFR-E0007`, and `SFR-E0117` for these calls arrive as diagnostics with their fixes, as from `sarfar check`.

**Contracts** (v0.74). Hover on the name of a function, a method, or a struct that has a contract shows its head and its clauses, one per line, after the type when the name is a value there: on a call `plan(9, 3)`, `[int]` and then `plan(total: int, parts: int) -> [int]` with `requires parts > 0` and `ensures len(result) == parts` under it. A method of an `impl` shows the clauses it inherits from its trait first, each marked `// from Payable`. Inside a clause, hover gives types as anywhere else; `result` has the return type (the `T` of a `Result[T, E]`). Go to definition on a parameter in a clause goes to the parameter, on a field in an `invariant` to the field, and on `result` to the word `ensures` of its clause. Completion offers `requires` and `ensures` at the start of a line after a function's header or after another clause, and `invariant` after a struct's last field or another invariant; they are offered nowhere else, since elsewhere they are names. After the word, completion lists `result` and the parameters, or the fields. Renaming a parameter renames it in the clauses, and renaming a field renames it in the struct's invariants. `result` cannot be renamed. Renaming a parameter of a trait method that has clauses is refused, since every `impl` must use the same name (`SFR-E0106`); rename those by hand. A clause that is not allowed is published as `sarfar check` reports it (`SFR-E0106`).

Definition and completion read the program with its imports and run the type checker, so they work in a program with type errors, but every file must parse. A line that ends in a `.` is completed even though it does not parse yet. So is a line that opens a call, an index, an array, or a block and does not close it yet, as in `map(&points, Point.`, `echo(to_string(p.`, or `total := max(1, cou` (v0.54): completion reads a copy of the text in which the cursor's line ends at the cursor with the brackets that close it, `)`, `]`, or `}`, innermost first; brackets in strings, their interpolations, and comments are passed over. Since v0.57 the brackets are read from the start of the file, so a call or an array opened on an earlier line is closed too:

```sfr
    total := max(
        1,
        p.
```

completes the fields and methods of `p`. What is closed is every bracket opened after the last `{` that an earlier line opens and leaves open, which is a block the rest of the file closes; so a closure opened on the cursor's line, `map(xs, fn(x) { x.`, is closed with `})`, as before. The rest of the cursor's line is left out of the copy, and the lines after it are kept, so another line that does not parse still stops completion. Document symbols need only the open file to parse. When it does not, the server answers with nothing rather than a guess. Since v0.64 a file parses when the parser read it whole, even if it reported a mistake in it that is not a syntax error, such as an open range used as a value (`r := 1..`, `SFR-E0082`): the outline and workspace symbols list its declarations, while the diagnostic shows as usual. Only a syntax error (`SFR-E0005`), code nested too deeply (`SFR-E0046`), or a lexer error leaves a file out.

## Symbols and signature help (v0.57)

**Signatures.** Every document symbol, and every symbol `sarfar_symbols` returns under `sarfar mcp`, carries the head of its declaration as SARFAR writes it, without the body:

| Symbol | Signature |
| --- | --- |
| function, method, associated function | `pub largest[T: Area](xs: &[T], fallback: T) -> T`, `norm(self: &Point) -> int`, `origin() -> Point` |
| struct, enum, trait | `pub struct Pair[A, B]`, `enum Mood`, `pub trait Area` |
| field, variant | `x: int`, `Sad(level: int, why: string)`, `Happy` |
| trait method | `area(self: &Self) -> int` |
| `impl` block | `impl Area for Point` |
| constant | `const LIMIT: int`, with the type the checker gave the value when none is written and the program loads |
| `main`, test | `main`, `test "adds"` |
| import alias | `import "geo/shapes.sfr" as shapes` |
| import with a list (v0.60) | `import "geo/shapes.sfr" (area, Circle as Disc)` |

A function is written as SARFAR declares it, `area(s: &Shape) -> float`, without a `fn`: `fn` starts a closure or a function type, never a declaration. A field's default value is not shown.

**Import aliases.** `import "geo/shapes.sfr" as shapes` (v0.53) is a module symbol named `shapes`. When the program loads, it lists the `pub` items the alias reaches, named as the importing file writes them (`shapes.area`, `shapes.Circle`), each with its own members (a struct's fields, an enum's variants). Their signatures name the module's types as diagnostics do, by the alias of the first import that names the file (`pub area(s: &shapes.Shape) -> float`). Those items are declared in another file, and an LSP document symbol cannot point into another document, so the outline shows them at the `import` line; go to definition on `shapes.area` opens the file. **Import lists (v0.60).** An import with a list, `import "geo/shapes.sfr" (area, Circle as Disc)`, is a module symbol too: named by its alias when it has one, otherwise by its path, with the whole line as its signature. When the program loads, its children are the listed items, in the order listed and under the names the file uses (`area`, `Disc`), with the signatures and members their own file gives them, after the items its alias reaches, if any. A plain `import`, and `@allow`, are not symbols. The library calls are `sarfarc::file_symbols` (the file alone), `file_symbols_open` (with the editor's open files), and `file_symbols_with` (with imports read as `sarfar mcp` reads them).

**Workspace symbols** (`workspace/symbol`) search, for each request:

1. every file open in the editor, with the editor's text, saved or not;
2. every `.sfr` file under the workspace's roots: the `workspaceFolders` that `initialize` names, or else its `rootUri`, or else its `rootPath`. Files are found as `sarfar test <dir>` finds them (v0.40): names that start with `.` are left out, links to directories are not followed, and only regular files, or links to them, are read. A link that leads out of the root is left out, so the search stays inside the roots. A file that cannot be read, or is not UTF-8, is skipped, and so is one that does not parse;
3. every file an open file imports, directly or not, by the import rules (inside the importing file's directory), also when it is outside the roots.

Each file is read once, by its resolved path: an open file's text wins over the disk. Without roots, only the open files and their imports are searched. The query matches a symbol, ignoring case, when it is the symbol's name, starts it, or is part of it, in that order of rank; then when it is part of the name with its container (`point.x` finds the field `x` of `Point`); then when its letters appear in the name in order (`pntl` finds `PointList`). An empty query matches every symbol. Symbols are sorted by rank, then by name, file, and position, and at most 1,000 are returned. An `impl` block is not listed, but its functions are, with the type as their container; a field's container is its struct, a variant's its enum, and a trait method's its trait. Each is a `SymbolInformation` whose location is the symbol's name, in UTF-16 columns, under the URI the editor uses for an open file and the root's spelling for the others. Files are read again for every search; there is no index. The library call is `sarfarc::workspace_symbols`.

**Signature help** (`textDocument/signatureHelp`, triggered by `(` and `,`) shows the signature of the call the cursor is in, with the parameter its argument is for. The call is the innermost `(` open at the cursor, read from the start of the file, so a call opened on an earlier line counts; an array inside the call does not hide it, but a block or a closure body inside it does, and so does a keyword before the `(` (`echo(`, a closure's `fn(`). The name before the `(` is resolved as go to definition resolves it, in the program as it is or, while the call is not closed yet, in a copy closed at the cursor (first as it is, then with a placeholder argument, then without the call's arguments). It covers:

- functions, with their type parameters and bounds (`pick[T: Area](a: T, b: T) -> T`), also from imported files and through an import alias (`shapes.area(`);
- methods and associated functions, of the program's types, of the prelude's `Option` and `Result` (`unwrap_or(self: Option[T], fallback: T) -> T`), and through a bound. Called on a value, `p.dist(q)`, a method takes `self` from the value, so the first argument is for its second parameter; called through its type, `Point.dist(&p, &q)`, every argument counts;
- the prelude's functions (`map[T, U](xs: &[T], f: fn(T) -> U) -> [U]`) and the built-ins, in the form the first argument's type calls for when it is known (`len(xs: [int]) -> int` or `len(s: string) -> int`), and the methods of maps and sets with their key, value, or element types (`get(key: string) -> Option[int]`). A built-in with a form for each type of its first argument (`len`, `contains`, `slice`, `abs`, `min`, `max`, `pow`, `to_float`, `to_int`, `split`) has a signature per form since v0.63, as LSP allows: before the first argument's type is known, all of them, `len(s: string) -> int`, `len(xs: [T]) -> int`, and `len(r: range) -> int`, with the first active; once it is, the form of that type is the active signature (`activeSignature`), shown with the argument's types, `len(xs: [int]) -> int`. Since v0.70 `sign` has a form per type too, and `round_to` and `money` have a shorter form and one that ends in a `Rounding`, `round_to(d: decimal, places: int) -> decimal`, `round_to(d: decimal, places: int, r: Rounding) -> decimal`, and `round_to(m: money, places: int, r: Rounding) -> money`: the shorter one is active until the cursor is past its last parameter, then the longer one. `split` of money shows its `Leftover`, `mul`, `div`, `prorate`, and `allocate` show the types their arguments have (`by: int`, `part: money`, `weights: [decimal]`), and `convert` and `convert_div` have one form each, `convert_div(m: money, code: string, rate: decimal, r: Rounding) -> money`. Since v0.71 `div` has a form for money and one for two decimals, `div(a: decimal, b: decimal, places: int, r: Rounding) -> decimal`, active once the first argument is a decimal; `ratio` shows its places and its rounding, `ratio(a: money, b: money, places: int, r: Rounding) -> decimal`; and `to_int` and `to_fixed` have a longer form of a decimal that ends in a `Rounding`, `to_int(d: decimal, r: Rounding) -> int`. Since v0.72 a built-in called as a method, `nums.push(`, shows the built-in's own parameters, `push(xs: &mut [int], value: int) -> int`, with the value before the dot as the first, as a method shows `self`; and a function declared without `-> type` is shown without one, `post(xs: &mut [int], n: int)`, while hover on its call shows `nothing`. The date built-ins of v0.73 have one form each, with named parameters: `date(year: int, month: int, day: int) -> date`, `add_months(d: date, months: int, rule: MonthEnd) -> date`, `day_count(start: date, end: date, convention: DayCount) -> int`; `min` and `max` have a form for `date`. Hover on a date shows `date`. Before v0.63 only the string form was shown until an argument was typed;
- struct and variant literals (`Point(x: int, y: int)`, `Shape.Rect(w: int, h: int)`), whose active parameter is the field being written, since fields are named and may come in any order;
- any other callee of a function type, such as a closure in a local, shown with its parameter types (`f(int, string) -> bool`).

The active parameter is past the last one when the call has more arguments than the callee takes. SARFAR has no doc comments (a `//` comment is not attached to a declaration, see `grammar.md`), so signatures come without documentation. The library calls are `sarfarc::signature_help_at` and `signature_help_at_open`, whose `label` and `parameters` are the active signature's, with every one in `signatures` and its index in `active_signature` (v0.63).

## References and rename (v0.43)

**Find references** lists exactly the places whose definition (as go to definition finds it) is the declaration under the cursor, with the declaration itself when the editor asks for it (`includeDeclaration`). So it covers everything go to definition does: functions, structs, enums, traits, constants, variants, fields, methods (per type: two structs' `x` fields, or two types' `norm` methods, are different symbols; through a bound or on a `dyn` value (v0.56), the trait's method; named as a value, `Point.norm`, since v0.50, which rename edits too), locals, and parameters, following scopes and shadowing; a local that a closure changes (v0.62) is the same symbol inside the closure, so its writes there are references and a rename edits them. Uses in interpolations (`"{name}"`) count; names in comments and in the text of strings never do. A trait's method and the method of an `impl` of that trait are different declarations, as they are for go to definition: a call through a bound, on a `dyn` value, or inside a default method uses the trait's, a call on a value of a known type uses that type's. The uses of a prelude item (`Option`, `Some`, `map`, ...) are listed, never its declaration, which has no file.

In patterns (v0.42), a name bound in every alternative of an or-pattern, `Circle(r: n) | Square(side: n)`, is one local, declared where the first alternative binds it: its references are its bindings in every alternative and its uses. `name @` names are locals like any other. The one place that is a reference without going there is a field alone in a later alternative: in `Circle(r) | Ring(r)`, the `r` of `Ring(r)` goes to `Ring`'s field `r`, and it also binds the local `r` that `Circle(r)` declares, so it is a reference of both.

**Which files are searched:**

1. the open file, and every file it imports, directly or not;
2. unless the symbol is a local or a parameter, the program of each other file open in the editor whose program contains the file that declares the symbol (for a prelude item, the open file): that file and every file it imports. This is how the files that import the open file are found: the server only knows the files the editor has open, so open the file that imports this one to have its uses found and renamed.

Open files are read from the editor's text, saved or not (since v0.47 also when they are imported and were never saved); other files from disk. A file that is neither open nor imported by an open file is not searched, and neither is a program that does not parse.

Import aliases (v0.53) take part like any other name. The references of an item of an aliased file include every `alias.name` that reaches it and its bare uses inside its own file, so renaming `area` from `shapes.area` renames the declaration in `geo/shapes.sfr`, its uses there, and the `area` of every `shapes.area`, and leaves the program's own `area` and another library's alone. An alias is a symbol of its own file: its references are its `import` line and every path that starts with it, and renaming it rewrites those only. A name in an import list (v0.60) is a reference of the item it imports, and so is every bare use of it; so are the names of a re-export, `pub import "inner.sfr" (area)`, and `lib.area` through it. Renaming the item renames `(area)` in every list and the uses that write `area`, and leaves `(area as size)` and the uses of `size` alone; renaming `size` renames that name and its uses in its file only. Such a rename is refused when the new alias would clash (`SFR-E0078`), for example with another alias or an item of that file, and renaming an item is refused when the new name is already taken in its file.

**Rename** changes the declaration and every reference, in every searched file, and leaves comments and the text of strings alone. Where one name plays two parts, both stay right: in a pattern, `Circle(r)` binds a local named like the field, so renaming the field gives `Circle(radius: r)` and renaming the local gives `Circle(r: radius)`, and the same holds for struct patterns, `Point(x) := p` (v0.66); in a literal, `Point(x: x)` renames the field or the value, whichever was asked. Renaming a name an or-pattern binds renames it in every alternative: `Circle(r) | Ring(r) { r }` becomes `Circle(r: size) | Ring(r: size) { size }`. Fields are renamed in struct literals that leave out fields with defaults or take the rest from `..base` (v0.41), and constants in field defaults. Renaming a trait's method also renames that method in every `impl` of the trait (and renaming it in an `impl` renames the trait's and the other impls'), so the impls keep matching the trait.

A rename is refused, with the reason, when:

- the cursor is not on a name in code (a keyword, a comment, the text of a string), or on `self`, a built-in function, or a name declared in the prelude, or on a name the program does not declare (a type parameter, for example);
- the new name is not a name (ASCII letters, digits, and `_`, not starting with a digit), is a keyword, or is `self` or `Self`;
- an open program that would have to be searched does not parse;
- the renamed program would declare a name twice in one scope or namespace, as the type checker reports it (`SFR-E0007`): two items (functions, structs, enums, traits, and constants share one namespace); two fields of one struct; two methods, or a variant and a method, of one type; two locals of one block;
- a use of the old or the new name would then mean a different declaration: a use of the renamed symbol that a declaration of the new name in scope there would capture, a use of an existing name that the renamed symbol would capture, or a call of a built-in that a function or constant of the same name would take over;
- or the renamed program would have a type error it does not have now.

The last three are checked by renaming in memory, reading the renamed program again, and comparing. `textDocument/prepareRename` (offered to clients that support it) answers with the name's range and the name, or with `null` where a rename is refused before a new name is known; a refused `textDocument/rename` is an error response (`RequestFailed`) whose message is the reason. The library calls are `sarfarc::references_at`, `prepare_rename_at`, and `rename_at`. The server uses `check_source_open`, `type_at_open`, `definition_at_open`, `completions_at_open`, and `prepare_rename_at_open` (v0.47), which take the open files as `references_at` does; the calls without `_open` read imports from disk.

Install `sarfar` first, so the editor can find it on `PATH`:

```console
$ cargo install --path crates/sarfar
```

## Neovim (0.10 or later)

```lua
vim.filetype.add({ extension = { sfr = "sarfar" } })
vim.api.nvim_create_autocmd("FileType", {
  pattern = "sarfar",
  callback = function(args)
    vim.lsp.start({
      name = "sarfar",
      cmd = { "sarfar", "lsp" },
      root_dir = vim.fs.dirname(args.file),
    })
  end,
})
```

## Helix (`~/.config/helix/languages.toml`)

```toml
[language-server.sarfar]
command = "sarfar"
args = ["lsp"]

[[language]]
name = "sarfar"
scope = "source.sarfar"
file-types = ["sfr"]
roots = []
comment-token = "//"
language-servers = ["sarfar"]
```

## VS Code

There is no SARFAR extension yet. A generic LSP client extension can start `sarfar lsp` for `*.sfr` files. Configure it with the command `sarfar`, the argument `lsp`, and the file pattern `**/*.sfr`.

## Zed, Emacs (eglot), Sublime Text (LSP package)

Register a language server with the command `sarfar lsp` for files ending in `.sfr`. No initialization options are needed.
