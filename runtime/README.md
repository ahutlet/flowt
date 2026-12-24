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

Some of it has to talk to the operating system, or is what Flowt itself stands on. The
rest can move to `library/` and be Flowt.
