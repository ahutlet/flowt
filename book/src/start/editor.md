# Your editor

An editor that knows Flowt shows what is wrong while you type, and explains what you don't
know yet. Point at a word such as `otherwise`, and it says in plain words what that does.
Point at a function, and you see what it needs and what its comment says.

## Zed

This needs Flowt 0.3.1 or newer. The extension isn't in Zed's own list yet, so install it from
the source code:

```sh
git clone https://github.com/ahutlet/flowt
```

Then open the command palette in Zed, choose **zed: install dev extension**, and pick the
folder `flowt/editors/zed`. Zed builds it, and needs [Rust](https://rustup.rs) for that.

Now you have:

- colours, the outline, and "Format Document"
- mistakes under the line, and a light bulb that writes the fix for you
- a button beside each [test](/learn/tests) that runs it

## VS Code

```sh
git clone https://github.com/ahutlet/flowt
ln -s "$PWD/flowt/editors/vscode" ~/.vscode/extensions/flowt
```

Start VS Code again. You get colours, mistakes when you save, formatting and an outline.

## Other editors

`flowt lsp` is a language server, which most editors can use. Tell yours to start it for files
that end in `.flowt`. For the colours there is a
[grammar for tree-sitter](https://github.com/ahutlet/flowt/tree/main/editors/tree-sitter-flowt).
