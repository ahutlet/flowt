# Your editor

An editor that knows Flowt shows what is wrong while you type, and explains what you don't
know yet. Point at a word such as `otherwise`, and it says in plain words what that does.
Point at a function, and you see what it needs and what its comment says.

| Editor | Colours | Mistakes and fixes | Explanations | Buttons for [tests](/learn/tests) |
|---|---|---|---|---|
| Zed | yes | yes | yes | yes |
| VS Code, Grok Build | yes | yes | yes | yes, with the results |
| Neovim | yes | yes | yes | `:FlowtTest` |
| Helix | yes | yes | yes | no |

All of them need Flowt 0.3.1 or newer.

## VS Code and Grok Build

Grok Build was called Cursor until November 2026. This also works in other editors that are
made from VS Code.

Get the file `flowt.vsix` from the [newest release](https://github.com/ahutlet/flowt/releases).
Releases have it from 0.3.2 on.
Open the command palette, choose **Extensions: Install from VSIX**, and pick the file. Or do it
in a terminal:

```sh
code --install-extension flowt.vsix
grok-build --install-extension flowt.vsix
```

## Zed

The extension isn't in Zed's own list yet, so install it from the source code:

```sh
git clone https://github.com/ahutlet/flowt
```

Then open the command palette in Zed, choose **zed: install dev extension**, and pick the
folder `flowt/editors/zed`. Zed builds it, and needs [Rust](https://rustup.rs) for that. If you
only see colours, Zed may not trust the folder yet: look for "Restricted Mode" in the window.

## Neovim

```sh
git clone https://github.com/ahutlet/flowt ~/.local/share/flowt-source
```

With lazy.nvim or LazyVim, make a file `~/.config/nvim/lua/plugins/flowt.lua`:

```lua
return {
  { dir = "~/.local/share/flowt-source/editors/neovim" },
}
```

[Its page](https://github.com/ahutlet/flowt/tree/main/editors/neovim) says how to do it without
a plugin manager. `K` explains the word under the cursor, and `gra` shows the fixes.

## Helix

```sh
git clone https://github.com/ahutlet/flowt
cd flowt
mkdir -p ~/.config/helix/runtime/queries
cp -n editors/helix/languages.toml ~/.config/helix/
cp -r editors/helix/queries/flowt ~/.config/helix/runtime/queries/
hx --grammar fetch
hx --grammar build
```

If you have a `languages.toml` already, `cp -n` leaves it alone. Then add what is in ours to it
by hand, with the line `use-grammars` at the top.

Space and then `k` explains the word under the cursor, and Space and then `a` shows the fixes.

## Other editors

`flowt lsp` is a language server, which most editors can use. Tell yours to start it for files
that end in `.flowt`. For the colours there is a
[grammar for tree-sitter](https://github.com/ahutlet/flowt/tree/main/editors/tree-sitter-flowt).
