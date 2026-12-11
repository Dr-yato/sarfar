# Editor support (v0.21, navigation since v0.39)

`sarfar lsp` is a [Language Server Protocol](https://microsoft.github.io/language-server-protocol/) server. It reads and writes LSP messages on stdin and stdout. Any editor with an LSP client can use it.

What it does:

| Feature | LSP method |
| --- | --- |
| Errors as you type, with their `SFR-E....` code and the suggested fix | `textDocument/publishDiagnostics` |
| Errors inside imported files, shown in those files | `textDocument/publishDiagnostics` |
| Format document (the same output as `sarfar fmt`) | `textDocument/formatting` |
| The type of the expression under the cursor, or of a name a pattern binds, such as `age` in `for (name, age) in &people` | `textDocument/hover` |
| Go to the declaration of the name under the cursor, also in an imported file (v0.39) | `textDocument/definition` |
| Complete names, and fields and methods after `.` (v0.39) | `textDocument/completion` |
| An outline of the file: types with their fields, variants, and methods, functions, constants, `main`, and tests (v0.39) | `textDocument/documentSymbol` |

The server syncs whole documents and checks the open file on every change. Imported files are read from disk, so save an imported file before its changes show up in the files that import it. Positions are exchanged in UTF-16 units, as LSP requires, and lines may end in `\n` or `\r\n`. A request about a document that is not open, or without a usable position, gets `null`. Rename, find references, workspace symbols, and signature help are not implemented yet.

## Navigation (v0.39)

**Go to definition** works on any name in code, not in comments or in the text of a string (an interpolation, `"{name}"`, is code):

- functions, structs, enums, and traits, where they are called, written as types, named in `impl`, or used as bounds;
- constants (v0.36), where they are used, in `main`, in functions, in interpolations, and in other constants' values;
- variants and fields: in literals (`Shape.Circle(r: 1)`, `Point(x: 1, y: 2)`), after a dot (`p.x`), in the target of an assignment (`line.b.y = 3`), and in `match` patterns, nested ones included (`Some(value: Circle(r))`, `value: None`), also inside tuple arms (`(Circle(r), _)`, v0.37) and the alternatives of or-patterns (`Circle(r: n) | Square(side: n)`, v0.42);
- methods and associated functions: the function in the type's `impl`, a trait's default method when the impl leaves it out, a method of an `impl Trait for int` (or `float`, `string`, `bool`), and for a value whose type is a type parameter, the method in the trait that bounds it;
- locals, parameters, closure parameters, loop variables, and pattern bindings, including every name a tuple pattern binds in `for (a, b) in xs`, `(a, (b, _)) := t`, and a `match` arm (v0.37), and `name @` bindings (v0.42), by the scopes at the cursor: a name declared later or in a closed block is skipped, `x := x + 1` reads the earlier `x`, and a local named like a function or a constant hides it for the rest of its block. A name bound in every alternative of an or-pattern (v0.42) goes, from each alternative and from each use, to where the first alternative binds it.

On a declaration's own name (a function, method, type, field, variant, trait, or constant), go to definition stays there, even when another item has the same name.

A declaration in an imported file opens that file. The prelude (`Option`, `Result`, their methods, `map`, `filter`, ...) and the built-in functions have no source file, so there is nothing to go to for them.

**Completion** runs as you type and after `.`. For a name it offers the locals and parameters in scope at the cursor, the program's functions, types, traits, and constants (imported files and the prelude included), the built-in functions, and keywords, filtered by what is already typed. After `value.` it offers the fields and methods of the value's type (also `0`, `1`, ... for a tuple, the map methods for a map, the set methods for a set (v0.38), and the bound traits' methods for a type parameter); after `Type.`, its variants and associated functions. Each item says what it is and shows a signature or a type; a constant shows its type.

**Document symbols** list the open file's declarations: structs with their fields, enums with their variants, traits and `impl` blocks with their methods, functions, constants (with their type when it is written), `main`, and tests.

Definition and completion read the program with its imports and run the type checker, so they work in a program with type errors, but every file must parse. A line that ends in a `.` is completed even though it does not parse yet. Document symbols need only the open file to parse. When it does not, the server answers with nothing rather than a guess.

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
