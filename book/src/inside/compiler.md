# How the compiler works

The compiler is itself [written in Flowt](https://github.com/ahutlet/flowt/tree/main/compiler),
with about 27,000 lines. It translates a program into the language of LLVM, and `clang` turns
that into native code. Rust and Swift use the same LLVM.

| Step | Finds out |
|---|---|
| Lexer | the words, numbers and texts, and what is indented |
| Headers | which functions, things and constants there are, in all files |
| Parser | which words belong together. It needs the headers, because calls read like sentences |
| Type checker | whether every value fits where it goes |
| Ownership checker | whether every value has one owner, and where it can be freed |
| Range analysis | how large each number can get, and which checks can never fail |
| LLVM | the code for the computer |

Each step only starts when the one before it found nothing wrong, so you never see ten
errors that all come from the first one.

## Where the safety checks go

Every list position is checked, and every whole number that could get too large. That would
be slow in the middle of a loop, so the range analysis works out which checks can't fail and
removes them. For a loop whose numbers are small when it starts, the compiler makes a second
version without those checks, and picks one of the two each time.

## The library

Of the 147 functions in the library 122 are
[written in Flowt](https://github.com/ahutlet/flowt/tree/main/library). The others, and what
every program needs while it runs, are in
[C](https://github.com/ahutlet/flowt/tree/main/runtime). More of that moves to Flowt with each
version. For databases Flowt brings [SQLite](https://sqlite.org) along. What is in C is built once on
each computer and kept, so small programs start in about 0.05 seconds.

## How it is tested

Random programs run in the compiled version and in a separate interpreter, and both have to
agree. Many of them do math at the edge of what fits, and look at positions that aren't there. So
if the compiler left out a check that was needed, that would show. Every example in this book
and in the spec is a test as well.

The compiler is the largest program in Flowt, and it builds itself. What comes out has to
build itself again to the same program. Something has to build the first one, so the source
code comes with an earlier compiler that is translated for clang already.

Until version 0.4.0 the compiler was written in Rust. When the new one replaced it, both
reported the same mistakes for every program in the project and wrote the same code for
LLVM, to the last byte.
