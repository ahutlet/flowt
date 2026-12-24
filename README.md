<h1 align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/logo-dark.png">
    <img src="docs/logo.png" alt="Flowt" width="360">
  </picture>
</h1>

<p align="center">A compiled language that reads like instructions</p>

<p align="center">
  <a href="https://github.com/ahutlet/flowt/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/ahutlet/flowt/ci.yml?branch=main&style=for-the-badge&label=CI" alt="CI status"></a>
  <a href="LICENSE"><img src="https://img.shields.io/github/license/ahutlet/flowt?style=for-the-badge" alt="Licence"></a>
  <a href="https://ahutlet.github.io/flowt/"><img src="https://img.shields.io/badge/book-read_it-0073fc?style=for-the-badge" alt="The book"></a>
  <br>
  <a href="https://github.com/ahutlet/flowt/releases"><img src="https://img.shields.io/github/v/release/ahutlet/flowt?style=for-the-badge&label=release" alt="Newest release"></a>
  <a href="SPEC.md"><img src="https://img.shields.io/badge/dynamic/regex?url=https%3A%2F%2Fraw.githubusercontent.com%2Fahutlet%2Fflowt%2Fmain%2FSPEC.md&search=language%20spec%2C%20(v%5B0-9.%5D%2B)&replace=%241&label=spec&style=for-the-badge&color=blue" alt="Spec version"></a>
  <a href="https://github.com/ahutlet/flowt/commits/main"><img src="https://img.shields.io/github/last-commit/ahutlet/flowt?style=for-the-badge" alt="Last commit"></a>
</p>

Flowt is a general-purpose systems language: native code, no garbage
collector, memory-safe by default. It is made for programs that agents write
and people direct. Someone who has never programmed should be able to open a
Flowt file, follow most of it, and say what to change.

```
loan = 14500.0
yearly_rate = 6.5
payment = 600.0

to interest of balance at yearly_rate
    return balance * yearly_rate / 100 / 12

balance = loan
months = 0
while balance > 0
    balance = balance + interest of balance at yearly_rate - payment
    months = months + 1

print "${payment with 2 decimals} a month pays it off in {months} months."
```

**[Read the book](https://ahutlet.github.io/flowt/)**: how to read Flowt if you have
never programmed, how to write it, and every function and error. There is more in
[examples](examples), and the whole language is described in [SPEC.md](SPEC.md).

## Status

Flowt is at an early stage and isn't ready for real work. The 14 milestones of
the first plan are done: numbers, text, loops, your own functions, lists, maps,
sets, things, memory that is checked when the program is built, speed close to
C, values that may be missing, values that have one of several shapes,
functions for any type, loops on several cores, calling C, and a library for
text, files, input, sorting, web pages and the clock. Since then a program can
also have [tests](https://ahutlet.github.io/flowt/learn/tests), read and write
JSON, count with dates, and keep things in a database. The examples show what
that is enough for:

- [a tool that searches files](examples/find_text.flowt)
- [a small database](examples/farm_records.flowt)
- [a web site](examples/web/farm_site.flowt)
- [chess against the computer](examples/chess/chess.flowt), on a page in the
  browser
- [a game in the terminal](examples/dark_cellar.flowt), and
  [one in a window](examples/egg_catcher/egg_catcher.flowt), which needs SDL3

<p align="center"><img src="docs/egg_catcher.png" width="240" alt="Hens drop eggs, and a basket catches them"></p>

<p align="center"><img src="docs/chess.png" width="720" alt="A chess game in the browser, with what the engine thinks of each side"></p>

The largest program in Flowt is [its own compiler](compiler), with about 26,000
lines. It builds itself.

| Milestone | Adds | |
|---|---|---|
| 1. Hello | numbers, text, `print`, `if`, loops | done |
| 2. Functions | your own functions | done |
| 3. Data | lists, things, number sizes | done |
| 4. Memory | borrowing, `changing`, `take` and `give` | done |
| 5. Speed | benchmarks against C | done |
| 6. Missing values and errors | values that may not be there, functions that can fail | done |
| 7. Text, input and files | the first library functions | done |
| 8. Choice types | a value that is one of several shapes, `match` | done |
| 9. Maps and any type | maps, sets, things and functions for any type | done |
| 10. Agent benchmark | the same tasks in Flowt, Python and C | done |
| 11. Larger programs | functions as values, several files, libraries | done |
| 12. Tools | formatter, outline, editor support | done |
| 13. Several things at once | parallel loops, the network | done |
| 14. Calling C | using C libraries, and being used by C | done |

## Speed

The same ten programs in Flowt and in C, both built by clang 23.1.5 with `-O3`,
on an Intel i5-1135G7. The target is to be within 10% of C.

| Program | Flowt | C | Flowt takes |
|---|---|---|---|
| spectral norm, size 3000 | 0.36 s | 0.35 s | the same time |
| n-body, 10 million steps | 0.31 s | 0.31 s | 3% longer |
| matrix multiplication, 700 by 700 | 0.30 s | 0.28 s | 7% longer |
| quicksort, 10 million numbers | 0.88 s | 0.80 s | 10% longer |
| 20 trees with half a million parts | 0.29 s | 0.26 s | 10% longer |
| map with 50,000 words as keys | 0.28 s | 0.25 s | 12% longer |
| blurring a picture | 0.19 s | 0.14 s | 38% longer |
| map with 1 million numbers as keys | 0.30 s | 0.21 s | 39% longer |
| Fibonacci with recursion | 0.99 s | 0.61 s | 63% longer |
| Collatz, up to 3 million | 0.70 s | 0.41 s | 68% longer |

Flowt checks every list position and every whole number that could grow too
large, and C checks neither. [benchmarks](benchmarks) has the programs and
where the rest of the time goes. Run them with
`cd tests/harness && cargo bench`.

## Agents

Flowt is meant to be written by agents, so [50 small tasks](agents) measure how
well that goes. With only a short [guide](docs/guide.md) and `flowt fix`, Claude
Haiku solved all 50 in Flowt, 47 of them at the first try. That took 3,590
tokens a task, and about half of them are the guide. C took 1,031 and Python
353, but the model already knows those. That was before 0.2.0, with a guide of
about the same length as today.

The other half is a person reading it. Whether that works, only people who
don't program can say: [ten questions](docs/reading_test.md) to try.

## Installing

On Linux or a Mac:

```sh
curl -fsSL https://raw.githubusercontent.com/ahutlet/flowt/main/install.sh | sh
cd ~/.flowt && flowt run examples/chess/chess.flowt
```

Then open http://localhost:8090 and play. Flowt needs `clang` to build programs,
and the installer says how to get it. The
[book](https://ahutlet.github.io/flowt/start/install) has the next steps, and the
[releases](https://github.com/ahutlet/flowt/releases) have the files.

To teach your agents Flowt, run `flowt skills` (in 0.2.0 and newer) or
`npx skills add ahutlet/flowt`. Both work for Claude Code, Codex, Cursor and others.
In Claude Code there is also a plugin:
`/plugin install flowt --marketplace ahutlet/flowt`.

Every change is tested on Linux (x86-64 and ARM) and on an Intel Mac, with clang
18 and newer. An ARM Mac should work too, but is only tested now and then. Avoid
clang 23.1.0 to 23.1.7, which can get a division by zero wrong in optimized
programs.

## Building

To build Flowt itself you need only clang:

```sh
./build.sh
./build/flowt run examples/thermostat.flowt
```

| Command | Does |
|---|---|
| `flowt run file.flowt` | builds and runs. What follows goes to the program |
| `flowt build file.flowt` | makes an optimized program in the current folder. With `--library` it makes a library for C programs |
| `flowt check file.flowt` | looks for mistakes without building |
| `flowt fmt file.flowt` | puts a file, or every file in a folder, into the one official format |
| `flowt fix file.flowt` | writes what is only forgotten into a file, such as a `use` line or parentheses, and much of what [other languages](https://ahutlet.github.io/flowt/start/other-languages) write differently |
| `flowt test` | does the tests in a file, or in every file of a folder |
| `flowt outline file.flowt` | shows what is in a file, without the bodies of its functions |
| `flowt lsp` | helps an editor, which starts it by itself |
| `flowt skills` | teaches your agents Flowt |

`--json` writes each error as one JSON object per line, for agents and
editors. There is [support](https://ahutlet.github.io/flowt/start/editor) for
[VS Code and Grok Build](editors/vscode) (formerly Cursor), [Zed](editors/zed),
[Neovim](editors/neovim) and [Helix](editors/helix), and `flowt lsp` is a language
server for other editors.

## Errors

Errors are written for a person, with a fix when there is an obvious one:

```
E0202 barn.flowt line 4
    print label
          ^^^^^
label only gets a value if the "if" on line 2 is true, so it may be missing here.
Fix: store a starting value in label before line 2, or add an "else" that stores one.
```

A program that stops while running, because a number grew too large or a list
has no item at some position, shows the same kind of error.

## The compiler

Written in Flowt. Something has to build the first one, so
[`compiler/starter.tar.gz`](compiler/starter.tar.gz) has an earlier compiler,
already translated for clang. `./build.sh` builds that, uses it to build the
compiler, and lets the new compiler build itself.

Until version 0.4.0 the compiler was written in Rust. That one is still in
the [history](https://github.com/ahutlet/flowt/tree/v0.4.0).

Each stage has its own files and its own data:

| Stage | In `compiler/` |
|---|---|
| Lexer | `lexer.flowt`, and `braces.flowt` for other languages |
| Header pass | `headers.flowt` |
| Parser | `parser.flowt`, `tree.flowt` |
| Type checker | `checker.flowt`, `check_*.flowt`, `types.flowt` |
| Ownership checker | `ownership.flowt`, `parallel.flowt` |
| Small steps | `lower.flowt`, `steps.flowt` |
| Range analysis and other optimizations | `ranges.flowt`, `inline.flowt`, `reuse.flowt`, `small_loops.flowt`, `positions.flowt` |
| LLVM IR | `llvm.flowt`, `llvm_*.flowt` |
| Formatter and outline | `format.flowt` |
| `flowt fix` | `fix.flowt`, and `habits.flowt` for what other languages write |
| Language server for editors | `language_server.flowt` |
| `flowt test` | `check_tests.flowt`, `testing.flowt` |

The library is in `library/`. Of its 123 functions 59 are written in Flowt. Behind
the others, and under every program, are about 7,000 lines of C in `runtime/`: memory,
lists, maps, threads, files, the network, JSON and the like.

## Tests

```sh
./test.sh
```

What runs them is a small tool in Rust, so this needs [Rust](https://rustup.rs) 1.88
or newer. The ones about `https://` need the program `openssl`.

Every example in the spec is a test, and so is every rule about what must be
rejected. Each program in `tests/` that runs is run three ways: as `flowt run`
does it, optimized, and under AddressSanitizer. Those with parallel loops also
run under ThreadSanitizer, and every loop that could be parallel has to print
the same when it is.

Other tests make their own programs. Some are full of lists and things that
move around, and have to give the same answers as a separate interpreter. Some
are full of math, to make sure that no check was removed that was needed. The
compiler is also fed thousands of damaged programs, and may never stop by
itself. It builds itself, and what comes out has to write the same code again.
Decimal printing is compared with Rust's on about 1.1 million numbers.

## How this was built

Flowt is written with Claude Code, and I direct it.

## Licence

Copyright © 2026 Alexander Hutlet. Flowt is free software under the MIT
licence: see [LICENSE](LICENSE). It brings [SQLite](runtime/sqlite) along, which
is in the public domain.
