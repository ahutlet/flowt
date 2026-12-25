# What is under a Flowt program

The compiler and most of the library are written in Flowt. What is here is in
C, and becomes a part of the programs that need it. It is only here for a reason:

| File | For | Why it is in C |
|---|---|---|
| `flowt.c` | every program: memory, text, whole numbers, lists, maps, `print`, and stopping with an error | Flowt itself stands on this |
| `parallel.c` | loops with `parallel` | starts threads, and moves values between them |
| `library.c` | files and the clock | asks the operating system, one function for each question. Its answers look different on each system. What to do with them is in Flowt |
| | input | what came in and wasn't read yet has to stay somewhere between two calls |
| | shared values | makes the others wait, and keeps the memory of an answer that stops apart |
| | making a text | asks for memory |
| | starting other programs, and secret numbers | only the system can do that |
| | where random numbers go on | has to stay somewhere between two calls |
| `json.c` | the start and the end of reading JSON, and what the fields of a thing can hold | hands the memory of a program to the function that the compiler writes for its type, and reads what that wrote down about types |
| `network.c` | `use network` and `use email` | talks to the operating system, with a thread for each visitor, and to libcurl for safe connections |
| `database.c` | `use database` | talks to [SQLite](sqlite), which is in C too |
| `foreign.c` | programs that call C, or are called from it | turns texts into those of C and back |

Decimals, most of JSON, the rules of HTTP, and what makes bytes a text were here too, and
are in `library/decimals.flowt`, `library/decimal_reading.flowt`, `library/json_texts.flowt`,
`library/json_reading.flowt`, `library/web_rules.flowt` and `library/letters.flowt` now. The
compiler builds those once and gives them to every program that needs them.

The goal is that none of this is needed any more. Flowt learns to do these things one after
the other, and then that part moves to `library/`. Section 15 of the [spec](../SPEC.md)
says in which order.
