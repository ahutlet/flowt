# Your first program

Make a file called `hens.flowt`, with any editor:

```flowt
# How many eggs each hen laid this week.
thing Hen
    name: Text
    eggs: Int

hens = [
    Hen(name: "Bella", eggs: 5),
    Hen(name: "Rosa", eggs: 7),
    Hen(name: "Ada", eggs: 2),
]

for hen in hens
    if hen.eggs > 4
        print "{hen.name} laid {hen.eggs} eggs."
    else
        print "{hen.name} only laid {hen.eggs}."
```

Run it with `flowt run hens.flowt`:

```text
Bella laid 5 eggs.
Rosa laid 7 eggs.
Ada only laid 2.
```

## What you see

- Lines that start with `#` are notes for people. The program skips them.
- `thing Hen` says what every hen has: a name and a number of eggs.
- `hens = [ ... ]` stores a list under the name `hens`.
- `for hen in hens` does the lines under it once for each hen. What belongs
  together is indented by four spaces.
- In a text, `{ }` puts a value into it.

## When something is wrong

Write `hen.egs` in one of the lines and run it again. Flowt says where it is and
what to do:

```text
E0233 hens.flowt line 14
        if hen.egs > 4
               ^^^
A Hen has no field called egs.
Fix: did you mean eggs?
```

A program with a mistake in it doesn't start, so nothing can go wrong this way.

## Other commands

`flowt fix hens.flowt` repairs what is only forgotten, and puts the file into the
usual format. `flowt check hens.flowt` looks for mistakes without running
anything. Later, `flowt test hens.flowt` can go through
[examples of what has to be true](/learn/tests).

Next: [Values and text](/learn/values), or let [an agent](/agents/skills) write
and [read along](/read/reading).
