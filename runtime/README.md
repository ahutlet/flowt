# What is under a Flowt program

The compiler and almost two thirds of the library are written in Flowt. What is here is in
C, and becomes a part of the programs that need it. It is only here for a reason:

| File | For | Why it is in C |
|---|---|---|
| `flowt.c` | every program: memory, text, numbers, lists, maps, `print`, and stopping with an error | Flowt itself stands on this |
| `parallel.c` | loops with `parallel` | starts threads, and moves values between them |
| `library.c` | files and the clock | asks the operating system, one function for each question. Its answers look different on each system. What to do with them is in Flowt |
| | input | what came in and wasn't read yet has to stay somewhere between two calls |
| | work with text, and numbers in it | looks at a text where it is. Flowt would have to copy it first |
| | sorting and shuffling | moves items without copying them. Sorting in Flowt took 1.5 times as long |
| | random numbers | works with single bits |
| `json.c` | `use json` | writes straight into the things of a program |
| `network.c` | `use network` | talks to the operating system, with a thread for each visitor |
| `database.c` | `use database` | talks to [SQLite](sqlite), which is in C too |
| `foreign.c` | programs that call C, or are called from it | turns texts into those of C and back |

If Flowt learns to do one of these things as well, that part can move to `library/`.
Section 15 of the [spec](../SPEC.md) plans for bits and for memory of its own.
