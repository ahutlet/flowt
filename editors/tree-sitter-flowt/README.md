# Flowt for tree-sitter

The grammar that Zed uses for colours, blocks and the outline. Neovim and Helix
can use it too.

It knows which lines belong together, and what kind each word is. What a line
means is up to the compiler, and `flowt lsp` tells editors about that.

After a change in `grammar.js`:

```sh
tree-sitter generate
tree-sitter parse -q ../../examples/*.flowt
```
