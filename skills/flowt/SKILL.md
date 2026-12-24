---
name: flowt
description: Write, run and repair programs in Flowt, a compiled language made for agents to write and people to read. Use it when a task mentions Flowt or a .flowt file, or when someone wants a program whose code they can follow themselves.
---

# Writing Flowt

Read [guide.md](guide.md) in this folder first. It is the whole language on two
pages. Flowt is new, so don't guess from other languages. Read
[library.md](library.md) as well if the program needs dates, JSON, tables, a
database, the network, logins, or other programs.

## How to work

1. Write the program into a file that ends in `.flowt`.
2. `flowt fix program.flowt` adds what is easy to forget, such as `use` lines,
   and shows the errors that are left.
3. Repair those. Each one has the line, what is wrong, and mostly a `Fix:` that
   says what to write. With `--json` they are one JSON object per line.
4. `flowt run program.flowt` builds and runs it. What comes after the file goes
   to the program. Run it before you say that it works, also with wrong input.
5. Write a `test` for each function that decides or works something out, with
   the examples that the person gave you, and do them with
   `flowt test program.flowt`. If a check isn't true, find out whether the
   program or the example is wrong. Never change a check only to make it pass.
6. `flowt build program.flowt` makes a fast program in this folder.

`flowt outline program.flowt` shows what is in a large file without the bodies.

## Libraries of other people

`flowt add github.com/someone/charts` says what a library is and what it uses, and then
asks. Show that to the person, and add it with `--yes` only after they agree. Say it
clearly if it has C or uses the network. Don't guess addresses: use one that the person
gave you, or that you have seen.

## Errors that `flowt fix` leaves to you

They are there because something may not do what you think:

- **`copy of`** for a thing, a list or a map. `cow = copy of cows[0]` is another
  cow. To change the one in the list, write `cows[0].age = 4`.
- **`changing`**. The function changes what you hand to it. Is that what you want?
- **`otherwise`**. The call can fail. Say what should happen then, for the person
  who uses the program.

## Write it for a person

Someone who has never programmed will read this and say what to change.

- Names are whole words that say what something is: `eggs_per_day`, not `epd`.
- One function does one thing, and its name and connectors read like a sentence:
  `to price of basket at rate`.
- Numbers and texts that a person may want to change are constants at the top.
- A comment says why, never what.

## If `flowt` isn't there

`curl -fsSL https://raw.githubusercontent.com/ahutlet/flowt/main/install.sh | sh`
installs it into `~/.flowt` on Linux or a Mac. It also needs `clang`. Ask the
person before you install anything.

More: https://ahutlet.github.io/flowt/
