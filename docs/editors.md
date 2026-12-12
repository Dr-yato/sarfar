# Editor support (v0.21, navigation since v0.39, references and rename since v0.43, open imports since v0.47)

`sarfar lsp` is a [Language Server Protocol](https://microsoft.github.io/language-server-protocol/) server. It reads and writes LSP messages on stdin and stdout. Any editor with an LSP client can use it.

What it does:

| Feature | LSP method |
| --- | --- |
| Errors as you type, with their `SFR-E....` code and the suggested fix | `textDocument/publishDiagnostics` |
| Errors inside imported files, shown in those files | `textDocument/publishDiagnostics` |
| Format document (the same output as `sarfar fmt`) | `textDocument/formatting` |
| The type of the expression under the cursor, of a name a pattern binds, such as `age` in `for (name, age) in &people`, of a loop's names, such as `&mut decimal` for `price` and `string` for `name` in `for name, price in &mut prices` (v0.51), or of a closure parameter, including types a closure leaves out (v0.45). On a closure's `fn`, its parameter list, or its braces, the closure's own type, also when it spans several lines (v0.47). Of a method named as a value, `Point.norm`, its own function type, `fn(&Point) -> int` (v0.50). A trait object shows as written, `dyn Shape` or `&dyn Shape` (v0.56), and a value converted to one shows its own type where it is written | `textDocument/hover` |
| What an `@allow(...)` declaration lets the file do, and the flag a run needs for it (v0.52) | `textDocument/hover` |
| Go to the declaration of the name under the cursor, also in an imported file (v0.39) | `textDocument/definition` |
| Complete names, and fields and methods after `.` (v0.39) | `textDocument/completion` |
| An outline of the file: types with their fields, variants, and methods, functions, constants, `main`, and tests (v0.39) | `textDocument/documentSymbol` |
| Find every use of the name under the cursor, across the program's files (v0.43) | `textDocument/references` |
| Rename the name under the cursor everywhere it is used, or say why it cannot be renamed (v0.43) | `textDocument/rename`, `textDocument/prepareRename` |

The server syncs whole documents and checks the open file on every change. Positions are exchanged in UTF-16 units, as LSP requires, and lines may end in `\n`, `\r\n`, or (since v0.47) a lone `\r`, mixed in one file or not, as LSP and the lexer allow. A request about a document that is not open, or without a usable position, gets `null`. Workspace symbols and signature help are not implemented yet.

**Open files are what imports read (v0.47).** An imported file that is open in the editor is read from the editor's text, saved or not, and even when it was never saved: `import "util.sfr"` of a new, unsaved `util.sfr` works in the editor, for diagnostics, hover, definition, completion, references, and rename. Other imported files are read from disk. The directory rule is the same as for `sarfar run`: an import, open or not, must stay inside the directory of the file being checked. Opening, changing, or closing a file checks again every open file whose program read it, or whose imports failed, so an error goes away as soon as the file it needs is open. An open file shows the diagnostics of its own check; an imported file that is not open shows the errors the files importing it find in it. `sarfar run`, `check`, and `test` read the disk only, and so does `sarfar mcp`, which has no editor.

A file that declares `test` blocks and no `main` is a test file (v0.47): the server, like `sarfar check`, does not report `SFR-E0013` for it.

**Library files (v0.54).** A file with no `main` that declares a function, struct, enum, trait, `impl` block, or constant is a library, which another file imports, so the server does not report `SFR-E0013` for it either; it checks the file as before and shows its other diagnostics. The rule looks only at the file itself, not at which files import it, so a library is quiet before anything imports it. What it imports does not count, and neither do `import` lines, `@allow` declarations, or comments: an empty file, or one with only those, still shows `SFR-E0013`, which says how to start a program. This is an editor rule only: `sarfar check`, `sarfar run`, and `sarfar mcp` still report `SFR-E0013` for a library, because there it is the program being checked or run.

Files are compared by their real path, with symbolic links resolved (v0.47), and answered with the URIs the editor uses: an open file by the URI it was opened with, and an imported file that is not open by its path inside the importing file's directory, spelled as the editor spelled that directory. So a workspace reached through a link (on macOS, `/var` is a link to `/private/var`) gets diagnostics, definitions, references, and edits under the editor's own URIs.

On Windows (v0.55) a `file://` URI names a Windows path: `file:///C:/Users/me/x.sfr`, and VS Code's `file:///c%3A/Users/me/x.sfr`, are `C:\Users\me\x.sfr`, and `file://server/share/x.sfr` is the share `\\server\share\x.sfr`. The URIs the server makes spell a path the same way, `file:///C:/Users/me/geo.sfr`, with every byte that is not a letter, a digit, `-`, `.`, `_`, `~`, or `/` percent-encoded (and the drive's `:` kept), and without the `\\?\` prefix that resolving a path gives on Windows. That prefix stays only on a path whose plain spelling would name something else, such as one with a device name (`CON`, `NUL`) or a name that ends in a dot or a space.

## Navigation (v0.39)

**Go to definition** works on any name in code, not in comments or in the text of a string (an interpolation, `"{name}"`, is code):

- functions, structs, enums, and traits, where they are called, written as types, named in `impl`, used as bounds, or named after `dyn` (v0.56);
- constants (v0.36), where they are used, in `main`, in functions, in interpolations, and in other constants' values;
- variants and fields: in literals (`Shape.Circle(r: 1)`, `Point(x: 1, y: 2)`), after a dot (`p.x`), in the target of an assignment (`line.b.y = 3`), and in `match` patterns, nested ones included (`Some(value: Circle(r))`, `value: None`), also inside tuple arms (`(Circle(r), _)`, v0.37) and the alternatives of or-patterns (`Circle(r: n) | Square(side: n)`, v0.42);
- methods and associated functions: the function in the type's `impl`, a trait's default method when the impl leaves it out, a method of an `impl Trait for int` (or `float`, `string`, `bool`, or, since v0.46, `money`), and for a value whose type is a type parameter, the method in the trait that bounds it, and for a trait object (`s: dyn Shape`, v0.56), the method in the trait that declares it; also where a method is named as a value without a call (v0.50), `Point.norm` or `int.label`, whose type's name goes to the type and whose method's name to the method;
- locals, parameters, closure parameters (also those whose type the closure leaves out, v0.45, which completion lists with the type the checker inferred), loop variables (the key and value of `for key, value in &m` and, since v0.51, `&mut m` included), and pattern bindings, including every name a tuple pattern binds in `for (a, b) in xs`, `(a, (b, _)) := t`, and a `match` arm (v0.37), and `name @` bindings (v0.42), by the scopes at the cursor: a name declared later or in a closed block is skipped, `x := x + 1` reads the earlier `x`, and a local named like a function or a constant hides it for the rest of its block. A name bound in every alternative of an or-pattern (v0.42) goes, from each alternative and from each use, to where the first alternative binds it.

On a declaration's own name (a function, method, type, field, variant, trait, or constant), go to definition stays there, even when another item has the same name.

A declaration in an imported file opens that file. Through an import alias (v0.53), the alias goes to its `import` line, and the name after it (`shapes.area`, `c: shapes.Circle`, `shapes.Shape.Square`, `{shapes.PI}`) to its declaration in the aliased file. The prelude (`Option`, `Result`, their methods, `map`, `filter`, ...) and the built-in functions have no source file, so there is nothing to go to for them.

**Completion** runs as you type and after `.`. For a name it offers the locals and parameters in scope at the cursor, the program's functions, types, traits, and constants (imported files and the prelude included), the built-in functions, and keywords, filtered by what is already typed. After `value.` it offers the fields and methods of the value's type (also `0`, `1`, ... for a tuple, the map methods for a map, the set methods for a set (v0.38), and the bound traits' methods for a type parameter, and since v0.56 the methods of its traits for a `dyn Trait` value); after `Type.`, its variants, associated functions, and methods, also where a method value is being written as an argument (`map(&points, Point.)`, v0.50), and after `int.` (and `float.`, `string.`, `bool.`, `money.`) the methods of its trait impls. Import aliases (v0.53) are offered as modules, and after `alias.` only the `pub` items of the file it names; the items of a file imported only with an alias are offered by their bare names in that file alone. Each item says what it is and shows a signature or a type; a constant shows its type.

**Document symbols** list the open file's declarations: structs with their fields, enums with their variants, traits and `impl` blocks with their methods, functions, constants (with their type when it is written), `main`, and tests.

**Capability declarations** (v0.52). Hover on `@allow(read: "data/")` says which built-in it lets the file call, which directory it covers, and the flag that grants it (`--allow-read`, or `allow_read` for `sarfar mcp`), and that a wider grant is narrowed to it; on a bare `@allow(read)`, that any grant will do. After `@` at the start of a line completion offers `allow`, and inside `@allow(` it offers `read` and `write`, even before the line parses. The words of a declaration are not names: go to definition, references, and rename skip them, so a function named `read` is not renamed through `@allow(read)`. A call without a declaration, and the other `SFR-E0075` errors, show as you type, as `sarfar check` reports them; whether the run grants a declaration (`SFR-E0076`) is only known when it runs.

Definition and completion read the program with its imports and run the type checker, so they work in a program with type errors, but every file must parse. A line that ends in a `.` is completed even though it does not parse yet. So is a line that opens a call, an index, an array, or a block and does not close it yet, as in `map(&points, Point.`, `echo(to_string(p.`, or `total := max(1, cou` (v0.54): completion reads a copy of the text in which the cursor's line ends at the cursor with the brackets that close it, `)`, `]`, or `}`, innermost first; brackets in strings and comments are passed over. Only the cursor's line is repaired, so a call opened on an earlier line, or another line that does not parse, still gets no completion. Document symbols need only the open file to parse. When it does not, the server answers with nothing rather than a guess.

## References and rename (v0.43)

**Find references** lists exactly the places whose definition (as go to definition finds it) is the declaration under the cursor, with the declaration itself when the editor asks for it (`includeDeclaration`). So it covers everything go to definition does: functions, structs, enums, traits, constants, variants, fields, methods (per type: two structs' `x` fields, or two types' `norm` methods, are different symbols; through a bound or on a `dyn` value (v0.56), the trait's method; named as a value, `Point.norm`, since v0.50, which rename edits too), locals, and parameters, following scopes and shadowing. Uses in interpolations (`"{name}"`) count; names in comments and in the text of strings never do. A trait's method and the method of an `impl` of that trait are different declarations, as they are for go to definition: a call through a bound, on a `dyn` value, or inside a default method uses the trait's, a call on a value of a known type uses that type's. The uses of a prelude item (`Option`, `Some`, `map`, ...) are listed, never its declaration, which has no file.

In patterns (v0.42), a name bound in every alternative of an or-pattern, `Circle(r: n) | Square(side: n)`, is one local, declared where the first alternative binds it: its references are its bindings in every alternative and its uses. `name @` names are locals like any other. The one place that is a reference without going there is a field alone in a later alternative: in `Circle(r) | Ring(r)`, the `r` of `Ring(r)` goes to `Ring`'s field `r`, and it also binds the local `r` that `Circle(r)` declares, so it is a reference of both.

**Which files are searched:**

1. the open file, and every file it imports, directly or not;
2. unless the symbol is a local or a parameter, the program of each other file open in the editor whose program contains the file that declares the symbol (for a prelude item, the open file): that file and every file it imports. This is how the files that import the open file are found: the server only knows the files the editor has open, so open the file that imports this one to have its uses found and renamed.

Open files are read from the editor's text, saved or not (since v0.47 also when they are imported and were never saved); other files from disk. A file that is neither open nor imported by an open file is not searched, and neither is a program that does not parse.

Import aliases (v0.53) take part like any other name. The references of an item of an aliased file include every `alias.name` that reaches it and its bare uses inside its own file, so renaming `area` from `shapes.area` renames the declaration in `geo/shapes.sfr`, its uses there, and the `area` of every `shapes.area`, and leaves the program's own `area` and another library's alone. An alias is a symbol of its own file: its references are its `import` line and every path that starts with it, and renaming it rewrites those only. Such a rename is refused when the new alias would clash (`SFR-E0078`), for example with another alias or an item of that file, and renaming an item is refused when the new name is already taken in its file.

**Rename** changes the declaration and every reference, in every searched file, and leaves comments and the text of strings alone. Where one name plays two parts, both stay right: in a pattern, `Circle(r)` binds a local named like the field, so renaming the field gives `Circle(radius: r)` and renaming the local gives `Circle(r: radius)`; in a literal, `Point(x: x)` renames the field or the value, whichever was asked. Renaming a name an or-pattern binds renames it in every alternative: `Circle(r) | Ring(r) { r }` becomes `Circle(r: size) | Ring(r: size) { size }`. Fields are renamed in struct literals that leave out fields with defaults or take the rest from `..base` (v0.41), and constants in field defaults. Renaming a trait's method also renames that method in every `impl` of the trait (and renaming it in an `impl` renames the trait's and the other impls'), so the impls keep matching the trait.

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
