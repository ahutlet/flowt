# What Flowt is

Flowt is a programming language for a new way of working: **an agent writes the
program, and a person reads it and decides.** That person may never have learned
to program. They should be able to open a Flowt file, follow most of it, and say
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

Underneath, it is a real systems language. Programs are compiled to fast native
code, there is no garbage collector, and mistakes with memory are found before
the program runs. In half of our [speed tests](/inside/speed) it is within 10% of C.

![A chess game in the browser](/images/chess.png)

This chess game, with its rules, its engine and its web server, is
[written in Flowt](https://github.com/ahutlet/flowt/tree/main/examples/chess).
One command [installs Flowt](/start/install) and another one starts the game.

## Where to go from here

- **You want to try it:** [install it](/start/install), and write
  [your first program](/start/first-program).
- **You don't program:** [Reading Flowt](/read/reading) takes ten minutes, and
  then you can direct an agent.
- **You work with an agent:** teach it Flowt with [one command](/agents/skills).
- **You program already:** the [guide for agents](/agents/guide) is two pages long
  and works for people too.

## How finished it is

Flowt is young, and the language will still change. It runs on Linux and on Macs,
and on Windows inside WSL. Don't build something on it yet that other people
depend on. Do tell us [what is hard to read](https://github.com/ahutlet/flowt/issues):
that counts as a fault here.
