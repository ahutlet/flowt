# Missing and failing

Two things go wrong in every program: something isn't there, or something doesn't
work. Flowt makes both visible.

## What may not be there

A type with `or nothing` says that there may be no value. Look before you use it:

```flowt
to oldest of ages: List of Int returns Int or nothing
    if count of ages is 0, return nothing
    return largest of ages

found = oldest of [3, 7, 5]
if found is not nothing, print "The oldest is {found}."
print oldest of [] otherwise 0
```

```text
The oldest is 7.
0
```

Without the check, or an `otherwise`, the program doesn't build.

## What can fail

A function that `fails` gives a reason. Whoever calls it says what happens then:

```flowt
to half of number: Int returns Int or fails
    if number % 2 is 1, fail "{number} can't be halved."
    return number // 2

print half of 7 otherwise 0
for number in [8, 7, 6]
    result = half of number otherwise
        print "Sorry: {problem}"
        continue
    print result
```

```text
0
4
Sorry: 7 can't be halved.
3
```

After `otherwise` comes a value, or a block that ends with `continue`, `break`, `return`
or `fail`. If the result of the call isn't needed, the block can also just do something and go
on. In the block, `problem` is the reason.
`otherwise fail` passes it on, and at the top of a program that stops it and shows the
reason. A value of your own goes on instead:

```flowt
use files

page = contents of "notes.txt" otherwise "No notes yet."
print page
number = Int from "12 eggs" otherwise -1
print number
```

```text
No notes yet.
-1
```

When a program can't go on, it can say so to the person who started it:

```flowt
use input

if count of arguments is 0
    fail "Say which file to read, such as: read_eggs eggs.txt"
```

That sentence is all they see. When something goes wrong that nobody wrote a sentence
for, Flowt also shows the line in the program.

There are no hidden errors: you see in the code where something can go wrong, and
what the program does about it.
