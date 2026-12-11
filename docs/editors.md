# Editor support (v0.21)

`sarfar lsp` is a [Language Server Protocol](https://microsoft.github.io/language-server-protocol/) server. It reads and writes LSP messages on stdin and stdout. Any editor with an LSP client can use it.

What it does:

| Feature | LSP method |
| --- | --- |
| Errors as you type, with their `SFR-E....` code and the suggested fix | `textDocument/publishDiagnostics` |
| Errors inside imported files, shown in those files | `textDocument/publishDiagnostics` |
| Format document (the same output as `sarfar fmt`) | `textDocument/formatting` |
| The type of the expression under the cursor, or of a name a pattern binds, such as `age` in `for (name, age) in &people` | `textDocument/hover` |

The server syncs whole documents and checks the open file on every change. Imported files are read from disk, so save an imported file before its changes show up in the files that import it. Go-to-definition, completion, and rename are not implemented yet.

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
