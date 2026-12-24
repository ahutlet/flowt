# What is under a Flowt program

The compiler and much of the library are written in Flowt. What is here is in C, and
becomes a part of the programs that need it.

| File | For |
|---|---|
| `flowt.c` | every program: memory, text, numbers, lists, maps, `print`, and stopping with an error |
| `parallel.c` | loops with `parallel` |
| `library.c` | files, input, the clock, random numbers, and work with text |
| `letters.c` | capital and small letters of all alphabets |
| `json.c` | `use json` |
| `network.c` | `use network` |
| `database.c` | `use database`, together with [SQLite](sqlite) |
| `foreign.c` | programs that call C, or are called from it |

Some of it could be Flowt already, such as sorting, dates and most work with text. The
rest needs things that Flowt doesn't have yet: looking at the bytes of a text without
copying them, working with single bits, and memory of its own under `unsafe`. Section 15 of
the [spec](../SPEC.md) plans the last two.
