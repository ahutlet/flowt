<h1 align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/logo-dark.png">
    <img src="docs/logo.png" alt="Flowt" width="360">
  </picture>
</h1>

<p align="center">A compiled systems language that reads like instructions</p>

<p align="center">
  <a href="https://github.com/ahutlet/flowt/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/ahutlet/flowt/ci.yml?branch=main&style=for-the-badge&label=CI" alt="CI status"></a>
  <a href="LICENSE"><img src="https://img.shields.io/github/license/ahutlet/flowt?style=for-the-badge" alt="Licence"></a>
  <a href="https://ahutlet.github.io/flowt/"><img src="https://img.shields.io/badge/book-read_it-0073fc?style=for-the-badge" alt="The book"></a>
  <br>
  <a href="https://github.com/ahutlet/flowt/releases"><img src="https://img.shields.io/github/v/release/ahutlet/flowt?style=for-the-badge&label=release" alt="Newest release"></a>
  <a href="SPEC.md"><img src="https://img.shields.io/badge/dynamic/regex?url=https%3A%2F%2Fraw.githubusercontent.com%2Fahutlet%2Fflowt%2Fmain%2FSPEC.md&search=language%20spec%2C%20(v%5B0-9.%5D%2B)&replace=%241&label=spec&style=for-the-badge&color=blue" alt="Spec version"></a>
  <a href="https://github.com/ahutlet/flowt/commits/main"><img src="https://img.shields.io/github/last-commit/ahutlet/flowt?style=for-the-badge" alt="Last commit"></a>
</p>

Flowt is a general-purpose systems language with native code, no garbage collector and
memory safety by default. It is designed for programs that agents write and people
direct: someone who has never programmed should be able to open a Flowt file, follow most
of it, and say what to change.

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

**[Read the book](https://ahutlet.github.io/flowt/)** to learn Flowt, or to learn how to read
it if you don't program. The [examples](examples) show complete programs, and
[SPEC.md](SPEC.md) describes the whole language.

## What it offers

- **Speed.** Programs are compiled to native code with LLVM, which Rust and Swift use too.
  Half of the [benchmarks](#speed) are within 10% of C.
- **Safety.** Mistakes with memory are found before a program runs. List positions and whole
  numbers that could grow too large are checked while it runs.
- **Nothing hidden.** Whether a value may be missing, a call may fail or a function changes
  what it gets is written where it happens, and can't be ignored by accident.
- **Several cores.** Loops can run in parallel. If their rounds could get in each other's
  way, the program doesn't build.
- **A library for everyday work.** Text, files, dates, math, JSON, databases with SQLite,
  web sites with templates and logins, web requests, emails, and options for the terminal.
- **Tools.** A formatter, tests, automatic fixes, a language server and support for five
  editors.
- **C in both directions.** Flowt can use C libraries, and C programs can use libraries
  written in Flowt.

## What has been built with it

| Program | Shows |
|---|---|
| [Its own compiler](compiler) | about 28,000 lines, which build themselves in about a minute |
| [Chess against the computer](examples/chess/chess.flowt) | the rules, an engine and a web server in 2,500 lines, with a page in the browser |
| [A guest book](examples/guest_book) | a whole site: templates, a database, a login for its owner, and a Dockerfile |
| [A web site for a farm](examples/web/farm_site.flowt) | the smallest useful site: pages, forms and data that several visitors change |
| [A small database](examples/farm_records.flowt) | records that are kept in a file |
| [A tool that searches files](examples/find_text.flowt) | folders, files and arguments |
| [A game in a window](examples/egg_catcher/egg_catcher.flowt) | a C library, SDL3, used from Flowt |

<p align="center"><img src="docs/chess.png" width="720" alt="A chess game in the browser, with what the engine thinks of each side"></p>

## Status

**Flowt is experimental.** It can already carry large programs, and its own compiler is one of
them. The language can still change between releases until version 1.0, and the
[changelog](CHANGELOG.md) says what changed.

It runs on Linux and on Macs, with x86-64 and ARM processors, and on Windows inside WSL.
Section 15 of the [spec](SPEC.md) describes what is planned.

## Installing

On Linux or a Mac:

```sh
curl -fsSL https://raw.githubusercontent.com/ahutlet/flowt/main/install.sh | sh
cd ~/.flowt && flowt run examples/chess/chess.flowt
```

Then open http://localhost:8090 to play. Flowt uses `clang` to build programs, and the
installer says how to get it if it is missing. The
[book](https://ahutlet.github.io/flowt/start/install) has more details, and the
[releases](https://github.com/ahutlet/flowt/releases) have the files for a manual installation.

To teach your agents Flowt, run `flowt skills` or `npx skills add ahutlet/flowt`. Both work for
Claude Code, Codex, Cursor and others. Claude Code also has a plugin:
`/plugin install flowt --marketplace ahutlet/flowt`.

## Commands

| Command | Does |
|---|---|
| `flowt run file.flowt` | builds and runs. What follows goes to the program |
| `flowt build file.flowt` | makes an optimized program in the current folder. With `--library` it makes a library for C programs |
| `flowt check file.flowt` | looks for mistakes without building |
| `flowt fmt file.flowt` | puts a file, or every file in a folder, into the one official format |
| `flowt fix file.flowt` | writes what is only forgotten into a file, such as a `use` line or parentheses, and much of what [other languages](https://ahutlet.github.io/flowt/start/other-languages) write differently |
| `flowt test` | does the tests in a file, or in every file of a folder |
| `flowt outline file.flowt` | shows what is in a file, without the bodies of its functions |
| `flowt add github.com/someone/charts` | puts a [library](https://ahutlet.github.io/flowt/learn/libraries) from somebody else beside your program, and says first what it is and what it uses. `flowt update` and `flowt remove` go with it |
| `flowt lsp` | helps an editor, which starts it by itself |
| `flowt skills` | teaches your agents Flowt |

With `--json`, errors come as one JSON object per line, for agents and editors. There are
extensions for [VS Code and Grok Build](editors/vscode) (formerly Cursor), [Zed](editors/zed),
[Neovim](editors/neovim) and [Helix](editors/helix), and the book says
[how to install them](https://ahutlet.github.io/flowt/start/editor). Other editors can use
`flowt lsp`.

## Errors

Every error says what is wrong, where, and usually how to fix it, in words that don't need
a background in programming:

```
E0202 barn.flowt line 4
    print label
          ^^^^^
label only gets a value if the "if" on line 2 is true, so it may be missing here.
Fix: store a starting value in label before line 2, or add an "else" that stores one.
```

A program that stops while it runs, because a number grew too large or a list has no item at
some position, shows the same kind of error.

## Speed

The same ten programs in Flowt and in C, both built by clang 23.1.5 with `-O3`, on an Intel
i5-1135G7. The target is to be within 10% of C.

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

Flowt checks every list position and every whole number that could grow too large, and C checks
neither. [benchmarks](benchmarks) has the programs and explains where the remaining time goes.

## Agents

Agents don't know Flowt from their training, so [50 small tasks](agents) measure how well they
learn it from a short [guide](docs/guide.md). Claude Haiku 5.5 solved all 50, and 47 of them at
the first try.

| Language | Solved | At the first try | Tokens per task |
|---|---|---|---|
| Python | 50 of 50 | 50 | 353 |
| C | 50 of 50 | 46 | 1,031 |
| Flowt | 50 of 50 | 47 | 3,590 |

About half of the tokens for Flowt are the guide itself, which an agent reads once. This was
measured before version 0.2.0.

Whether people can read the result is the other half. [Ten questions](docs/reading_test.md) test
that, for anyone who has never programmed.

## Building from source

The only requirement is clang 18 or newer:

```sh
./build.sh
./build/flowt run examples/thermostat.flowt
```

The compiler is written in Flowt. Something has to build the first one, so
[`compiler/starter.tar.gz`](compiler/starter.tar.gz) has an earlier compiler that is already
translated for clang. `./build.sh` builds that, uses it to build the compiler, and lets the new
compiler build itself.

Avoid clang 23.1.0 to 23.1.7, which can get a division by zero wrong in optimized programs.

## The compiler

Each stage has its own files and its own data:

| Stage | In `compiler/` |
|---|---|
| Lexer | `lexer.flowt`, and `braces.flowt` for other languages |
| Header pass | `headers.flowt` |
| Parser | `parser.flowt`, `tree.flowt` |
| Type checker | `checker.flowt`, `check_*.flowt`, `types.flowt` |
| Ownership checker | `ownership.flowt`, `parallel.flowt` |
| Small steps | `lower.flowt`, `steps.flowt` |
| Range analysis and other optimizations | `ranges.flowt`, `inline.flowt`, `reuse.flowt`, `small_loops.flowt`, `positions.flowt`, `in_place.flowt` |
| LLVM IR | `llvm.flowt`, `llvm_*.flowt` |
| The parts of the runtime in Flowt | `runtime_part.flowt` |
| Formatter and outline | `format.flowt` |
| `flowt fix` | `fix.flowt`, and `habits.flowt` for what other languages write |
| Language server for editors | `language_server.flowt` |
| `flowt test` | `check_tests.flowt`, `testing.flowt` |
| `flowt add` | `add.flowt`, `fetch_library.flowt`, `library_list.flowt` |

The library is in `library/`. Of its 238 functions 214 are written in Flowt. Behind
the others, and under every program, are about 5,700 lines of C. Each of them has a
[reason](runtime) to be in C.

Until version 0.4.0 the compiler was written in Rust. That version is in the
[history](https://github.com/ahutlet/flowt/tree/v0.4.0).

## Tests

```sh
./test.sh
```

The tool that runs the tests is written in Rust, so this needs [Rust](https://rustup.rs) 1.88 or
newer. The tests about `https://` need the program `openssl`.

- Every example in the spec and in the book is a test, and so is every rule about what must be
  rejected.
- Each test program runs three times: as `flowt run` does it, optimized, and under
  AddressSanitizer. Programs with parallel loops also run under ThreadSanitizer, and every loop
  that could be parallel has to give the same result when it is.
- Random programs about ownership, whole numbers and list positions are compared with separate
  interpreters.
- The compiler gets thousands of damaged programs and must never stop because of one. It also
  builds itself, and the result has to write exactly the same code again.

Every change is tested on Linux (x86-64 and ARM) and on an Intel Mac, with clang 18 and newer.
Macs with Apple silicon are tested from time to time.

## Contributing

Bug reports and questions are welcome as [issues](https://github.com/ahutlet/flowt/issues). That
includes any line or message that is hard to understand, which counts as a bug here.
[CONTRIBUTING.md](CONTRIBUTING.md) says how to change something, and
[Building and testing](https://ahutlet.github.io/flowt/inside/building) has the details.

Flowt is written with Claude Code, and I direct it.

## Licence

Copyright © 2026 Alexander Hutlet. Flowt is free software under the MIT
licence: see [LICENSE](LICENSE). It brings [SQLite](runtime/sqlite) along, which
is in the public domain.
