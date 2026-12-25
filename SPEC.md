# Flowt language spec, v0.34

Files end in `.flowt`.

**Purpose:** agents write most Flowt code, and a person decides what it should do. That person may never have learned a programming language. They should be able to open a Flowt file, follow most of it, and tell the agent what to change. Making a small change by hand should be possible too, but understanding comes first.

**Goal:** reads like instructions, runs like C. Native code, no garbage collector, memory-safe by default.

**Claim we are chasing:** normal Flowt code keeps up with well-written C. Not "always faster than C".

**Ambition:** Flowt is easy to read, but it is not a beginner or toy language. It is a general-purpose systems language that should eventually handle anything C, Rust or Go can: game engines, databases, servers, firmware, operating systems, and its own compiler. v0.1 of the compiler is small because we build in order, not because the language is meant to stay small.

## 1. What it looks like

```flowt
temps = [21.5, 26.0]
print "Average: {average of temps}"

for temp in temps
    if temp > 25, print "Too hot: {temp}"
```

Output:

```text
Average: 23.75
Too hot: 26.0
```

## 2. Design rules

When the spec doesn't answer a question, use these, in order:

1. A person who doesn't program should be able to follow the code.
2. Nothing expensive happens silently. No hidden copies.
3. One spelling for everything. No optional filler words.
4. Math stays math: `a * b + c`, never `a times b plus c`.
5. A word has to earn its place.
6. Simple things look simple, and complex things stay possible. Advanced features may add syntax, but never to programs that don't use them.
7. Never hit a wall. If safe Flowt can't express something, there is a clearly marked lower-level way to do it.

Code is read more often than it is written, and often by someone who didn't write it. When easy to read and easy to write pull apart, reading wins.

When a rule could be strict or loose, start strict. Loosening a rule later breaks no programs; tightening one does.

**Small language, large library.** Something goes into the language only when very different kinds of programs need it, because every addition is one more thing a reader has to know. Everything else goes in the library, as functions with names. Nothing is added for one kind of program.

**Tried on different programs.** As Flowt grows, it is used to build small versions of a file tool, a game, a database, a web server, a program for a microcontroller, and its own compiler. When a design suits only one of them, it is the wrong design.

## 3. Lines and blocks

- One statement per line. No semicolons.
- Blocks are indented by exactly 4 spaces. Tabs are an error, except inside text and comments.
- `#` starts a comment, except inside text.
- Inside `[ ]` or `( )`, a line may end after a comma or an opening bracket and go on below. Those lines are indented 4 spaces deeper than the line with the opening bracket, and a closing bracket at the start of a line lines up with it:

```flowt
prices = [
    1.25,
    3.5,
]
```

- A list of numbers on several lines, with as many of them on each, is a table. Its columns line up on the right, so its lines can start farther in. `flowt fmt` does that by itself:

```flowt
centre = [
    -20, -10,  -5,
    -10,   5,  10,
     -5,  10, 120,
]
```

- Statements at the top level run in order. Functions and things can be defined anywhere at the top level of the file.
- Only the main file may have top-level statements. A file brought in with `use` holds definitions only, so `use` never runs code.

Names are made of the letters `a` to `z`, digits and `_`. Values and functions start with a lowercase letter, types and things with an uppercase one.

## 4. Storing values

```flowt
x = 10 + 1

total = 0
for n in 1 to 10
    total = total + n
print total        # 55
```

- The first store creates the name. Later ones update it.
- A name keeps the same type for its whole life.
- Using a name before it has a value is an error. If a similar name exists, suggest it.
- Loop variables and borrowed parameters can't be stored into.

A name first stored inside a block belongs to that block and is gone after it. There is one exception, because it reads naturally: when an `if` has an `else` and every branch stores the name with the same type, the name lives on after the `if`.

```flowt
if temp > 25
    label = "hot"
else
    label = "fine"
print label
```

A branch that leaves with `break`, `continue`, `return` or `fail` doesn't count, since nothing after the `if` runs in that case. Using a name that some branch missed is an error that says where it was missed.

A new name can't hide an existing one, so a loop variable needs a name that isn't in use.

## 5. Comparing

`=` only ever stores. Equality uses `is` and `is not`:

```flowt
if x is 11, print "hello"
same = a is b
```

`==` and `!=` are errors with an automatic fix, and `flowt fmt` rewrites them.

- `is` on text compares the letters, not where they are stored. On lists and things it compares everything inside them.
- Comparing an `Int` with a `Float` works the same way as math on them: the `Int` becomes a `Float` first.
- Comparing two different kinds of value, such as a number and text, is an error.
- `<` and its relatives compare two numbers or two texts. Texts go by the numbers of their letters, which isn't always the order in a dictionary (section 20).

## 6. Types

| Type | Meaning |
|---|---|
| `Int` | 64-bit signed whole number |
| `Float` | 64-bit decimal |
| `Bool` | `true` or `false` |
| `Text` | UTF-8, can't be modified in place |
| `List of T` | growable list, counted from 0 |

Sized types: `Int8`, `Int16`, `Int32`, `UInt8`, `UInt16`, `UInt32`, `UInt64` and `Float32`, for when memory matters or a file or device needs them. There is no `Int64` or `Float64`, because `Int` and `Float` are those already.

- Types are inferred. They can be written with a colon where a name is first stored: `names: List of Text = []`. An empty list needs its type written.
- Mixing a whole number and a `Float` in math gives a `Float`. Mixing two different whole-number types is an error, and so is mixing a `Float32` with anything but another `Float32`. Convert one of them first.
- `-` can't make a `UInt` type negative, so `-x` on one is an error.
- `/` always gives a `Float`. `//` is whole-number division, truncating like C. `%` matches `//`. Both work on whole numbers only.
- Whole-number overflow stops the program with an error. The compiler should remove checks it can prove unnecessary.
- `//` and `%` by zero stop the program. `/` follows the usual rules for decimals, so `1 / 0` is `infinity`.
- List access is bounds-checked, with the same rule about removing checks.
- No fast-math by default. A multiplication and an addition are never done as one step either, so decimals come out the same on every machine.

**Storing across types.** A number written in the code takes the type that is expected, if it fits: `x: Float = 3` works, and so does `level + 1` when `level` is a `UInt8`. In a list, `[21, 21.5]` holds two `Float`s. A number that was calculated keeps its type, so an `Int` doesn't turn into a `Float` by being stored.

**Conversions** are written with the type's name:

```flowt
eggs = 30
print Float of eggs        # 30.0
print Int of 2.7           # 2
small = Int8 of (eggs * 4)
```

A decimal number that becomes a whole one loses the part after its point, the same way `//` does. A conversion whose result doesn't fit stops the program. Only numbers can be converted.

**Lists.** `temps[0]` is the first item, and `temps[count of temps - 1]` the last. A position that isn't in the list stops the program. It can have any whole-number type. All items have the same type. A list never gets more than 2^60 items, which no machine has the memory for, so the compiler knows that math with positions doesn't overflow.

**Writing numbers.** `12`, `2.5`, `1.5e9`, `1.5e-9`. A `Float` always has a digit on both sides of the point, so `.5` and `5.` are errors with a fix.

**Printing numbers.** Floats print in the shortest form that reads back exactly, always with a decimal point. From 0.00001 to just below 10,000,000,000,000,000 they print in full, and outside that range like `1.0e300`. The values that aren't ordinary numbers print as `infinity`, `-infinity` and `nan`.

**Text.** `{}` inserts any expression, including one that contains text. `{{` and `}}` print braces. `\n` is a new line, `\t` a tab, `\r` the carriage return that Windows puts before a new line, `\"` a quote and `\\` a backslash. Other escapes are errors. `+` on text is an error that suggests `{}`.

**Text of several lines** stands between `"""` and `"""`:

```flowt
name = "Bella"
letter = """
    Dear {name},

    thank you for the "best" eggs:
      - 5 on Monday
      - 7 on Tuesday
"""
print letter
```

- It starts on the line after the opening `"""`. Its lines are 4 spaces deeper than the line it starts on, and those spaces aren't part of it. More of them are.
- The closing `"""` stands on a line of its own, and lines up with the line that the text starts on. What needs the text can go on after it, such as `""" to "letter.txt"`.
- There is no line break after its last line. An empty line at the end adds one.
- `{}` and `\` work as in any text, and a quote needs no `\`. Braces that hold no value, as in `p { color: red; }`, are an error that `flowt fix` can mend.

**Decimals in text.** `{cost with 2 decimals}` shows a number with exactly that many digits after the point:

```flowt
cost = 1.4
print "That is ${cost with 2 decimals}."       # That is $1.40.
```

It rounds the number as Flowt would print it, and a half goes away from zero, so 0.125 becomes 0.13. The count is written in the code, from 0 to 20. This works only inside `{}`, because it changes how a number looks and not the number itself.

**Lists and things in text.** They look the way they are written in code, with quotes around any text in them:

```flowt
temps = [21.5, 26.0]
print temps                             # [21.5, 26.0]
print Reading(temp: 21.5, time: 0)      # Reading(temp: 21.5, time: 0)
print "Seen: {["hen", "cow"]}"          # Seen: ["hen", "cow"]
```

All of it is shown, however long it is.

## 7. Operators

Tightest first:

1. `.field`, `[index]`
2. function calls
3. unary `-`
4. `*` `/` `//` `%`
5. `+` `-`
6. `is` `is not` `is in` `is not in` `<` `>` `<=` `>=` (can't be chained)
7. `not`
8. `and`
9. `or`

So `count of temps + 1` means `(count of temps) + 1`.

Everything is worked out left to right. `and` and `or` stop as soon as the answer is known.

## 8. Control flow

```flowt
if temp > 25
    print "hot"
else if temp > 15
    print "nice"
else
    print "cold"

if temp > 25, print "hot"      # one action, no else
```

```flowt
for n in 1 to 10               # includes 10
for temp in temps
for letter in word             # a letter is a text too
while running
```

- `for temp in temps` goes through the items in order. To change the items, go through the positions instead: `for i in 0 to count of temps - 1`.
- `break` and `continue` work as usual.
- `match` goes through the shapes of a choice (section 19).
- Conditions must be `Bool`. A number or text is never "true enough".
- `1 to 10` only counts up. If the end is below the start, the loop runs zero times. Both ends are worked out once, before the loop starts. Ranges exist only in `for`.
- The action after the comma is a single store, `print`, call, `return`, `break` or `continue`.
- A line that works something out and does nothing with it is an error.
- A line that can never run, such as one after `break` in the same block, is an error.

## 9. Functions

```flowt
to warn about temp
    if temp > 25, print "Too hot: {temp}"

to area of width by height
    return width * height

warn about 26
print area of 3 by 4       # 12
```

The pattern is strict:

- `to NAME`, then the parameters.
- Each parameter follows a connector word. Only the first parameter may skip it.
- Connectors are reserved: `of about to from with in by into at`.
- A call must use the same connectors in the same order.
- Function names are unique. No overloading.
- An argument is a single value, a `.field`/`[index]` access, or something in parentheses. A negative number such as `-3` is a single value. Nested calls need parentheses: `count of (lines of file)`. Only `copy of` doesn't, because it takes a single value and so ends where that does: `add copy of name to changing names`.
- Math can come before another connector, which shows where it ends: `add n * 2 to changing list`. At the end of a call it would belong to the whole call, so there it needs parentheses: `area of 3 by (n - 1)`.
- `n * factorial of n - 1` in `factorial` itself would call it with the same `n` again and again, so that is an error which asks for the parentheses.
- `print` and `return` are statements, not functions. They take a whole expression, so `print area of 3 by 4` needs no parentheses.
- A function can have no parameters. Its name alone calls it.
- Functions are defined at the top level, not inside other blocks.
- Only a parameter that says `changing` or `take` can be stored into (section 11).
- A function sees only its parameters and the names it stores itself, not the ones outside. If it stores into a name that also exists outside and never uses it, that is an error, because it looks like it changes the one outside.

**Names shared with variables.** A variable may have the same name as a function whose first parameter follows a connector: `count = count of temps` is fine, because `count of` can only be the function. A function that takes its first value directly, such as `add` or `archive`, keeps its name to itself. Only the functions that `use` brings from the library make way: with `use lists`, `order = 3` is fine, and `order` is that value from then on.

**Functions only see what they are given.** They can't use names stored at the top level. Pass the value in.

The parser collects all function headers first, so it knows every pattern before parsing bodies.

**Returning.** `return value` ends a function with an answer, and `return` alone just ends it. A function either returns a value of one type on every path, or never returns one.

Types are optional in your own code. A function without them is compiled separately for each set of argument types. If it is never called, everything that doesn't depend on those types is still checked. `public` functions must state their types:

```flowt
public to area of width: Float by height: Float returns Float
    return width * height
```

A function's result type comes from its first `return`. A recursive function that calls itself before that must state it: `to power of base by n returns Int`.

```flowt
to factorial of n
    if n < 2, return 1
    return n * factorial of (n - 1)

print factorial of 20
```

Recursion that never ends stops the program with an error.

Built in for v0.1: `print`, `count of`, `sum of`, `average of`, `smallest of`, `largest of`, `root of` (square root), `add _ to changing _`, `remove at _ from changing _`, `copy of`. This set is always available and won't grow after v0.1. Later library functions come in with `use` (section 18), so a new one never breaks a program that doesn't use its part of the library.

- `count of` counts the items of a list. The four after it work on lists of numbers. `sum`, `smallest` and `largest` give the type of the items, and `average` always gives a decimal number.
- `add` puts a value at the end of a list. `remove at 0 from changing jobs` takes out the item at that position, and the ones after it move up. It also returns the item: `job = remove at 0 from changing jobs`. Its result can be left unused, because taking the item out is a reason to call it. The same goes for any call that changes something: `next changing number` can stand alone on a line, also if it returns the number.
- `average`, `smallest` and `largest` of an empty list stop the program with a clear error. The `sum of` one is 0.
- If one of the numbers in a list is `nan`, all four give `nan`.
- `root of` a negative number is `nan`.

## 10. Things

```flowt
thing Reading
    temp: Float
    time: Int

reading = Reading(temp: 21.5, time: 0)
reading.temp = 22.0
```

- A field can have any type, including a list or another thing. Its type is always written.
- All fields are named when creating a thing, in any order. Only a field with a usual value can be left out:

```flowt
thing Booking
    name: Text
    people: Int = 1
    wishes: List of Text = []
    note: Text or nothing = nothing

print Booking(name: "Ola", people: 2)
```

- A usual value is made of the same things as a constant (section 19), and can be a map too. It can't call the program's own functions. Text and lists in it that belong to a constant need `copy of`.
- It is worked out again for each thing, so two of them never share a list. Its names mean what they mean in the file of the thing, and not where the thing is made.
- A thing whose fields all have one is made with `Settings()`. The fields of a shape (section 19) can have usual values too.
- Reading JSON or a database doesn't use them. There a missing field stays an error, because it may be a mistake in what was read.
- A thing can contain another one of its own type where that one may be missing, or in a list:

```flowt
thing Person
    name: Text
    mother: Person or nothing = nothing

ann = Person(name: "Ann", mother: Person(name: "Bea"))
if ann.mother is not nothing, print ann.mother.name
```

- One that always needs another one inside could never be made, so that is an error. It has one owner like any other field: `rest = give chain.next` takes it out.
- `list[i] = value` stores into a list the same way `reading.temp = 22.0` stores into a thing. They combine: `farm.barns[2].name = "North"`.
- A thing can hold up to 16 KB directly. What its lists and texts hold doesn't count, and neither does another thing of its own type.
- How a thing is laid out in memory is not promised.

## 11. Memory

No garbage collector and no lifetime annotations.

**Functions borrow by default.** They can look but not change or keep:

```flowt
print average of temps
print count of temps       # still fine
```

**`changing` lets a function modify the caller's value.** It appears in both places:

```flowt
to reset with changing reading
    reading.temp = 0.0

reset with changing reading
```

Built-in functions follow the same rule: `add 21.5 to changing temps`.

While a call changes one part of a thing, it can use the others:

```flowt
thing Farm
    hens: List of Text = ["Berta"]
    eggs: List of Int = [2, 3]

to name_eggs changing hens: List of Text by eggs: List of Int
    add "a hen with {sum of eggs} eggs" to changing hens

farm = Farm()
name_eggs changing farm.hens by farm.eggs
print farm.hens
```

**`take` and `give` transfer ownership:**

```flowt
to archive take log
    print "Saved {count of log} readings"

archive give temps
print count of temps       # error: you gave temps away on the line above
```

Rules:

- Numbers, `Bool` and things made only of those are copied freely. In a call they go in as a copy, unless it says `changing`.
- For lists, text and things containing them, storing an existing value needs an explicit choice: `b = give a` or `b = copy of a`. Plain `b = a` is an error that offers both.
- New values, such as call results and written lists, move automatically: `archive [21.5, 26.0]`. So does returning a local value, or a field of one.
- `give` only goes where something takes the value: a `take` parameter, `add`, a name, a field or an item of a list. Anywhere else it is an error.
- A `take` parameter belongs to the function, so the function can change it, keep it, return it or give it on.
- A borrowed value can't be returned, or stored in a thing, list or name.
- While a value is being changed, nothing else can use it. One call can't receive the same value as `changing` and in any other way, except as a copy. Separate fields of a thing are separate values, so one call can change one of them and use another. A field and the thing it is in are not, and neither are two items of a list, because Flowt can't always tell whether they are the same one.
- A call with `changing` is a whole line, or everything after `=`, `print` or `return`. In the middle of a line, a change would be easy to miss.
- A list can't be changed while a `for` loop is going through it. This applies from milestone 3, because it keeps memory safe.
- What you gave away is empty until you store a new value in it. Then it is usable again.
- A field can be given away like a name. Until it has a new value, nothing can use the whole thing.
- Nothing can be left empty where someone still counts on it. A loop has to fill what it gave away before it goes round again, and a function has to fill what it got as `changing` before it ends.
- If a value is given away in one branch, it counts as given away afterwards. Giving one away after `and` or `or`, which may not run, is an error.
- An item of a list can't be given away, because a list has no empty places. Use `copy of`, or take it out with `remove at`.
- `give` on something that is copied freely is an error, since there is nothing to give up. Inside a function without written types it is allowed, because the same code may also run with lists.
- Values are freed at the end of their block. Plain memory may be freed earlier.

So a function can hand over something the caller lent it, as long as it leaves something in its place:

```flowt
to emptied of changing log: List of Float returns List of Float
    old = give log
    log = []
    return old
```

If the compiler can't prove something is safe, it rejects the program and suggests a fix. It never guesses.

## 12. Errors

Written for a person, with a fix whenever there is an obvious one:

```text
E0301 barn.flowt line 5
    print count of temps
                   ^^^^^
You gave temps away on line 4, so you can't use it here.
Fix: use "archive copy of temps" on line 4.
```

`--json` gives the same information as one compact JSON object per line: code, file, line, column, length, message, fix. Columns count characters, starting at 1.

Error codes never change meaning:

| Codes | About |
|---|---|
| E01.. | how the code is written |
| E02.. | names and types |
| E03.. | ownership |
| E09.. | errors that stop a running program |

An error in a running program looks the same as one from the compiler. It goes to stderr, and the program exits with status 2. Only a sentence that the program itself ends with stands alone (section 17). When the compiler finds an error, `flowt` exits with status 1.

Passing a fresh value, such as `copy of temps`, to a `take` parameter doesn't need `give`.

## 13. Compiler

Written in Flowt, in `compiler/`. Until 0.4.0 it was in Rust. The stages are lexer, header pass, parser, type checker, ownership checker, optimizer IR, LLVM IR and native binary.

- Emit textual LLVM IR and pass it to `clang`. Don't bind to the LLVM libraries yet.
- Borrowed parameters should carry `readonly` and `changing` ones `noalias`, but only where the ownership checker guarantees it. A wrong attribute is a miscompile.
- The library is written in Flowt, in files that come with the compiler. What needs the system, or would be slow in Flowt, is a function in C behind it, which knows how Flowt keeps its values.
- The runtime is about 5,700 lines of C that come with the compiler, and are built by the same `clang` as the program. What is in C has a reason to be, which stands in `runtime/README.md`. Everything that stops a program goes through one function in it, which a system without an OS can replace.

Commands:

| Command | Does |
|---|---|
| `flowt run file` | builds and runs. Anything after the file goes to the program |
| `flowt build file` | makes an optimized binary, or with `--library` a library for C programs (section 23) |
| `flowt check file` | errors only |
| `flowt fmt file` | the one official format, for files and whole folders |
| `flowt fix file` | writes into the file what its errors say to write, where they say it exactly |
| `flowt test` | does the tests in a file with the ones that it uses, or in a folder (section 24) |
| `flowt outline file` | headers, constants and things only, no bodies |
| `flowt lsp` | a language server for editors: mistakes, fixes, formatting, the outline, and what a word means |
| `flowt skills` | puts skills about Flowt where Claude Code, Codex, Cursor and other agents find them |

**`flowt fix`** is for what an agent forgets and the compiler knows: a `use` line, the "of" in `count of hens`, parentheses around a call inside a call, `copy of` before a text, `give` for what isn't needed any more, a name with a capital letter, or `x += 1`. It also writes what other languages write differently, such as `def`, `len(names)` or `{"Ann": 41}`, if that can only be meant in one way. It tries each change, keeps it only if the error is gone and nothing worse comes of it, and formats the file. The words are then in the program like any others, so whoever reads it still sees them. It says which lines it changed, and shows the errors that are left.

It leaves an error alone if that can mean that the author is wrong about what the program does. In many languages `cow = cows[0]` is the same cow under another name, so a copy that nobody asked for would hide a mistake. Whether a function changes what it gets, and what happens when a call fails, are also for the author to know. So copies of things and lists, `changing` (except for `add` and `remove`) and `otherwise` are never written for them.

**The official format** has one space around every operator and after every comma, none inside brackets, and comments that start with `# `. There is one empty line at most, and one before and after each function, thing, choice and test. An `if` with one action goes on one line if it has no `else`, no `otherwise` and no comment inside, and the line isn't longer than 80 letters. A longer one gets a block. `==` and `!=` become `is` and `is not`, and a `use` that nothing needs goes. Everything else stays as it was written. `flowt fmt --check` changes nothing and only says which files aren't formatted, and `flowt fmt -` turns the input into the output, for editors.

## 14. Milestones

Finish each one before starting the next.

1. **Hello:** numbers, text, storing, `copy of` for text, `print`, `if`, loops, to a native binary.
2. **Functions:** headers, connectors, inference, recursion.
3. **Data:** lists, things, sized types, conversions, built-ins. The section 1 program runs.
4. **Memory:** all of section 11. Every rule has a passing test and a rejected test. Tests run clean under AddressSanitizer.
5. **Speed:** n-body, spectral norm and a sort, and since then seven more programs, against C built with `clang -O3`. Publish the results even when Flowt loses. Target: within 10%.
6. **Missing values and errors:** a value that may not be there, and functions that can fail. Neither can be ignored by accident.
7. **Text, input and files:** the letters of a text, taking text apart and joining it, numbers from text, input, files, the clock, and what the program was started with. These are the first library functions, so this includes `use` for the library. Built with it: a file tool.
8. **Choice types:** a value that is one of several shapes, `match`, and constants that every function can see. Built with it: a small game in the terminal.
9. **Maps and any type:** things and functions that work with any type and say what they need from it, and maps and sets, which are built in like lists so that a value in a map can be used where it is. Built with it: a small database.
10. **Agent benchmark:** 50 small tasks in Flowt, Python and C, including tasks with input, text and files. Count total tokens to a working program, including the language guide and retries. Record which mistakes agents make most, and use that to improve the syntax. The Flowt guide must stay under about 2,000 tokens. What only some programs need, such as databases, is on a second page. Also give ten of the Flowt programs to someone who doesn't program and ask what each one does; what they get wrong counts as much as the token count.
11. **Larger programs:** functions as values, with their connectors written in their type so the parser knows the pattern, code in several files, and libraries. Built with it: the first stage of the Flowt compiler, the lexer, checked on every test program against the one that was in Rust then.
12. **Tools:** formatter, outline, VS Code highlighting and inline errors. The formatter decides when a one-action `if` goes on one line.
13. **Doing several things at once:** threads, `parallel` loops, waiting for slow things, and the network, with data races rejected by the compiler. Built with it: a web server.
14. **Calling C:** using C libraries, and being called from C, inside `unsafe` blocks where the compiler can't check. Built with it: a game with a window.

The rule in section 11 that text needs `copy of` or `give` applies from milestone 1, so no program that works early is rejected later.

## 15. Where it's going

Not part of milestones 1 to 14. Don't build these early, but don't make choices that block them.

**Large and fast programs**

- Shared behaviour across different things (interfaces)
- Functions that lend out part of a value, such as an entry in a map, without copying it
- Lists with a fixed size, kept inside a thing instead of in memory of their own
- Column layout for lists of things, SIMD, compile-time execution
- Shared ownership, for graphs and other structures with no single owner

**Systems work**

- The rest of `unsafe`: raw pointers, inline assembly
- Custom allocators, and running with no operating system or standard library
- ESP32 and other microcontrollers
- Windows without WSL. LLVM and a linker would then come along with Flowt, because clang is seldom there

**The runtime in Flowt**

What is under every program is still in C: about 5,700 lines, each with a reason in `runtime/README.md`. The goal is that Flowt can do everything that C is needed for, and then has its own runtime. A part moves when it gives the same answers as the one in C and is about as fast. In this order:

1. **Bytes of a text without a copy.** Done: `text_bytes of word` looks at the text itself while nobody changes one of the two. **Single bits.** Done (section 27).
2. **Text and numbers.** Done: cutting and finding text, whether bytes are text, and reading and showing numbers of every kind.
3. **Memory.** Done: asking for it, giving it back, and moving values in and out, only under `unsafe` (section 28). A list written with it is as fast as the one in C, and a thing says how it is copied and freed.
4. **What stays between two calls,** for a runtime only: what was read and isn't used yet, the start of random numbers, and what each thread has of its own.
5. **Lists, maps, sets and texts.** Done: sorting, and comparing, copying and showing lists, which the compiler writes for each type. JSON is done the same way. How lists grow, how maps find things and what frees them work with raw addresses, so they are the lowest layer and can stay in C.
6. **The system:** threads and what waits for them, the network, input, and stopping with an error. Done: what HTTP says before the body of a request or an answer. Its functions differ between systems, so Flowt has to know for which one it builds.

Clang, the system's own library and SQLite stay what they are.

**Proof it worked**

- The Flowt compiler, written in Flowt. Done: it builds itself, starting from an earlier one that is translated for clang already (`compiler/starter.tar.gz`).
- One large real program, such as a chess engine, database or small OS kernel

**What this means for the compiler now**

- Keep parsing, types, ownership and code generation as separate stages with their own data structures.
- Give the type system room for generics and choice types. Don't hard-code the built-in types throughout the compiler.
- Keep list and text operations in a runtime library where possible, so they can later be rewritten in Flowt.
- Don't assume a 64-bit desktop target outside the code generator.
- The ownership checker records which value each borrow came from, so functions that lend can be added.
- Reserve these words now: `async`, `wait`, `share`, `try`.
- When a shortcut would block something listed here, stop and ask.

## 16. Testing

- Every example in this spec is a test. An example that needs a later milestone is kept as a test marked with that milestone.
- Each test is a `.flowt` file with its expected output or expected error code.
- Every bug gets a test before it gets a fix.
- Never weaken a test or a safety rule to make something pass.

## 17. Missing values and failures

Two different things can go wrong, and they look different:

- A value **may be missing**. That is normal: a name isn't in a list, a form has an empty line. Its type says `or nothing`.
- A function **can fail**. Something went wrong, and there is a reason: a file can't be read, an order is too large. Its header says `or fails`.

**Missing values.** `nothing` is what is there when no value is:

```flowt
to place of word: Text in words: List of Text returns Int or nothing
    for i in 0 to count of words - 1
        if words[i] is word, return i
    return nothing

animals = ["cow", "hen", "pig"]
found = place of "hen" in animals
if found is nothing
    print "There is no hen."
else
    print "The hen is at {found}."
```

- A value that may be missing can be stored, passed on and compared with `is`. Everything else needs a check first, such as math, `{}` or `<`.
- After a check with `is nothing` or `is not nothing`, the compiler knows which one it is. That holds for a name, or a field of one, until something is stored in it. It also works after `if found is nothing, return` and on the right of `and` and `or`. `if name is in ages` makes sure of `ages[name]` in the same way.
- Storing a value that is there counts as a check: after `found = 3`, `found + 1` works.
- It holds for an item of a list too, if its position is a number or a name: `rooms[0]`, or `rooms[i].guest`. It ends when that item, the list or the position gets a new value. An item at a position that takes some math, such as `rooms[i + 1]`, needs a name of its own first.
- A value is worked out before it is stored. If that can empty the place it goes into, the line is an error.
- An `Int` can go wherever an `Int or nothing` is expected.
- `or nothing` belongs to everything before it. A list with gaps in it is a `List of (Int or nothing)`.
- A function that can return `nothing` has to say so in its first line.
- Checking a value that can't be missing is an error. In a function without written types it is allowed, since another call may pass a value that can be missing.

**Functions that can fail.** `fail` ends the function with a reason, written for a person:

```flowt
to split of total: Int by people: Int returns Int or fails
    if people is 0, fail "There is nobody to split it with."
    return total // people
```

- A function with `fail` in it has to say `or fails`. If it returns no value, it says `returns nothing or fails`.
- A function says `or nothing` or `or fails`, not both.
- The line that calls it has to say what happens on failure. Without that, it is an error.
- A reason is a text for now. Reasons a program can tell apart come with choice types.

**`otherwise`** says what happens instead. It works the same way for a missing value and for a failure:

```flowt
seat = place of "goat" in animals otherwise 0       # use another value
half = split of 10 by 2 otherwise fail              # fail too, for the same reason
for people in 0 to 2
    each = split of 12 by people otherwise          # do something else
        print "Skipped: {problem}"
        continue
    print "{people} get {each} each."
```

- It comes right after the value or the call it is about. A call in the middle of a longer line gets parentheses and its own `otherwise`, or a line of its own before it.
- After it comes a value, or an action that leaves: `return`, `break`, `continue` or `fail`. A block after it has to end by leaving. When the call returns no value, the block may also just end, and the program goes on.
- An action or a block only goes on a line that stores, prints, returns or calls. Inside a longer line, or after `if`, `while` and `for`, only a value fits.
- What comes after it only runs when it is needed.
- `problem` is the reason of the failure. It only exists after an `otherwise`.
- `otherwise nothing` after a call that can fail turns the failure into a missing value.
- `otherwise fail` passes on the same reason. A missing value has none, so there it needs one: `otherwise fail "There is no goat."`
- It is worked out after everything else in the line, so `find of 3 otherwise 0` needs no parentheses.
- `fail` at the top level stops the program. With a reason after it, that sentence is all that is shown, because it was written for the person who runs the program: `fail "Say which file to read."` It goes to stderr, and the status is 2.
- `otherwise fail` at the top level passes on a reason from somewhere else, so it shows the line too. `flowt run --json` shows the line for both.

A number that is too large or a list position that isn't there still stops the program. Those are mistakes in the program, and not something to plan for.

`nothing`, `fail`, `fails`, `otherwise` and `problem` are reserved words.

## 18. Text, input and files

**`use`** brings in a part of the library:

```flowt
use files
use text

report = contents of "report.txt" otherwise fail
print "It has {count of (lines of report)} lines."
```

- The `use` lines come first in a file, one part to a line. So the top of a program shows what it touches.
- The parts for nearly every program are `files`, `input`, `lists` (sections 20 and 21), `math` (section 35), `random` (section 19), `text` and `time`. For more there are `json` (section 25), `database` (26), `network` (22), `codes`, `logins`, `programs` and `tables` (30 to 33), `shared` (34), `options` (36), `pages` (37), `email` (38) and `patterns` (39). They hold functions, and some also things. A file of one's own can be used too (section 21).
- A `use` that nothing in the file needs does no harm. Writing the same one twice is an error.
- Calling a library function without its `use` is an error that says which line to add.
- If a function, a thing, a constant or a value of your own has the name of one that a `use` brings in, yours is meant. So a new version of Flowt with more in its library never breaks a program.

**Text in the language itself.** Three things don't need a `use`, because every kind of program does them:

```flowt
word = "hello"
for letter in word
    print letter

if "ell" is in word, print "found"
if 3 is not in [1, 2], print "not there"

age = Int from "42" otherwise 0
```

- `for letter in word` goes through the letters. A letter is one Unicode character, and is a `Text` too. It belongs to the word, so keeping it needs `copy of`.
- Adding to the end of a text, `line = "{line}{letter}"`, doesn't copy what is already there.
- `is in` looks for a text in a text, or for an item in a list. `is not in` is the opposite. They stand where `is` does in section 7.
- `Int from line` reads a number that is written in a text, and fails if it isn't one: `"4o" isn't a whole number.` It works for every number type. The number has to be written the way Flowt writes it, with nothing around it. Only zeros before it are fine, so `"007"` is 7.

**`text`**

| Function | Gives |
|---|---|
| `length of word` | how many letters it has |
| `letters of word` | its letters, as a list |
| `lines of page` | its lines, without the ends of the lines |
| `words of line` | what is between the spaces |
| `parts of line by ","` | what is between the commas |
| `joined from names with ", "` | one text with all of them |
| `part of word from 0 to 2` | the letters at these positions, as far as there are any |
| `rest of word from 3` | the letters from this position on |
| `place of "x" in word` | the position of the first one, or nothing |
| `starts word with "un"` | `true` or `false` |
| `ends word with ".txt"` | `true` or `false` |
| `replace "a" with "b" in word` | a new text with every one replaced |
| `trimmed of line` | the same without spaces around it |
| `uppercase of word`, `lowercase of word` | the same in capital or small letters |
| `is_letter c`, `is_digit c` | whether this is one letter of any alphabet, or one digit from 0 to 9 |
| `unicode of c` | the number of the first letter, such as 97 for "a" |
| `letter from 97` | the letter with this number, or a failure |
| `repeated "-" by 20` | the same text 20 times |
| `left_aligned name in 10` | the text with spaces after it, up to 10 letters |
| `right_aligned name in 10` | the text with spaces before it, up to 10 letters |
| `text_bytes of word`, `text_from bytes` | a text as its bytes in UTF-8, a `List of UInt8`, and the way back, which fails if they aren't text |

**`files`**

| Function | Does |
|---|---|
| `contents of path` | gives all the text in a file, or fails |
| `save page to path` | makes a file with this text, or replaces what is in it in one step, or fails. Nobody ever sees half a file |
| `file_bytes of path`, `save_bytes list to path` | the same for files that aren't text. A byte is a number from 0 to 255, and the list is a `List of UInt8` |
| `append line to path`, `append_bytes list to path` | adds this text, or these bytes, to the end of a file, or fails |
| `files in folder`, `folders in folder` | gives the names in a folder, in order, or fails |
| `is_file at path`, `is_folder at path`, `is_link at path` | says whether there is one |
| `file_size of path` | gives its size in bytes, or fails |
| `changed_at path` | when somebody last wrote into it, as a `Time`, or fails |
| `copy_file from path to path`, `move_file from path to path` | does that, or fails |
| `delete_file at path` | deletes a file, or fails |
| `make_folder at path` | makes a folder and the ones it is in, or fails |
| `delete_folder at path` | deletes a folder with everything in it, or fails. It refuses the home folder and one that the program works in |
| `all_files in folder` | the names of all files in a folder and in the folders in it, such as `2026/hen.jpg`, or fails |
| `everything in folder` | the same with more about it: its `files`, `folders`, `links`, and what was `left_out` and why |
| `temporary_folder` | makes a new folder that nobody else can look into, or fails. Delete it with `delete_folder` when it isn't needed any more |
| `file_name of path`, `folder_of path`, `file_ending of path` | for `photos/hen.JPG`: `hen.JPG`, `photos` and `jpg` |
| `file_lines of path` | for the lines of a file that is too large to read at once, or fails. `next_from changing lines` gives the next one, or nothing after the last. It reads pipes too |
| `file_part of path from 0 by 1000` | some bytes of a large file, or fails |
| `program_folder` | gives the folder that the program itself is in, for files that belong to it |

- A path is a text, such as `"notes.txt"` or `"photos/2026/hen.jpg"`.
- Only `save` replaces what is in a file. `copy_file` and `move_file` fail if there is already something at the new place.
- `contents` fails if what is in the file isn't UTF-8 text. `file_lines` puts a sign in the place of such letters. If a file can't be read to its end, its lines end there, and `lines.trouble` says why.
- `all_files` fails if it can't look into one of the folders. `everything` goes on, and says what is missing. Pipes and devices are in neither, because reading one could wait for ever.
- With `flowt run`, `program_folder` is the folder of the program's `.flowt` file. For a program made with `flowt build`, it is the folder where that is.

**`input`**

| Function | Gives |
|---|---|
| `answer to "Name? "` | the line typed after this question, or nothing |
| `next_line` | the next line of the input, or nothing |
| `arguments` | what was written after the program's name, as a list |
| `setting "FARM_PASSWORD"` | an environment variable, or nothing. Passwords belong there, and never into the code |
| `show_problem line` | nothing, but shows a line on stderr, apart from what is printed |
| `end_program with 3` | nothing, and ends the program right there with this status. 0 says that all went well. It can stand under an `otherwise` like `fail` |

- `nothing` means that the input is at its end, so `line = next_line otherwise break` goes through all of it.
- What the program printed before goes out while it waits for a line, so a person or another program can answer it.
- `flowt run tool.flowt a b` starts the program with `a` and `b`.

**`time`**

| Function | Gives |
|---|---|
| `now` | the time on the clock here, as a `Time` |
| `date of time` | the date as text, like `2026-12-22` |
| `clock of time` | the time of day as text, like `09:05:00` |
| `seconds_since_1970` | the seconds since the start of 1970, for a time to store or compare |
| `time_from "2026-12-24 18:30"` | the time that a text says, or a failure |
| `world_time of time` | the way programs all over the world write it, like `2026-12-24T23:30:05Z`. `time_from` reads that too |
| `weekday of time`, `month_name of time` | `Thursday`, `December` |
| `in_days 21 from time`, `in_months 1 from time`, `in_seconds 90 from time` | so much later, or earlier for a number below zero |
| `days_from one to other`, `seconds_from one to other` | how long it is from one to the other |
| `seconds_at time`, `time_at seconds` | a time as the seconds since the start of 1970, and back |
| `seconds_running` | how long the program has been running, for measuring |
| `pause_seconds 0.5` | does nothing for that long |

A `Time` has the fields `year`, `month`, `day`, `hour`, `minute` and `second`. When clocks go back in autumn they show an hour twice, and in the second one `is_repeated` is true. `time_from "2026-11-01 01:30"` is the first one.

## 19. Choices and constants

**A choice** is a value that has one of several shapes:

```flowt
choice Payment
    Cash
        amount: Float
    Card
        amount: Float
        last_digits: Text
    Unpaid

payments = [Cash(amount: 5.0), Card(amount: 12.5, last_digits: "4021"), Unpaid]
```

- Each shape is on its own line, with its fields under it. A shape can have no fields.
- A value is made the way a thing is made: `Cash(amount: 5.0)`. A shape without fields is just its name: `Unpaid`. The type of all of them is `Payment`.
- Shapes, things and choices all have different names.
- Two choices can be compared with `is`, like things.
- A choice can contain itself, as long as one of its shapes doesn't need another one inside. That is how trees are written:

```flowt
choice Sum
    Number
        value: Float
    Plus
        left: Sum
        right: Sum

to value_of sum: Sum returns Float
    match sum
        Number, return sum.value
        Plus, return (value_of sum.left) + (value_of sum.right)

print value_of Plus(left: Number(value: 1.0), right: Number(value: 2.5))     # 3.5
```

**Which shape it is.** `payment is Cash` asks for the shape. It works like `is nothing`: after the check, the compiler knows the shape, and only then the fields of that shape can be used:

```flowt
payment = Card(amount: 12.5, last_digits: "4021")
if payment is Card and payment.amount > 10
    print "A large payment with card {payment.last_digits}."
```

What the compiler knows holds until something is stored in the value, with the same rules as in section 17.

**`match`** has something to do for every shape:

```flowt
to describe payment: Payment returns Text
    match payment
        Cash
            return "{payment.amount} in cash"
        Card
            return "{payment.amount} with card {payment.last_digits}"
        Unpaid
            return "not paid"
```

- Every shape has to be there. If one is missing, that is an error that names it, so adding a shape to a choice shows every place that has to deal with it.
- `else` as the last line stands for all other shapes.
- One block can be for several shapes: `Cash or Card`.
- One action can follow after a comma, as in `if`: `Unpaid, count = count + 1`.
- What `match` looks at is a name, a field or an item, because the lines under it use its fields.
- A name that every block stores lives on after the `match`, as after an `if` with an `else`.

**Constants** are values with a name that every function can see:

```flowt
constant tax = 0.13
constant weekend = ["Saturday", "Sunday"]

to with_tax of price: Float returns Float
    return price * (1 + tax)

print "{with_tax of 10.0 with 2 decimals}"       # 11.30
print "Sunday" is in weekend
```

- A constant is at the top level and never changes. It can't be given away.
- Its value is made of numbers, text, `true` and `false`, lists, things, choices, math, and constants above it. It can't call the program's own functions.
- No other name can hide it.

**`random`** is a part of the library, for `use random`:

| Function | Gives |
|---|---|
| `random from 1 to 6` | a whole number that nobody can predict, from 1 to 6 |
| `random_part` | a decimal number from 0 up to, but not including, 1 |
| `seed_random with 42` | nothing, but the numbers after it are the same every time |

## 20. Any type, maps and sets

**`any`** gives a name to a type that can be anything. It stands where the name is written for the first time:

```flowt
to last of list: List of any Item returns Item or nothing
    if count of list is 0, return nothing
    return copy of list[count of list - 1]

print last of [1, 2, 3] otherwise 0
print last of ["hen", "cow"] otherwise "none"
```

- A function like this is checked once by itself, for every type it can get, so a mistake in it is found where it is written and not where it is called.
- With a value of any type a function can do what works for all types: store, copy, give, print and compare with `is`.
- For more, the header says what it needs: `needs Item to compare` at its end allows `<`, `>`, `<=` and `>=`. Then it can only be called with numbers and text.
- A value that a function changes keeps the type that it was written with. So an `Int or nothing` is that for the function too, also while the compiler knows that something is there.
- `any` is for functions that say exactly what they take. Leaving a type out still works, and is shorter.

**Things and choices for any type** name it after `of`:

```flowt
thing Stack of any Item
    items: List of Item

to push take item: any Item into changing stack: Stack of Item
    add give item to changing stack.items

to pop from changing stack: Stack of any Item returns Item or nothing
    if count of stack.items is 0, return nothing
    return remove at (count of stack.items - 1) from changing stack.items

plates: Stack of Text = Stack(items: [])
push "blue" into changing plates
push "white" into changing plates
print pop from changing plates otherwise "none"
```

- `Stack of Int` is a type, like `List of Int`.
- With two of them, another connector comes before the second: `thing Pair of any First with any Second`, and `Pair of Int with Text`.

**Comparing text.** `<`, `>`, `<=` and `>=` compare two texts letter by letter, by the numbers that Unicode gives the letters. So `"cow" < "hen"`, and all capital letters come before the small ones.

**Two names in `for`.** The first is the position, or the key:

```flowt
animals = ["hen", "cow"]
for i, animal in animals
    print "{i}: {animal}"
```

**Maps** find a value by a key:

```flowt
prices = ["eggs": 0.4, "hay": 7.5]
prices["milk"] = 1.5
prices["hay"] = nothing

print prices["eggs"] otherwise 0.0
if prices["milk"] is not nothing
    print prices["milk"] * 2
if "hay" is not in prices, print "no hay"
for name, price in prices
    print "{name}: {price}"
```

- The type is `Map of Text to Float`. An empty one is `[]`, and needs its type written, like an empty list.
- `prices["eggs"]` may be missing, so its type is `Float or nothing`, with the same rules as in section 17.
- Storing a value adds the key or replaces what it had. Storing `nothing` takes the key out. The map keeps its own copy of a new key.
- `for` goes through a map in the order in which the keys were added. It gives the keys, or the keys and the values.
- `count of` counts the keys, and `is in` looks for a key.
- Any type can be a key, except maps, sets and what has them inside.
- Two maps are equal if they have the same keys with the same values, in any order.

**Sets** hold every value once:

```flowt
seen: Set of Text = ["hen", "cow"]
add "hen" to changing seen
print count of seen                 # 2
remove "cow" from changing seen
print seen                          # ["hen"]
```

- `add`, `count of`, `is in` and `for` work as with lists. `remove` takes the value itself, and it is fine if it isn't there.

**`lists`** is a part of the library, for `use lists`:

| Function | Gives |
|---|---|
| `sorted of list` | a new list, from the smallest to the largest |
| `sort changing list` | the same, without making a new list |
| `reversed of list` | a new list, from the last to the first |
| `position of "hen" in list` | where the first one is, or nothing |
| `items of list from 0 to 2` | the items at these positions, as far as there are any |
| `keys of map`, `values of map` | what is in a map, as a list |

`random` also has `random_item of list`, which is nothing for an empty list, and `shuffle changing list`.

## 21. Larger programs

**Functions as values.** A function can be handed to another function, by its name:

```flowt
use lists

thing Animal
    name: Text
    weight: Int

to weight_of animal: Animal returns Int
    return animal.weight

to is_heavy animal: Animal returns Bool
    return animal.weight > 100

animals = [Animal(name: "Bella", weight: 600), Animal(name: "Henry", weight: 2)]
print ordered of animals by weight_of
print filtered of animals by is_heavy
```

A function that takes one writes how it is called in the type, with the words that a call uses:

```flowt
to total of numbers: List of Int by change: (function of Int returns Int) returns Int
    sum = 0
    for number in numbers
        sum = sum + (change of number)
    return sum

to doubled n: Int returns Int
    return n * 2

print total of [1, 2, 3] by doubled     # 12
```

- The type is `function of Int with Text returns Bool`: each value it is called with after a connector, with `changing` or `take` if it does that, and what it returns. `or nothing` and `or fails` go at its end as usual. In the first line of a function and inside other types it needs ( ) around it.
- The connectors in the type are only for the calls here. The function itself can have others.
- A name is called like this only if its type is written, because that says where a call ends: `test: function of Int returns Bool = rule.test`.
- Everything else in the type has to be the same. A function without written types gets them from there.
- A function is copied freely. It can be in a list, a thing or a map, two can be compared with `is`, and showing one only says its type.
- It doesn't take any values along. What it needs, it is called with. Built-in functions, and those called with nothing, can't be values.

**Several files.** `use` also takes the name of a file:

```flowt
use "shapes.flowt"

print area of Box(width: 2.0, height: 3.0)
```

- The file is found from the folder of the one that uses it: `"parts/shapes.flowt"`, `"../shapes.flowt"`.
- Only what is `public` can be used from another file: `public to`, `public thing`, `public choice` and `public constant`. Everything else belongs to its own file, so two files can use the same names without getting in each other's way.
- What a file uses isn't passed on. Each file says itself what it needs.
- A public function, thing or constant can't need a type that isn't public.
- Only the program that is run does things. The files that it uses hold definitions.
- Two files can use each other, so the parts of a large program can be split up in any way. Their constants are worked out one file after the other, so those can't need each other in a circle.
- Two files that one file uses can't both have the same public name. That is an error. Flowt's own library makes way for them, as it does for the file itself.

**Libraries.** `use chess` can also be a library of one's own: `libraries/chess/chess.flowt` or `libraries/chess.flowt`, next to the program that is run. If Flowt has a part with that name, the one next to the program is meant. There is nothing to install. A library is a folder that is copied there, and the program works as long as that folder does. `flowt add` copies those of other people (section 29).

**More in `lists`:**

| Function | Gives |
|---|---|
| `filled with 0 by 240` | a list with the same value 240 times |
| `ordered of animals by weight_of` | a new list, in the order of what the function returns |
| `order changing animals by weight_of` | the same, in the list itself |
| `filtered of animals by is_heavy` | a new list of the items for which it returns true |
| `converted of animals by name_of` | a new list of what it returns for each item |

## 22. Doing several things at once

**`parallel for`** does the rounds of a loop at the same time, on several cores:

```flowt
to is_prime n: Int returns Bool
    d = 2
    while d * d <= n
        if n % d is 0, return false
        d = d + 1
    return n > 1

primes: List of Int = []
parallel for n in 1 to 100000
    if is_prime n, add n to changing primes
print count of primes                   # 9592
print primes[0]                         # 2
```

- It goes through a list or a range.
- A round can look at everything outside of the loop, and change nothing there. That would depend on which round comes first, so it is an error.
- A round can add to a list outside. What the rounds add is put there in the order of the rounds, when the loop is done. A round can't look at a list that the rounds add to.
- What rounds print also comes out in their order, and each round has its own random numbers, which only depend on the seed. So a loop gives the same result as every time before, and apart from random numbers also the same as without `parallel`.
- If rounds stop with an error, the first of them is the one that is shown, after everything that the rounds before it print.
- `continue` ends a round. `break`, `return` and `fail` would leave the loop, so they are errors. If a round stops the program, all of it stops.
- A parallel loop inside a round does its own rounds one after the other. Only `serve` has threads of its own there too.
- There are at least 16 threads, and one for each core if there are more cores. So a loop also helps when its rounds wait for something slow, such as pages from the network. The environment variable `FLOWT_THREADS` can ask for another number.

**`network`** is a part of the library for web pages, and for talking to other programs:

```flowt
use network

to respond to request: Request returns Response
    if request.path is "/", return web_page of "<h1>Hello</h1>"
    return plain_page of "There is no such page." with 404

serve at "localhost:8080" by respond otherwise fail
```

| Function | Does |
|---|---|
| `serve at address by respond` | answers everyone who asks, several at the same time. It fails if it can't start, and ends when the program is told to end |
| `serve_sharing tables at address by respond` | the same as `serve` with something that all answers look at and none can change. It isn't copied for each answer |
| `serve_with changing farm at address by respond` | the same with something that the answers can change. They come one after the other |
| `fetch from "https://..."` | asks for a page and gives the `Response`, or a failure. If the page has moved, it goes where it is now |
| `fetch_bytes from "https://..."` | the same for what isn't text, such as a picture. It gives a `List of UInt8` |
| `send_request "POST" to address with headers with body` | sends a request of any kind. The answer comes as it is, also if the page has moved |
| `answer_for WebRequest(address: ..., method: "PUT", bytes: ...)` | the same with everything that can be said about a request, also for what isn't text |
| `form_body of fields` | a map the way a form sends it, such as `name=Bella&age=4`, for the body of a request. That needs the header `"Content-Type": "application/x-www-form-urlencoded"` |
| `web_page of html` | a `Response` with a web page. `use pages` makes one from a file (section 37) |
| `json_page of value` | one with any value as JSON |
| `plain_page of text with 404` | one with plain text and a status |
| `redirect to "/"` | one that sends the browser to another page |
| `file_page of path in folder` | one with a file, such as a picture or a film. It never leaves the folder, whatever the visitor asks for. For a folder it is the `index.html` in it |
| `escaped of text` | text that can go into a web page, whatever is in it |
| `encoded of text` | text that can go into a web address, such as `red%20hens` |
| `form of request` | the fields of a form that was sent, by their names |
| `values_for "day" in request` | everything that was sent for one field, where several can be ticked. `form` has the last one |
| `uploads of request` | the files that came with a form, each an `Upload` with `field`, `name`, `kind` and `bytes` |
| `is_picture upload` | whether an upload really is a PNG, JPEG, GIF or WebP, with the right end of its name |
| `cookies of request` | what the browser kept for this site, by name |

- A `Request` has `method`, `path`, `query`, `headers`, `body` and `visitor`. A `Response` has `status`, `headers`, `body`, `bytes`, `file` and `cookies`. If `bytes` isn't nothing, that is sent and not the body. The names of headers that come in are in small letters.
- `file` is the path of a file to send, and `file_page` uses it. It goes out bit by bit, so it can be large. A browser can ask for a part of it, which films need, and when it already has the file it only learns that it is still the same.
- `request.visitor` is the address that a request comes from, such as `203.0.113.7`. If a program nearby is in front of this one and says in `X-Forwarded-For` who asks, it is that address. Everybody in one house can have the same one.
- `"localhost:8080"` is only for this computer. `"0.0.0.0:8080"` is for everyone who can reach it.
- There is room for 512 visitors at once, or for fewer where the system doesn't let a program have so many connections. When it is full, whoever waits longest without a request makes room, first in the house that has the most places. So nobody can keep the others out by only sitting there.
- **When the system tells the program to end,** such as after Ctrl+C or `docker stop`, nobody new comes in. Those who are being answered still get that, and then `serve` ends and the program goes on with the line after it. A visitor who stops in the middle of a request, or doesn't take the answer, is cut off after a few seconds. Only an answer that the program itself is still working on after 8 seconds ends all of it right there. What must not be lost belongs into a file or a database at once, and not after `serve`.
- A slow visitor never holds up the others. A slow answer takes one of 16 places: so many are worked on at the same time, or as many as the environment variable `FLOWT_THREADS` says. What takes long, such as sending emails, goes beside the site (below).
- A request can be up to 16 MB. Whoever sends more gets an answer that says so. If what it brings isn't text, `body` is empty and `bytes` has it.
- For uploads, the form on the page needs `method="post" enctype="multipart/form-data"`. The visitor chooses the name and the kind of a file, so both can be a lie. The name never has a folder in it.
- `add Cookie(name: "colour", value: "red", days: 365) to changing response.cookies` lets the browser keep something. With `days: 0` it is gone. Scripts can't read a cookie unless it says `scripts_can_read: true`, other sites can't send forms along with it, and if a program in front does `https://`, it never goes out without that.
- Because `serve_with` gives its answers one after the other, nothing they change needs protection.
- An answer that stops with an error, such as a position that isn't in its list, doesn't end the site. That visitor gets a page with the status 500, the program shows the error and what was asked for, and the others don't notice. With `serve_with`, the farm is then as it was before that visitor. What was already written to files or handed to C stays.
- For that, each answer of `serve_with` works on a copy of the farm. With 10,000 animals that takes about half a millisecond.
- Two things still end the site: C code that crashes, and an error in a function that C is calling.
- What several answers of `serve` or `serve_sharing` change together goes into a database, or into a `Shared` value (section 34).
- `serve` only does `http://`. A site that everyone can use needs a program in front of it that does `https://`.
- **Other work beside a site** is a second round of a parallel loop:

```flowt
use network
use shared
use time

to respond to request: Request with eggs: Shared of Int returns Response
    return plain_page of "{now_in eggs} eggs so far" with 200

to lay changing eggs: Int with more: Int
    eggs = eggs + more

eggs = shared_of 0
is_open = shared_of true
parallel for part in ["site", "hens"]
    if part is "site"
        serve_sharing eggs at "localhost:8080" by respond otherwise continue
        set is_open to false
    while part is "hens" and now_in is_open
        change eggs with 1 by lay
        pause_seconds 0.1
print "There were {now_in eggs} eggs."
```

- To ask for `https://` addresses, a program uses libcurl, which nearly every system has. It is only needed once the program asks for one. Whoever can't prove that it is the right site is a failure, and there is no way to turn that off. For a certificate that the system doesn't know, the environment variable `FLOWT_CERTIFICATES` names a file with it.

A connection to another program is for everything that isn't a website:

```flowt
use network

database = connect to "localhost:6379" otherwise fail
send_line "PING" to database otherwise fail
print read_line from database otherwise fail
close database
```

| Function | Does |
|---|---|
| `connect to "localhost:6379"` | gives a `Connection`, or fails |
| `send_line line to connection` | sends a text and the end of the line |
| `send_text text to connection` | sends only the text |
| `send_bytes list to connection` | sends a `List of UInt8` |
| `read_line from connection` | waits for a line and gives it without its end |
| `read_bytes 4 from connection` | waits for that many bytes |
| `is_open connection` | whether something can still come |
| `close connection` | ends it |

- Reading fails when the other side ends the connection, and after 30 seconds without anything. Then `is_open` tells the two apart, and nothing that came is lost.
- A connection that was closed is a failure and never another connection, also in a copy of it.

`pause_seconds 0.5`, in `time`, does nothing for that long.

## 23. Calling C, and being called from it

**`foreign`** describes functions in a library that is written in C:

```flowt
foreign "m"
    to cosine of angle: Float returns Float as cos
    to power of base: Float by exponent: Float returns Float as pow

to height at angle: Float returns Float
    unsafe
        return power of (cosine of angle) by 2.0

print height at 0.0                     # 1.0
```

- After `foreign` comes the name of the library, as the system has it: `"SDL3"` for `libSDL3`. Without a name the functions are in the library of C itself. A name that ends in `.c` is a file with C code, which is built together with the program: `foreign "helper.c"`.
- Under it, each function has a line like the first line of one in Flowt. `as` gives its name in C, if that is another one.
- Every parameter needs a type, and C can't `take` a value or return a failure. A result that doesn't matter can be left out.
- Flowt can't check that these lines are right, or what C does. So a function in C can only be called under **`unsafe`**. What a name gets there is there after it too. An `unsafe` that calls nothing in C is an error, so the word always means something.
- It is best to keep `unsafe` in a small file that has functions in Flowt around it, such as [the window of the egg catcher](examples/egg_catcher/window.flowt).

What C gets:

| In Flowt | In C |
|---|---|
| `Int`, `Int32`, `UInt8`, ... | `int64_t`, `int32_t`, `uint8_t`, ... |
| `Float`, `Float32`, `Bool` | `double`, `float`, `bool` |
| `Text` | `const char *`, only until the function returns |
| `Handle` | any pointer. A program can only keep it and hand it back |
| `Text or nothing`, `Handle or nothing` | the same, with `NULL` for nothing |
| a thing with numbers, `Bool`s, handles and such things | a pointer to a `struct` with these fields |
| `List of Float32` and the like | a pointer to the first item. How many there are has to be told as well |
| `changing` before a number, a thing or a list | a pointer that C can write to |
| `(function of Int32 returns Bool)` | a pointer to a function, which C can call |

A function in C can return a number, a `Bool`, a `Handle` or a `Text`, and the last two also `or nothing`. A text is copied, and stays with C. For a pointer that can be `NULL`, always say `or nothing`.

**Libraries for C.** `flowt build --library barn.flowt` makes a library that C programs can use, such as `libbarn.so`, and `barn.h` to go with it. It has the public functions of that file, as `barn_total` and so on. C can call those with numbers, `Bool`s, handles, texts and things made of these. The header says which functions it can't call. A text that comes back is given to `free` in the end. What stops a Flowt program stops the C program too.

## 24. Tests

A test says what has to be true, with examples. It stands beside the functions that it is about:

```flowt
to price of eggs: Int at cents: Int returns Float or fails
    if eggs < 0, fail "There are no {eggs} eggs."
    return Float of (eggs * cents) / 100

test "a dozen eggs, and none"
    check price of 12 at 45 is 5.4
    check price of 0 at 45 is 0

test "fewer than none"
    check price of -1 at 45 fails

print price of 6 at 45 otherwise 0
```

`flowt test eggs.flowt` does the tests in a file and in the files that it uses, and `flowt test` does all of them in this folder. A test has only passed when its last line is done, so one that ends the program hasn't:

```
eggs.flowt
  passed  a dozen eggs, and none
  passed  fewer than none

All 2 tests passed.
```

- `test "name"` stands at the start of a line, and the lines under it do the test. They can be anything that a program does, and at least one of them is a `check`.
- `check` and what has to be true. If it isn't, the test ends there, and shows what it is instead:

```
E0911 eggs.flowt line 6
        check price of 12 at 45 is 5.4
              ^^^^^^^^^^^^^^^^^
This is 5.0, and not 5.4.
```

- `check price of -1 at 45 fails` is right if the call fails. `fails with "There are no -1 eggs."` also looks at the reason.
- In a `check`, a call that can fail needs no `otherwise`. If it fails, the test does too.
- `check a and b` is a check of each, so it says which of the two isn't true.
- Decimals that a `check` compares with `is` are the same if they only differ after about 12 digits. So `check 0.1 + 0.2 is 0.3` is right, although the sum is 0.30000000000000004. Decimals inside of a list or a thing have to be exactly the same.
- A test sees constants, functions and what it stores itself, and nothing of what the program does. It can't be inside of another block.
- Each test runs by itself, so one that stops with an error doesn't disturb the others. One that takes longer than 60 seconds has failed.
- `flowt run` and `flowt build` leave the tests out. Mistakes in them are found all the same.
- `test` and `check` are no reserved words. A program can still use them as names, but in a test a line that starts with `check` is always a check.
- `--json` writes one line for each test that failed, like an error with its name as `"test"`, and then `{"tests":2,"failed":0}`.

## 25. JSON and dates

**JSON** is the text that most programs on the web answer with, such as `{"name": "Bella", "legs": 4}`. The part `json` writes and reads it:

```flowt
use json

thing Animal
    name: Text
    legs: Int
    owner: Text or nothing

animals = [Animal(name: "Bella", legs: 4, owner: "Ines"), Animal(name: "Rosa", legs: 2, owner: nothing)]
page = json_of animals
print page

others: List of Animal = []
read_json page into changing others otherwise fail
print others[1].name

print text_at "0.owner" in page otherwise "nobody"
print whole_at "1.legs" in page otherwise 0
```

| Function | Does |
|---|---|
| `json_of value` | any value as JSON |
| `readable_json of value` | the same on several lines, for people |
| `read_json page into changing value` | reads JSON into a value that is there already, or fails |
| `text_at`, `number_at`, `whole_at`, `bool_at` | `text_at "days.0.name" in page` gives the text at that path, or a failure |
| `items_at path in page` | the items of the list there, each as JSON of its own |
| `names_at path in page` | the names of the fields there |
| `json_at path in page` | that part, as JSON |

- A thing has its fields by their names. `nothing` is `null`. A list and a set are a list, and a map is a thing with its keys as names. A shape of a choice without fields is its name, like `"Unpaid"`, and one with fields is `{"Cash": {"amount": 2.0}}`. A number like infinity, which JSON doesn't have, is `null`.
- When reading, `first_name` also finds `firstName`, `First-Name` and the like. Fields that the thing doesn't have are left out. Fields that aren't in the JSON stay as they were. The items of a list are new, so there only fields that can be `nothing` may be missing.
- Nothing is guessed: a number in quotes is a text, and 300 doesn't fit into a `UInt8`. The failure says where it is: `[1].legs is a text, and not a number.` If `read_json` fails, the value is as it was before.
- A path has the names of fields and the positions of items, with dots between them. An empty path is for all of it. A name that has a dot in it works too.

**Dates** are in the part `time`:

```flowt
use time

due = time_from "2026-12-24" otherwise fail
print weekday of due
print date of (in_days 21 from due)
print date of (in_months 2 from due)
new_year = time_from "2027-01-01" otherwise fail
print "{days_from due to new_year} days"
```

- A `Time` is what a clock here shows. `time_from` also understands `2026-12-24T18:30:05Z` and `+02:00` at the end, and turns that into the time here.
- `in_months 1` from 31 January is the last day of February.
- `in_days 1` is the same time on the next day, also when the clocks change that night. `in_seconds 86400` is 24 hours later, which can be another time of day.
- No date and no number stops a program. Years far beyond what anyone needs are cut to something sensible.

## 26. Databases

The part `database` keeps things in a file, with SQLite. What to do is written in SQL, the language that nearly all databases have:

```flowt
use database

thing Hen
    name: Text
    eggs: Int

farm = open_database at "farm.db" otherwise fail
run_sql "create table if not exists hens (name text, eggs integer)" in farm otherwise fail

bella = Hen(name: "Bella", eggs: 5)
run_sql_with bella by "insert into hens values (:name, :eggs)" in farm otherwise fail

hens: List of Hen = []
read_rows_with 4 by "select * from hens where eggs > ? order by name" in farm into changing hens otherwise fail
for hen in hens
    print "{hen.name}: {hen.eggs} eggs"
```

| Function | Does |
|---|---|
| `open_database at "farm.db"` | opens the file, or makes it, and gives a `Database`, or fails. `":memory:"` is one that is gone when the program ends |
| `run_sql words in farm` | does what the SQL says. It can have several statements |
| `run_sql_with values by words in farm` | the same for one statement, with values from outside |
| `read_rows words in farm into changing hens` | reads what a `select` gives |
| `read_rows_with values by words in farm into changing hens` | the same with values from outside |
| `last_id in farm` | the number of the row that was added last. Each answer of a site, and each round of a parallel loop, gets its own |
| `rows_changed in farm` | how many rows the last statement changed, added or deleted |
| `all_or_nothing in farm with seat by take_seat` | does several changes in a function. If it fails, none of them counts |
| `close_database farm` | closes it. At the end of a program that happens by itself |

- **Values never go into the SQL itself**, because a name like `'); drop table hens; --` would then be a part of it. In the SQL stands `:name` for the field with that name, of a thing or a map, or `?` for the next value. A single value fills a single `?`, and the items of a list or the fields of a thing fill several, in their order.
- With a list of things, `run_sql_with` does the statement for each of them. If one fails, none of them counts.
- When reading, the columns go into the fields with the same names, also `eggs_per_day` and `eggsPerDay`. Columns that the thing doesn't have are left out. A list gets all rows. Anything else gets the first one, and it is a failure if there is none, unless it can be `nothing`. A value that isn't a thing or a map gets the first column.
- Numbers, texts and `nothing` are what they are in SQL. A `Bool` is 0 or 1, a `List of UInt8` is a blob, and a shape of a choice without fields is its name. Everything else is a text with JSON (section 25).
- Nothing is guessed, as with JSON: `[2].eggs is a text, and not a number.` If reading fails, the value is as it was before.
- `all_or_nothing` is for changes that belong together. The function gets the database and one more value, such as `to take_seat in farm: Database with seat: Seat returns nothing or fails`. Meanwhile other threads that use the same `Database` wait. In SQL that is `begin`, `commit` and `rollback`, and `run_sql` can do these too.
- A number that is written as a text, such as `["least": "3"]`, stays a text. Where SQL calculates with it, `eggs * 2 > :least` is never true. A thing with an `Int` gives a number.
- On a site, all answers can share one `Database`, for example with `serve_sharing`. What an answer began and didn't finish is taken back, also if it stopped with an error, and what it opened is closed.
- Flowt brings SQLite along, and a program with a database has it inside, so it needs nothing from the computer. The first such program on a computer takes about 20 seconds longer to build. The result is kept in `~/.cache/flowt`, or in the folder that the environment variable `FLOWT_CACHE` names.

## 27. Bits

A computer keeps a whole number as 64 bits, and each of them is on or off. Formats, codes and random numbers work with them one by one. `use bits` has a function with a name for that, and no signs such as `&` or `<<`:

```flowt
use bits

both = shared_bits of 12 with 10
print both                              # 8
print moved_up 1 by 4                   # 16
print count_of_bits in 255              # 8
```

| Function | Does |
|---|---|
| `shared_bits of a with b` | those that are on in both |
| `all_bits of a with b` | those that are on in one of them, or in both |
| `different_bits of a with b` | those that are on in only one of them |
| `flipped_bits of a` | on becomes off, and off becomes on |
| `moved_up a by 3`, `moved_down a by 3` | each bit goes so many places up or down. What goes out is gone, and by 64 or more nothing is left |
| `turned a by 3` | the same upwards, but what goes out at the top comes in again at the bottom |
| `count_of_bits in a` | how many are on |
| `zeros_before a`, `zeros_after a` | how many are off before the first one that is on, or after the last one |
| `wrapped_sum`, `wrapped_difference`, `wrapped_product of a with b` | math that starts again at 0 when it gets too large, in place of stopping the program |
| `upper_product of a with b` | how often `wrapped_product` started again |
| `bits_of_whole n`, `whole_from_bits b` | an `Int` as its bits, and back |
| `bits_of_decimal x`, `decimal_from_bits b` | the same for a `Float` |

They work with `UInt64`. Each is one instruction of the computer, or very few.

## 28. Memory

Lists, maps and texts look after their memory themselves, and that is right for nearly every program. `use memory` is for building such things, like a list that works in a way of its own:

```flowt
use memory

thing Row of any Item
    room: Memory of Item
    size: Int = 0
    places: Int = 0
    copied by copy_row
    freed by free_row

to push take item: any Item into changing row: Row of Item
    unsafe
        if row.size is row.places
            row.places = row.places * 2 + 4
            resize changing row.room to row.places
        put give item into row.room at row.size
    row.size = row.size + 1

to item_at place: Int in row: Row of any Item returns Item or nothing
    if place < 0 or place >= row.size, return nothing
    unsafe
        return copy_at place in row.room

to copy_row old: Row of any Item returns Row of Item
    new: Row of Item = Row(room: Memory())
    for i in 0 to old.size - 1
        unsafe
            push (copy_at i in old.room) into changing new
    return new

to free_row changing old: Row of any Item
    unsafe
        for i in 0 to old.size - 1
            gone = taken from old.room at i
        resize changing old.room to 0

numbers: Row of Int = Row(room: Memory())
push 7 into changing numbers
push 9 into changing numbers
others = copy of numbers
push 11 into changing others
print item_at 1 in numbers otherwise 0  # 9
print item_at 2 in numbers otherwise 0  # 0
print item_at 2 in others otherwise 0   # 11
```

| Function | Does |
|---|---|
| `Memory()` | memory for values of one type, without any room yet. Its type is written: `room: Memory of Int` |
| `resize changing room to 100` | gives it room for so many values. Those that are in it stay. With 0 the memory goes back to the system |
| `put give item into room at 3` | moves a value into a place |
| `taken from room at 3` | moves it out again |
| `copy_at 3 in room` | gives a copy, and the value stays |
| `move_items in room from 3 to 4 by 10` | moves 10 values to other places, also if those overlap |

- Flowt can't check any of this: whether there is room at a place, whether something is in it, or whether the memory went back to the system already. So these can only be called under `unsafe` (section 23), and belong into a small file with safe functions around them. `FLOWT_SANITIZE=1 flowt run file` finds most mistakes.
- **`copied by` and `freed by`** come after the fields of a thing, each with the name of a function in the same program. Flowt calls the first for `copy of row`, and the second when nobody needs the row any more, also if it is inside of a list or another thing. After that it frees the other fields as usual.
- A thing with a `Memory` in it has to say both, because Flowt doesn't know what is in there. Any other thing can. The functions look like the two in the example: one returns a new thing, the other gets the old one as `changing`, and neither can fail.
- So the function that frees takes out every value, and then resizes the memory to 0. Nothing in it is freed by itself.
- `put` doesn't free what was in the place before, and after `taken` there is nothing in it.
- A copy of a `Memory` alone is the same memory, like a copy of a `Handle`.

## 29. Libraries from other people

`flowt add github.com/someone/charts` puts a library beside the program, and says first what it is:

```
charts 1.2.0, from github.com/someone/charts
  Its author says: Draws charts as pictures for web pages.
  800 lines of Flowt, no C, nothing unsafe
  It uses files. It doesn't use the network, email, databases or other programs.
  It needs colours 1.0.3, from github.com/someone/colours

Add both to this program? (yes or no)
```

| Command | Does |
|---|---|
| `flowt add github.com/someone/charts` | adds the newest version |
| `flowt add github.com/someone/charts 1.2.0` | adds exactly this one |
| `flowt add` | looks whether every library is still as it was added |
| `flowt update charts` | goes to the newest version, and says first what is different |
| `flowt remove charts` | takes it out again |

- The library is a folder in `libraries`, next to the program, and `use charts` finds it there (section 21). The commands work in the folder that they are started in. With `--yes` they don't ask, for agents and scripts.
- **The copy belongs to the program.** Building never uses the network, and a program works as long as its folder does, also if the library is gone from where it was.
- `libraries/list.txt` says for each library which version it is, where it is from, and the fingerprint of its files. People can read it, and Flowt compares the files with it.
- **Nothing from a library runs while it is added.** Only its files are copied: Flowt, C, and what tells people about it. A link, or a name that leads out of the folder, is an error.
- What a library uses comes from its code, and not from what its author says. C can do anything, so if there is some, Flowt says that and promises nothing else.
- **There is no central place.** An address is that of a folder in git, on any site that has `https://`. Nobody needs an account to use a library or to make one.
- A version has three numbers, such as 1.2.0, and is a tag in git: `v1.2.0`. If the first number is the same, the newer version can be used in place of the older one. The author promises that by the number.
- A program has one version of each library. If two libraries need different ones, it is the newer one if the first number is the same. Otherwise nothing is added, and the error names both.
- **To make a library,** put its folder in git: `charts.flowt` with the public functions, any other files it needs, a `README.md` whose first plain line says what it does, a `LICENSE`, and tests. What it needs itself is added to it with `flowt add` too. Then give it a version, such as `git tag v1.0.0`.
- The name of a library is the last part of its address. It has to be a name that `use` can have, and none that Flowt's own library has.
- This needs `git`, which is on nearly every computer with clang.

## 30. Codes

```flowt
use codes
use text

print fingerprint of (text_bytes of "hen")
print base64 of [72, 101, 110]          # SGVu
print hex of [0, 255]                   # 00ff
print from_base64 "SGVu" otherwise []   # [72, 101, 110]
print signature of (text_bytes of "3 hens") with "a key" is signature of (text_bytes of "4 hens") with "a key"
```

| Function | Gives |
|---|---|
| `fingerprint of bytes` | 64 digits that belong to these bytes alone (SHA-256) |
| `hex of bytes`, `from_hex text` | two digits for each byte, and the way back, which can fail |
| `base64 of bytes`, `from_base64 text` | four letters for three bytes, and the way back, which can fail |
| `secret_key` | 64 digits that nobody can guess. It fails if the system has none to give |
| `secret_bytes of 32` | the same as bytes |
| `signature of bytes with key` | 64 digits that only somebody with the key can make (HMAC-SHA256) |
| `locked bytes with key`, `unlocked bytes with key` | bytes that nobody can read or change without the key, and the way back. Both can fail |
| `is_same_secret a with b` | whether two secrets are the same, without telling by its time how much of them is |

- The numbers in `random` are for games. Whoever sees enough of them can work out the next ones.
- Locking is for what a program needs back later, such as the password for another site. It uses XChaCha20-Poly1305, so libsodium can open it with the SHA-256 of the key: the first 24 bytes are the nonce. A key comes from `secret_key`. Whoever loses it loses what is locked.
- A fingerprint is no way to store a password. Whoever has it can try billions of passwords a second.

## 31. Logins

```flowt
use logins
use network

thing Site
    key: SiteKey
    # What password_hash gave for the password.
    password: Text

to respond to request: Request with site: Site returns Response
    if request.path is "/login" and request.method is "POST"
        if not (may_sign_in "Alex" from request with site.key)
            return plain_page of "That was often. Try again in 15 minutes." with 429
        fields = form of request
        if not (password_fits (fields["password"] otherwise "") to site.password)
            return plain_page of "That isn't right." with 403
        response = redirect to "/"
        sign_in "Alex" in changing response with site.key
        return response
    name = signed_in_name of request with site.key
    if name is nothing
        return web_page of "<form method='post' action='/login'><input name='password' type='password'></form>"
    return web_page of "<h1>Hello {escaped of name}</h1>"

key = site_key at "site.key" otherwise fail
password = password_hash of "corn and oats" otherwise fail
serve_sharing Site(key: give key, password: give password) at "localhost:8080" by respond otherwise fail
```

| Function | Does |
|---|---|
| `password_hash of typed` | what to store in place of a password. It says nothing about it |
| `password_fits typed to stored` | whether this is the password |
| `site_key at "site.key"` | the key of a site from a file, which it makes the first time |
| `site_key_from text` | the same from a setting. It fails with less than 32 letters |
| `may_sign_in name from request with key` | whether this visitor may try a password now. Each time counts as a try |
| `sign_in name in changing response with key` | remembers for 30 days who this browser belongs to |
| `signed_in_name of request with key` | who sent this, or `nothing` |
| `signed_in_since of request with key` | since when, in seconds since 1970, or `nothing` |
| `sign_out changing response` | forgets it again |

- **A site never stores a password.** It stores what `password_hash` gives, with Argon2id. Trying one password takes 19 MB of memory and about a twentieth of a second, and that is on purpose.
- If there is nobody with that name, call `password_fits` with `""` as what is stored. It takes as long, so nobody finds out in that way who has a login.
- Who is signed in stands in a cookie that only the key of the site can make. Nothing has to be stored for it. Whoever has the key can sign in as anybody, so it doesn't belong into git. With a new key, everybody has to sign in again.
- Change things only for a `POST`. Other sites can lead a visitor to a page with a link. If one of them sends a form in their name, `signed_in_name` gives `nothing`: browsers say where a form comes from.
- `sign_out` makes the browser forget the login. Somebody who copied the cookie before could still use it, so after a stolen login sign out everywhere (below).
- **Nobody can try many passwords.** After 10 tries for one name, or 100 for all names, `may_sign_in` says no until the first ones are 15 minutes old. It counts for each address, so others can still sign in, and after `sign_in` the tries from there don't count any more. With `site_key at "site.key"` the tries stay in `site.key.tries`, so they still count after a restart. No name or address can be read in there. Somebody with very many addresses gets 10 tries with each.
- **To sign somebody out everywhere,** such as after a new password, store `seconds_since_1970` for that person, and take a login that is older for nobody: `if (signed_in_since of request with key otherwise 0) < member.logins_count_since`.

## 32. Other programs

```flowt
use programs

done = run_program "echo" with ["Hello from", "another program"] otherwise fail
if done.status is 0, print done.output

sorted_lines = finished of Program(name: "sort", input: "hen\ncow\n", seconds: 10.0) otherwise fail
print sorted_lines.output
```

| Function | Does |
|---|---|
| `run_program "git" with ["status"]` | starts a program, waits for its end, and gives a `Finished` with `status`, `output` and `errors` |
| `finished of Program(...)` | the same. A `Program` has a `name`, and can have `words`, `input`, the `folder` where it works, and `seconds` after which it is stopped |

- It fails if there is no such program, or if it took too long. If the program ran and wasn't happy, that is in its `status`: 0 if all went well.
- **No shell reads the words**, so `*`, `;` and `$` mean nothing in them, also if a stranger wrote them. Some programs read a word with a `-` before it as an option, so what a stranger wrote shouldn't come first.

## 33. Tables

```flowt
use tables

rows = rows_in "name,eggs\nHenry,3\n\"Bella, the cow\",0\n" otherwise fail
print rows[2][0]                        # Bella, the cow

for record in records_in "name;eggs\nHenry;3\n" otherwise []
    print "{record["name"] otherwise ""} has {record["eggs"] otherwise ""}"

print table_page of [["name", "note"], ["Zoë", "likes corn, and oats"]]
```

| Function | Gives |
|---|---|
| `rows_in page` | each row as a list of its fields, from a CSV file |
| `records_in page` | each row as a map, with the names from the first line |
| `table_page of rows` | the text of such a file |
| `record_page of records` | the same for rows that know their fields by name, with the names in the first line |

- Between the fields can be `,`, `;` or a tab. It is the one that the first line has most of.
- Every field is text. `Float from field` makes a number of it.
- Rows can have different lengths in `rows_in`. In `records_in`, fields that are missing at the end are empty, and more fields than names are a failure.
- A spreadsheet can take a field that starts with `=` for a formula. If strangers wrote what is in a table, that matters.

## 34. Values that are shared

Answers of a site come at the same time, and so do the rounds of a parallel loop. `use shared` is for what they change together:

```flowt
use network
use shared

to add_visit changing visits: Map of Text to Int with path: Text returns Int
    seen = (visits[path] otherwise 0) + 1
    visits[path] = seen
    return seen

to respond to request: Request with visits: Shared of Map of Text to Int returns Response
    seen = changed visits with request.path by add_visit
    return web_page of "You are visitor number {seen} of this page."

none: Map of Text to Int = []
serve_sharing (shared_of none) at "localhost:8080" by respond otherwise fail
```

| Function | Does |
|---|---|
| `shared_of value` | makes a `Shared` value, which starts with a copy of this one |
| `change visits with path by add_visit` | changes it with a function, which gets it as `changing`, and one more value |
| `changed visits with path by add_visit` | the same, and gives what the function returns |
| `set visits to value` | puts something else in its place |
| `now_in visits` | a copy of how it is now |

- A copy of a `Shared` value is still the same one. So it can be in a thing that every answer gets, and it is freed with the last copy.
- **Only one function at a time changes something shared,** and the others wait. So what it does can't get mixed up, and it should be quick: no waiting for the network in it.
- If the function stops with an error, nothing has changed. What was changed before an answer stops stays. The function can't be one that fails. It can return a `Bool` or `nothing` to say that it changed nothing.
- `print visits` is an error, because it would show how it is shared. `print now_in visits` shows what is in it.
- For that, a change in an answer works on a copy, like `serve_with`. Something large belongs into a database.
- A function that changes something shared can change another shared value, but not the same one again. That stops with an error.
- It is gone when the program ends. What has to stay belongs into a database or a file.

## 35. Math

```flowt
use math

print rounded of 2.5                    # 3
print nearest 0.05 to 2.47              # 2.45
print power of 2.0 by 10.0              # 1024.0
print absolute of -1.5                  # 1.5
print cosine of pi                      # -1.0
print degrees of (angle to 1.0 by 1.0)  # 45.0
```

| Function | Gives |
|---|---|
| `rounded of 2.5` | the nearest `Int`. A half goes away from zero |
| `rounded_down of 2.7`, `rounded_up of 2.1` | the next one below or above |
| `nearest 0.05 to price` | the nearest number with such steps, such as `0.01` for cents |
| `absolute of x`, `distance from 3 to 8` | a `Float` without its minus, and how far two `Int`s are from each other |
| `limited x from 0 to 10` | the value itself, or the end that it is beyond |
| `remainder of n by 7`, `common_divisor of 12 with 18` | what is left, never below zero, and the largest number that divides both |
| `power of x by y`, `exponential of x` | `x` to any power, and the number e to one |
| `logarithm of x by 10.0`, `natural_logarithm of x` | to which power the base has to go for `x` |
| `sine of a`, `cosine of a`, `tangent of a` | for an angle in radians |
| `arcsine of x`, `arccosine of x`, `arctangent of x` | the angle, in radians |
| `angle to right by up` | the angle of the way to a point, all around |
| `radians of 180.0`, `degrees of pi` | one from the other |
| `median of list`, `standard_deviation of list` | the one in the middle, and how far the numbers usually are from their average, for a `List of Float`. It is for a whole group, as `STDEV.P` in a spreadsheet |
| `is_number x` | `false` for `nan` and `infinity` |

- `pi` is a constant.
- **Every one of these comes out the same on every computer.** They are written in Flowt, and at most one step in the last digit away from the exact result, two for `angle`, and three for `logarithm` and `standard_deviation`.
- None of them stops the program. What doesn't fit in an `Int` becomes the largest or the lowest one, and what has no result is `nan`, such as the median of an empty list. `rounded of` something that is `nan` is 0.
- **Math after rounding needs ( ).** `rounded of price * 100` would round the price alone, and nobody would see it, so it is an error. Write `rounded of (price * 100)`, or `(rounded of price) * 100`.
- `nearest` takes a price as it is written: 1.005 is a little less than that in every computer, and still becomes 1.01.

## 36. Options

```flowt
use input
use options

thing Settings
    port: Int = 8080
    folder: Text = "public"
    is_quiet: Bool = false
    words: List of Text = []

settings = Settings()
read_options arguments into changing settings otherwise fail problem
if not settings.is_quiet, print "Port {settings.port}, folder {settings.folder}, words {settings.words}"
```

With `flowt run tool.flowt --port 9000 hens.txt`, the port is 9000 and the words are `["hens.txt"]`.

- **Each field is an option with its name:** `port` is `--port`, `output_file` is `--output-file`, and `is_quiet` is `--quiet`. The first value of a field is what counts without the option.
- The type of the field says what fits. `--port hen` fails with `--port needs a number, and "hen" isn't one.` A `Bool` needs no value, and `--no-quiet` turns it off. A list gets a value each time. A choice such as `VeryFast` is written `very-fast`.
- `--port 9000` and `--port=9000` are the same. After `--`, nothing is an option any more.
- What comes without an option goes into the field with the name `words`, a `List of Text`. Without such a field it is a failure.
- If it fails, nothing has changed. The reason names the options that there are, and `otherwise fail problem` shows only that sentence to whoever started the program.
- `options_text of Settings()` gives a text with a line for each option, for a program that wants to answer `--help`.

## 37. Pages

A page is easier to read and to change in a file of its own, with places for the values:

```html
<h1>{{title}}</h1>
{{for hen in hens}}
  <li class="{{hen.kind}}">{{hen.name}}: {{hen.eggs}} eggs</li>
{{else}}
  <p>There are no hens.</p>
{{end}}
```

```flowt
use network
use pages

thing Hen
    name: Text
    kind: Text
    eggs: Int

thing Farm
    title: Text
    hens: List of Hen

to respond to request: Request with farm: Farm returns Response
    page = page_from "pages/hens.html" with farm otherwise
        return plain_page of problem with 500
    return web_page of page

farm = Farm(title: "Our hens", hens: [Hen(name: "Bella", kind: "brown", eggs: 3)])
serve_sharing farm at "localhost:8080" by respond otherwise fail
```

| In the file | Does |
|---|---|
| `{{hen.name}}` | shows a value. `{{price with 2 decimals}}` works as in Flowt |
| `{{for hen in hens}}` ... `{{else}}` ... `{{end}}` | repeats a part for each item, or shows the other one if there is none. `{{for i, hen in hens}}` counts from 0, `{{for name, age in ages}}` goes through a map, and `{{hens.count}}` is how many there are |
| `{{if is_open}}` ... `{{else if name is "Bella"}}` ... `{{else}}` ... `{{end}}` | chooses a part. `not` and `is not` work too. `false`, 0, nothing, and an empty text or list count as no |
| `{{include "menu.html"}}` | puts another file there. Its path starts from the folder of this file |
| `{{json hens}}` | the value as JSON, for a script or for `data-hens="{{json hens}}"`. It brings its own quotes: `const name = {{json name}};` |
| `{{html note}}` | HTML that the program made itself. Nothing from a visitor belongs here |
| `{{# a remark}}` | nothing |

- `page_from path with value` takes any thing or map, and `filled_page template with value` has the template in a text, where each `{{` is written `{{{{`. In a map, a name that isn't there is nothing. Both fail with the file, the line and the reason: `hens.html, line 3: hen has no nmae. It has name, kind, eggs.`
- **What a value says can't change the page.** Marks such as `<` become text. An address such as `javascript:...` becomes `#`, and in a style only colours and sizes are left. Further on in an address, as in `href="/hens?name={{name}}"`, a value is written so that it stays one part of it.
- Where that wouldn't be enough, it is an error that says what to write: a value in a tag without quotes, in `onclick`, in a script without `json`, or in a text of a script.
- The file is read each time, so a change shows with the next visit.

## 38. Emails

```flowt
use email
use input

password = setting "MAIL_PASSWORD" otherwise fail "Set MAIL_PASSWORD first."
server = MailServer(host: "smtp.farm.ca:587", name: "farm@farm.ca", password: give password)
email = Email(
    sender: "Farm <farm@farm.ca>",
    receivers: ["Henry <henry@example.com>"],
    subject: "Your eggs are ready",
    body: "Hello Henry,\n\nthere are twelve of them.",
)
send_email email by server otherwise fail
```

- The host, the name and the password are those that an email program asks for too. They come from whoever keeps the emails, and nothing on this computer has to be set up.
- An `Email` can also have `html`, the address where `answers_to` it go, `hidden` receivers that the others don't see, and `files`: a list of `Attachment(name: ..., kind: "application/pdf", bytes: ...)`.
- It fails if the server doesn't answer, doesn't take the name and the password, or doesn't know a receiver, and says what the server said. Then nobody got the email. If all went well, the server has the email. Whether it arrives, it can't know yet.
- **An email only goes out over a safe connection,** and only to a server that can prove who it is. A server with 465 at its end is safe from the first word on, and one with another number from the second one. Only for `localhost`, `127.0.0.1` and `[::1]`, such as a server for trying things, neither is needed.
- What a visitor typed can go into every field: a line break in a subject or an address doesn't add another receiver.
- `email_text of email` is the text that goes over the network, for a program that sends it in another way.
- Like `https://`, this uses libcurl. One email takes about a second, and longer if the server is slow. So a site puts its emails into a table of the database, and sends them beside the site (section 22).

## 39. Patterns

A pattern looks like the text it is for, with a name in `< >` where something changes:

```flowt
use patterns

line = "203.0.113.7 GET /hens 200"
found = fields_like "<address> <method> <path> <status: digits>" in line otherwise fail "This line is another kind."
print found["path"] otherwise ""        # /hens

for mail in all_like "<user: word>@<site>.<end: letters>" in "Write to zoe@farm.ca or bo@barn.org."
    print mail["user"] otherwise ""     # zoe, then bo

if is_like "hen-<: digits>.jpg" in "hen-007.jpg", print "A picture of a hen."
```

| Function | Gives |
|---|---|
| `fields_like pattern in line` | what stands at the names, as a map, if the whole text looks like the pattern. Otherwise `nothing` |
| `is_like pattern in line` | whether it does |
| `all_like pattern in page` | the same map for each place in a text that looks like it, one after the other. It never goes over the end of a line. A `<name>` at the end of the pattern goes on to the next space, and `<rest: any>` to the end of the line |

| In a pattern | Stands for |
|---|---|
| `<name>` | one letter or more of any kind, but as few as it can |
| `<age: digits>`, `<name: letters>` | digits from 0 to 9, or letters of any alphabet, as many as there are |
| `<price: number>` | a number such as `12`, `-5` or `2.50` |
| `<name: word>` | letters, digits and `_` |
| `<rest: any>` | anything, also nothing |
| `<>`, `<: digits>` | the same without a name, so it isn't in the map |
| a space | one or more spaces and tabs |
| everything else | itself |

- A name has letters, digits and `_`, and is there only once. If a pattern is written in the program, a slip such as `<age: digit>` or `<first name>` is an error when it is built. In any other pattern, a `<` that starts no name is only that sign.
- Every value is a text. `Int from (found["age"] otherwise "")` makes a number of it.
- Capital and small letters are different. `lowercase of line` first makes them the same.
- A pattern never takes long, whatever the text is. So it can also look at what strangers send.
