# Start here

Flowt is a programming language for programs that an agent writes and a person
reads. This page takes about two minutes.

## 1. Install it

On Linux or a Mac, paste this into a terminal:

```sh
curl -fsSL https://raw.githubusercontent.com/ahutlet/flowt/main/install.sh | sh
```

It goes into `~/.flowt` and never asks for a password. Flowt uses `clang` to
build programs. If that is missing, the installer says how to get it.

You would rather not run a script from the internet? Take the file for your
computer from the [releases](https://github.com/ahutlet/flowt/releases), unpack
it, and start `flowt/bin/flowt`.

## 2. Play chess against it

```sh
cd ~/.flowt
flowt run examples/chess/chess.flowt
```

Open http://localhost:8090. The rules, the engine and the web server are all
written in Flowt. Ctrl+C in the terminal ends it.

## 3. Change how it thinks

Open `examples/chess/values.flowt` in any editor. It says what every piece and
every idea is worth, in hundredths of a pawn:

```flowt
public constant doubled_pawn = Score(middle: -10, end: -22)
```

Change a number, start the game again, and it plays differently.

## 4. Write something

Save this as `hens.flowt`:

```flowt
thing Hen
    name: Text
    eggs: Int

hens = [Hen(name: "Bella", eggs: 5), Hen(name: "Rosa", eggs: 7)]
for hen in hens
    if hen.eggs > 5, print "{hen.name} laid {hen.eggs} eggs."
```

```sh
flowt run hens.flowt
```

## With an agent

```sh
flowt skills
```

That teaches Claude Code, Codex, Cursor and others to write Flowt, and to explain
it to you. For any other agent, [guide.md](guide.md) is the whole language on two
pages. Ask for a program, read what your agent wrote, and tell it what to change.

[The book](https://ahutlet.github.io/flowt/) has much more, also for people who
have never programmed.
