# Flowt for Neovim

- colours, and lines that start where they should
- through `flowt lsp`: mistakes while you type, fixes, explanations, formatting, and
  a jump to where something is defined
- `:FlowtRun` and `:FlowtTest` for the file that is open

It needs Neovim 0.10 or newer, and Flowt 0.3.1 or newer. The colours work in Vim too.

## Install it

```sh
git clone https://github.com/ahutlet/flowt ~/.local/share/flowt-source
```

With lazy.nvim, which LazyVim uses as well, make a file
`~/.config/nvim/lua/plugins/flowt.lua`:

```lua
return {
  { dir = "~/.local/share/flowt-source/editors/neovim" },
}
```

Without a plugin manager:

```sh
mkdir -p ~/.local/share/nvim/site/pack/flowt/start
ln -s ~/.local/share/flowt-source/editors/neovim ~/.local/share/nvim/site/pack/flowt/start/flowt
```

`K` explains the word under the cursor, and `gra` shows the fixes.
