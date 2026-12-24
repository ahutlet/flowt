# What Flowt is

Flowt is a compiled systems language, designed for a new way of working: **an agent
writes the program, and a person reads it and decides.** That person may never have
learned to program. They should be able to open a Flowt file, follow most of it, and say
what to change.

```flowt
thing Coop
    name: Text
    eggs: List of Int

coops = [
    Coop(name: "Red barn", eggs: [40, 42, 39]),
    Coop(name: "Creek", eggs: [31, 24, 12]),
]
for coop in coops
    first = coop.eggs[0]
    last = coop.eggs[count of coop.eggs - 1]
    if last < first / 2
        print "Look at {coop.name}: from {first} eggs down to {last}."
```

```text
Look at Creek: from 31 eggs down to 12.
```

Programs are compiled to native code, there is no garbage collector, and mistakes with
memory are found before the program runs. In half of the [benchmarks](/inside/speed) Flowt is
within 10% of C.

![A chess game in the browser](/images/chess.png)

This chess game, with its rules, its engine and its web server, is
[written in Flowt](https://github.com/ahutlet/flowt/tree/main/examples/chess).
One command [installs Flowt](/start/install) and another one starts the game.

## Where to go from here

- **To try it,** [install Flowt](/start/install) and write
  [your first program](/start/first-program).
- **If you don't program,** [Reading Flowt](/read/reading) takes ten minutes and prepares you
  to direct an agent.
- **If you work with an agent,** teach it Flowt with [one command](/agents/skills).
- **If you program already,** see [Coming from another language](/start/other-languages), or
  the two-page [guide](/agents/guide) that agents get.

## Status

Flowt is experimental. It can already carry large programs: its own compiler is written in
Flowt, with about 28,000 lines. The language can still change between releases until version
1.0, and [Changes](/reference/changes) says what is different in each one.

It runs on Linux and on Macs, and on Windows inside WSL. If something is hard to read, please
[tell us](https://github.com/ahutlet/flowt/issues). That counts as a bug here.
