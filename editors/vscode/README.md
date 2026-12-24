# Flowt for VS Code and Grok Build

Also for other editors that are made from VS Code. Grok Build was called Cursor until
November 2026.

- colours, and mistakes while you type, with a fix that the editor can write for you
- an explanation when you point at a word, such as `otherwise`, or at a function
- "Format Document", the outline, and a jump to where something is defined
- a button beside each `test`, which shows whether it passed

It needs Flowt 0.3.1 or newer. If the editor doesn't find the `flowt` command, the
setting `flowt.path` says where it is.

## Install it

Get `flowt.vsix` from the [newest release](https://github.com/ahutlet/flowt/releases).
Releases have it from 0.3.2 on.
Then open the command palette, choose "Extensions: Install from VSIX", and pick the
file. In a terminal, one of these does the same:

```sh
code --install-extension flowt.vsix
grok-build --install-extension flowt.vsix
```
