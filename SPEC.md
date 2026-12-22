# Flowt language spec, v0.3

Files end in `.flowt`.

**Goal:** reads like instructions, runs like C. Native code, no garbage collector, memory-safe by default.

**Claim we are chasing:** normal Flowt code keeps up with well-written C. Not "always faster than C".

**Ambition:** Flowt is easy to read, but it is not a beginner or toy language. It is a general-purpose systems language that should eventually handle anything C, Rust or Go can: game engines, databases, servers, firmware, operating systems, and its own compiler. v0.1 of the compiler is small because we build in order, not because the language is meant to stay small.

## 1. What it looks like

```
temps = [21.5, 26.0]
print "Average: {average of temps}"

for temp in temps
    if temp > 25, print "Too hot: {temp}"
```

Output:

```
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

## 3. Lines and blocks

- One statement per line. No semicolons.
- Blocks are indented by exactly 4 spaces. Tabs are an error.
- `#` starts a comment, except inside text.
- Statements at the top level run in order. Functions and things can be defined anywhere in the file.

## 4. Storing values

```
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

## 5. Comparing

`=` only ever stores. Equality uses `is` and `is not`:

```
if x is 11, print "hello"
same = a is b
```

`==` and `!=` are errors with an automatic fix, and `flowt fmt` rewrites them.

## 6. Types

| Type | Meaning |
|---|---|
| `Int` | 64-bit signed whole number |
| `Float` | 64-bit decimal |
| `Bool` | `true` or `false` |
| `Text` | UTF-8, can't be modified in place |
| `List of T` | growable list, counted from 0 |

Sized types: `Int8` to `Int64`, `UInt8` to `UInt64`, `Float32`.

- Types are inferred. They can be written with a colon: `names: List of Text = []`.
- Mixing `Int` and `Float` in math gives `Float`.
- `/` always gives a `Float`. `//` is whole-number division, truncating like C. `%` matches `//`.
- Whole-number overflow stops the program with an error. The compiler should remove checks it can prove unnecessary.
- List access is bounds-checked, with the same rule about removing checks.
- No fast-math by default.
- Floats print in the shortest form that reads back exactly, always with a decimal point.

Text uses `{}` to insert any expression. `{{` and `}}` print braces. `+` on text is an error that suggests `{}`.

## 7. Operators

Tightest first:

1. `.field`, `[index]`
2. function calls
3. unary `-`
4. `*` `/` `//` `%`
5. `+` `-`
6. `is` `is not` `<` `>` `<=` `>=` (can't be chained)
7. `not`
8. `and`
9. `or`

So `count of temps + 1` means `(count of temps) + 1`.

## 8. Control flow

```
if temp > 25
    print "hot"
else if temp > 15
    print "nice"
else
    print "cold"

if temp > 25, print "hot"      # one action, no else

for n in 1 to 10               # includes 10
for temp in temps
while running
```

`break` and `continue` work as usual.

## 9. Functions

```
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
- Function names are unique. No overloading, and a variable can't share a function's name.
- An argument is a single value, a `.field`/`[index]` access, or something in parentheses. Nested calls need parentheses: `count of (lines of file)`.

The parser collects all function headers first, so it knows every pattern before parsing bodies.

Types are optional in your own code. A function without them is compiled separately for each set of argument types. `public` functions must state them:

```
public to area of width: Float by height: Float returns Float
    return width * height
```

A recursive function must state its return type if it can't be inferred.

Built in for v0.1: `print`, `count of`, `sum of`, `average of`, `smallest of`, `largest of`, `add _ to _`, `copy of`.

`average`, `smallest` and `largest` of an empty list stop the program with a clear error.

## 10. Things

```
thing Reading
    temp: Float
    time: Int

reading = Reading(temp: 21.5, time: 0)
reading.temp = 22.0
```

All fields are named when creating a thing.

## 11. Memory

No garbage collector and no lifetime annotations.

**Functions borrow by default.** They can look but not change or keep:

```
print average of temps
print count of temps       # still fine
```

**`changing` lets a function modify the caller's value.** It appears in both places:

```
to reset with changing reading
    reading.temp = 0.0

reset with changing reading
```

**`take` and `give` transfer ownership:**

```
to archive take log
    print "Saved {count of log} readings"

archive give temps
print count of temps       # error: you gave temps away on the line above
```

Rules:

- Numbers, `Bool` and things made only of those are copied freely.
- For lists, text and things containing them, storing an existing value needs an explicit choice: `b = give a` or `b = copy of a`. Plain `b = a` is an error that offers both.
- New values, such as call results, move automatically. So does returning a local value.
- A borrowed value can't be returned, or stored in a thing, list or name.
- While a value is being changed, nothing else can use it. One call can't receive the same value as `changing` and in any other way.
- A list can't be changed while a `for` loop is going through it.
- If a value is given away in one branch, it counts as given away afterwards. Giving away an outer value inside a loop is an error.
- Values are freed at the end of their block. Plain memory may be freed earlier.

If the compiler can't prove something is safe, it rejects the program and suggests a fix. It never guesses.

## 12. Errors

Written for a person, with a fix whenever there is an obvious one:

```
E0301 barn.flowt line 5
    print count of temps
                   ^^^^^
You gave temps away on line 4, so you can't use it here.
Fix: use "archive (copy of temps)" on line 4.
```

`--json` gives the same information as one compact JSON object per line: code, file, line, column, message, fix. Error codes never change meaning.

Passing a fresh value, such as `(copy of temps)`, to a `take` parameter doesn't need `give`.

## 13. Compiler

Written in Rust. The stages are lexer, header pass, parser, type checker, ownership checker, optimizer IR, LLVM IR and native binary.

- Emit textual LLVM IR and pass it to `clang`. Don't bind to the LLVM libraries yet.
- Borrowed parameters should carry `readonly` and `changing` ones `noalias`, but only where the ownership checker guarantees it. A wrong attribute is a miscompile.

Commands:

| Command | Does |
|---|---|
| `flowt run file` | builds and runs |
| `flowt build file` | makes an optimized binary |
| `flowt check file` | errors only |
| `flowt fmt file` | the one official format |
| `flowt outline file` | headers and things only, no bodies |

## 14. Milestones

Finish each one before starting the next.

1. **Hello:** numbers, text, storing, `print`, `if`, loops, to a native binary.
2. **Functions:** headers, connectors, inference, recursion.
3. **Data:** lists, things, built-ins. The section 1 program runs.
4. **Memory:** all of section 11. Every rule has a passing test and a rejected test. Tests run clean under AddressSanitizer.
5. **Speed:** n-body, spectral norm and a sort, against C built with `clang -O3`. Publish the results even when Flowt loses. Target: within 10%.
6. **Agent benchmark:** 50 small tasks in Flowt, Python and C. Count total tokens to a working program, including the language guide and retries. Record which mistakes agents make most, and use that to improve the syntax. The Flowt guide must stay under about 2,000 tokens.
7. **Tools:** formatter, outline, VS Code highlighting and inline errors.

## 15. Where it's going

Not part of milestones 1 to 7. Don't build these early, but don't make choices that block them.

**Stage A, real programs**

- Missing values and error handling that can't be silently ignored
- Modules, packages and a standard library: files, network, time, maps, sets
- Choice types (a value that is one of several shapes) with matching
- Functions as values

**Stage B, large and fast programs**

- Generic things and functions with stated requirements
- Shared behaviour across different things (interfaces)
- Threads, `parallel` loops and async I/O, with data races rejected by the compiler
- Column layout for lists of things, SIMD, compile-time execution
- Shared ownership, for graphs and other structures with no single owner

**Stage C, systems work**

- Calling C, and being called from C
- `unsafe` blocks: raw pointers, manual memory, inline assembly
- Custom allocators, and running with no operating system or standard library
- ESP32 and other microcontrollers

**Proof it worked**

- The Flowt compiler, written in Flowt
- One large real program, such as a chess engine, database or small OS kernel

**What this means for the compiler now**

- Keep parsing, types, ownership and code generation as separate stages with their own data structures.
- Give the type system room for generics and choice types. Don't hard-code the built-in types throughout the compiler.
- Keep list and text operations in a runtime library where possible, so they can later be rewritten in Flowt.
- Don't assume a 64-bit desktop target outside the code generator.
- Reserve these words now: `use`, `match`, `choice`, `parallel`, `unsafe`, `async`, `wait`, `share`, `nothing`, `try`.
- When a shortcut would block something listed here, stop and ask.

## 16. Testing

- Every example in this spec is a test.
- Each test is a `.flowt` file with its expected output or expected error code.
- Every bug gets a test before it gets a fix.
- Never weaken a test or a safety rule to make something pass.
