# Flowt for Zed

- colours, also for the SQL in a program with a database
- mistakes while you type, with a fix that Zed can write for you
- an explanation when you point at a word, such as `otherwise`, or at a function
- "Format Document", the outline, and a jump to where something is defined
- a button beside each `test` that runs the tests of the file

It needs Flowt 0.3.1 or newer.

## Install it

It isn't in Zed's list of extensions yet. Until then:

1. Get this repository: `git clone https://github.com/ahutlet/flowt`
2. In Zed, open the command palette and choose "zed: install dev extension".
3. Pick the folder `editors/zed`.

Zed builds the extension itself, and needs [Rust](https://rustup.rs) for that.

If Zed doesn't find `flowt`, say where it is in Zed's settings:

```json
{
  "lsp": {
    "flowt": { "binary": { "path": "/home/me/.flowt/bin/flowt" } }
  }
}
```
