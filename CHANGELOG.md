# Changes

## 0.1.1

- **`flowt skills`** teaches your agents Flowt: one skill for writing programs, and
  one for explaining them to someone who doesn't program.
- **A book:** [ahutlet.github.io/flowt](https://ahutlet.github.io/flowt/), with an
  introduction for people who have never programmed, and every function and error.
- **Tables:** the columns of numbers on several lines line up, and `flowt fmt` keeps
  them so.
- **Library:** `filled with 0 by 240` makes a list, `program_folder` finds the files
  that belong to a program, and `serve_sharing` answers visitors from tables that
  aren't copied.
- What a program printed goes out while it waits for a line of input.

## 0.1.0

The first release. Flowt is a compiled language that reads like instructions:
agents write it, and people can follow it.

- **Install:** `curl -fsSL https://raw.githubusercontent.com/ahutlet/flowt/main/install.sh | sh`
  on Linux or a Mac. Flowt needs `clang` 18 or newer to build programs.
- **Start with** [two minutes and a game of chess](https://github.com/ahutlet/flowt/blob/v0.1.0/docs/start.md).
- **The language:** lists, maps, sets, things, choices, functions for any type,
  values that may be missing, functions that can fail, loops on several cores,
  and C libraries. Memory is checked when a program is built.
- **The library:** text, files, input, sorting, random numbers, the clock, and
  web pages over `http://`.
- **The tools:** `run`, `build`, `check`, `fix`, `fmt` and `outline`, and an
  extension for VS Code in `editors/vscode`.

Tested on Linux (x86-64 and ARM) and on Intel Macs. The file for Macs with Apple
chips is built the same way, but nobody has tried it yet.

It is early: the language will still change.
