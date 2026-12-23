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
  <br>
  <a href="SPEC.md"><img src="https://img.shields.io/badge/spec-v0.8-blue?style=for-the-badge" alt="Spec version"></a>
  <a href="SPEC.md#14-milestones"><img src="https://img.shields.io/badge/milestone-4%20of%207-blue?style=for-the-badge" alt="Milestone 4 of 7"></a>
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

There is more in [examples](examples), and the whole language is described in
[SPEC.md](SPEC.md).

## Status

Flowt is at an early stage and isn't ready for real work. Milestones 1 to 4
are done: numbers, text, `print`, `if`, loops, your own functions, lists,
things, and memory that is checked when the program is built. There is no way
to read input or files yet.

| Milestone | Adds | |
|---|---|---|
| 1. Hello | numbers, text, `print`, `if`, loops | done |
| 2. Functions | your own functions | done |
| 3. Data | lists, things, number sizes | done |
| 4. Memory | borrowing, `changing`, `take` and `give` | done |
| 5. Speed | benchmarks against C | next |
| 6. Agent benchmark | the same tasks in Flowt, Python and C | |
| 7. Tools | formatter, outline, editor support | |

## Building

Flowt needs [Rust](https://rustup.rs) 1.88 or newer to build, and `clang` to
make programs. It is tested on Linux (x86-64 and ARM) and macOS (ARM), with
clang 18 and newer. Avoid clang 23.1.0 to 23.1.7, which can get a division by
zero wrong in optimized programs.

```sh
cargo build --release
./target/release/flowt run examples/thermostat.flowt
```

| Command | Does |
|---|---|
| `flowt run file.flowt` | builds and runs |
| `flowt build file.flowt` | makes an optimized program in the current folder |
| `flowt check file.flowt` | looks for mistakes without building |

`--json` writes each error as one JSON object per line, for agents and
editors.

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

Written in Rust with no dependencies. Each stage has its own module and its
own data:

| Stage | Module |
|---|---|
| Lexer | `src/lexer.rs` |
| Header pass | `src/headers.rs` |
| Parser | `src/parser.rs` |
| Type checker | `src/checker.rs`, `src/checker/` |
| Ownership checker | `src/ownership.rs` |
| Optimizer IR | `src/lower.rs`, `src/ir.rs` |
| LLVM IR | `src/llvm.rs` |
| Runtime library, in C | `runtime/flowt.c` |

## Tests

```sh
cargo test
```

Every example in the spec is a test, and so is every rule about what must be
rejected. Each program in `tests/` that runs is run three ways: as `flowt run`
does it, optimized, and under AddressSanitizer. Decimal printing is compared
with Rust's on about 1.1 million numbers, and the compiler is fed thousands of
damaged programs to check that it never crashes.

## How this was built

Flowt is written with Claude Code, and I direct it.

## Licence

Copyright © 2026 Alexander Hutlet. Flowt is free software under the MIT
licence: see [LICENSE](LICENSE).
