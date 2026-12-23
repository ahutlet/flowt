# Flowt in short

Flowt is compiled and checks memory when it builds. Read an error's `Fix:` line: it usually says what to write.

```
use text                                  # library parts come first
constant tax = 0.13                       # functions see constants, not other names

thing Item                                # a group of values
    name: Text
    price: Float

choice Command                            # one of several shapes
    Buy
        item: Item
    Quit

to total of items: List of Item with rate: Float returns Float
    sum = 0.0
    for item in items
        sum = sum + item.price
    return sum * (1 + rate)

items = [Item(name: "hay", price: 7.5)]
print "Total: {total of items with tax with 2 decimals}"      # or "with 1 decimal"
```

**Form.** Blocks are indented by 4 spaces, with no colon. `#` starts a comment. `if x > 3, print x` holds one action. `else if`, `else`, `while`, `break`, `continue`. `for i in 1 to 10` includes 10. `for x in list`, `for i, x in list`.

**Values.** `x = 5` stores, `is` and `is not` compare, `and or not` join. Types: `Int Float Bool Text`, `List of Int`, `Map of Text to Int`, `Set of Int`. `/` gives a Float, `//` and `%` whole numbers. `Float of n` and `Int of x` convert numbers, `Int from line` reads one from text. There is no `+=`. Text is joined with `"{a} and {b}"`, never `+`. `{{` and `}}` show braces.

**Functions.** After `to`, a name, and a connector before each parameter (only the first may go without): `of about to from with in by into at`. A call uses the same words: `area of 3 by 4`. No commas or parentheses, but a call inside a call needs them, and math at its end: `count of (words of line)`, `area of 3 by (n - 1)`. `copy of x` doesn't. Write types for parameters and `returns`. A function without parameters is called by its name.

**Lists.** Counted from 0. `count of list`, `add x to changing list`, `x = remove at 0 from changing list`, `list[i] = x`, `x is in list`. `sum of`, `average of`, `smallest of`, `largest of`, `root of`. An empty list needs its type: `names: List of Text = []`.

**Maps.** `ages = ["Ann": 41]`, `ages["Bo"] = 7`, `ages["Bo"] = nothing` removes. `for name, age in ages`. `ages[name]` may be nothing.

**Owners.** Text, lists, maps and things with them have one owner. Storing, adding or returning one that is already somewhere needs `copy of`: `name = copy of parts[0]`, `add copy of name to changing names`, `return copy of names[0]`, `word = copy of words[key] otherwise "none"`. `give x` hands over a name that isn't needed any more. New values, `print`, comparing and passing to a function need neither. To let a function change something, write `changing` in its first line and in the call: `sort changing list`. A call with `changing` stands alone on its line or after `=`.

**Missing values.** `found: Text or nothing = nothing`. Check before use: `if x is nothing, return`, or `x otherwise 0`.

**Failing.** A function that says `returns Int or fails` can `fail "why"`. The caller has to deal with it, right after the call: `n = Int from line otherwise 0`, `save page to path otherwise fail`, `otherwise return`, or a block that leaves, where `problem` is the reason:

```
n = Int from line otherwise
    print "Skipped: {problem}"
    continue
```

**Choices.** Make one with `Buy(item: x)` or `Quit`. After `if c is Buy`, `c.item` works. `match` needs every shape or `else`:

```
match command
    Buy
        print command.item.name
    Quit, break
```

**Any type.** `to first of list: List of any Item returns Item or nothing`.

**Functions as values.** By name: `ordered of animals by weight_of`. As a parameter, `test: (function of Int returns Bool)`, called with `test of 3`.

**Parallel.** `parallel for x in list`. Rounds may only `add` to outside lists.

**Files.** `use "shapes.flowt"` brings in what that file says is `public`: `public to`, `public thing`.

**Library.** Each part needs its `use` line at the top. `from 0 to 2` always includes 2:

- `text`: `length of w`, `letters of w`, `words of line`, `lines of page`, `parts of line by ","`, `joined from list with ", "`, `part of w from 0 to 2` (3 letters), `rest of w from 3`, `place of "x" in w` (or nothing), `starts w with "a"`, `replace "a" with "b" in w`, `trimmed of w`, `uppercase of w`, `lowercase of w`, `is_letter c`, `is_digit c`, `left_aligned w in 10`, `right_aligned w in 10`.
- `input`: `next_line` and `answer to "Name? "` give a line or nothing at the end, `arguments` is a list.
- `files`: `contents of path`, `save text to path`, `append text to path`, `files in folder` can fail; `is_file at path`.
- `lists`: numbers or texts in order with `sorted of list`, `sort changing list`, `reversed of list`, `position of x in list` (or nothing), `ordered of list by weight_of`, `filtered of list by is_heavy`, `converted of list by name_of`, `items of list from 0 to 2`, `keys of map`, `values of map`.
- `random`: `random from 1 to 6`, `random_item of list`, `shuffle changing list`.
- `time`: `now`, `date of now`, `seconds_running`, `pause_seconds 0.5`.
- `network`: `serve at "localhost:8080" by respond`, `fetch from "http://..."`.
