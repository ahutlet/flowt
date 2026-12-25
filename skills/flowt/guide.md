# Flowt in short

Run `flowt fix` on a new program first. It adds `use` lines, ( ) around calls in calls, and `copy of` for texts, so leave those out. For other errors, the `Fix:` line usually says what to write.

```
constant tax = 0.13    # functions see constants, not other outside names

thing Item
    name: Text
    price: Float
    count: Int = 1     # a usual value: a new item may leave this out

choice Command         # one of several shapes
    Buy
        item: Item
    Quit

to total of items: List of Item with rate: Float returns Float
    sum = 0.0
    for item in items
        sum = sum + item.price
    return sum * (1 + rate)

items = [Item(name: "hay", price: 7.5)]
print "Total: {total of items with tax with 2 decimals}"
```

**Form.** 4 spaces, no colon after a line. `if x > 3, print x` holds one action. `else if`, `else`, `while`, `break`, `continue`. `for i in 1 to 10` includes 10. `for x in list`, `for i, x in list`. Names are in small letters, types start with a capital. `return` is only for functions.

**Values.** `is`, `is not`, `<`, `and`, `or`, `not`. Types: `Int Float Bool Text`, `List of Int`, `Map of Text to Int`, `Set of Int`. `/` gives a Float, `//` and `%` whole numbers. `Float of n`, `Int of x`, and `Int from line` for text. Text is joined with `"{a} and {b}"`, never `+`. `{{` and `}}` show braces. A text of several lines stands between `page = """` and a line with only `"""`, 4 spaces deeper than both.

**Functions.** After `to`, a name, and a connector before each parameter (the first may go without): `of about to from with in by into at`. A call uses the same words, without commas: `area of 3 by 4`. Math at the end of a call needs ( ): `area of 3 by (n - 1)`. Parameters and `returns` need types. Without parameters, the name alone is the call.

**Lists.** From 0. `count of list`, `add x to changing list`, `x = remove at 0 from changing list`, `list[i] = x`, `x is in list`, `sum of`, `average of`, `smallest of`, `largest of`. An empty one needs its type: `names: List of Text = []`.

**Maps.** `ages = ["Ann": 41]`, `ages["Bo"] = 7`, `ages["Bo"] = nothing` removes, `for name, age in ages`. An empty one is `ages: Map of Text to Int = []`. `ages[name]` may be nothing: `ages[name] otherwise 0`, or use it under `if name is in ages`.

**Changing.** A function that changes something says `changing` in its first line and in the call, which stands alone on its line or after `=`: `to double changing list: List of Int`, `double changing numbers`.

**Owners.** Things, lists and maps have one owner. `b = copy of a` makes another one, `b = give a` hands a over. To change an item, change it in its place: `cows[0].age = 4`.

**Missing.** `found: Text or nothing = nothing`. Check before use: `if x is nothing, return`, or `x otherwise 0`.

**Failing.** A function that `returns Int or fails`, or `returns nothing or fails`, can `fail "why"`. At the top level, that ends the program with only this sentence. (`otherwise fail` there also shows the line of the program, and `otherwise fail problem` only the sentence, which is better for people who use it.) Its caller deals with it right after the call: `n = Int from line otherwise 0`, `otherwise fail`, `otherwise return`, or a block that leaves:

```
n = Int from line otherwise
    print "Skipped: {problem}"
    continue
```

**Choices.** `Buy(item: x)` or `Quit`. After `if c is Buy`, `c.item` works. `match` needs every shape or `else`:

```
match command
    Buy
        print command.item.name
    Quit, break
```

A field can have the type it is part of, for trees: `left: Tree or nothing`, or in a shape of `choice Tree`.

**Tests.** After the functions, for `flowt test file.flowt`. They see functions and constants:

```
test "a dozen eggs"
    check price of 12 at 45 is 5.4
    check price of -1 at 45 fails with "There are no -1 eggs."
```

**More.** `to first of list: List of any Item returns Item or nothing`, with `needs Item to compare` at its end to use `<`. Functions are values: `ordered of animals by weight_of`, or a parameter `is_right: (function of Int returns Bool)`. `parallel for x in list` may only `add` to outside lists. `use "shapes.flowt"` brings in its `public to` and `public thing`. `flowt add github.com/someone/charts` copies a library of somebody else into `libraries/`, for `use charts`.

**Library.**

- Text: `length of w`, `letters of w`, `words of line`, `lines of page`, `parts of line by ","`, `joined from list with ", "`, `part of w from 0 to 2` (3 letters), `rest of w from 3`, `place of "x" in w` (or nothing), `starts w with "a"`, `replace "a" with "b" in w`, `trimmed of w`, `uppercase of w`, `lowercase of w`, `is_letter c`, `is_digit c`, `left_aligned w in 10`, `right_aligned w in 10`.
- Input: `line = next_line otherwise ""`, nothing at the end. So is `answer to "Name? "`. `arguments` is a list. `setting "FARM_PASSWORD"` is an environment variable, or nothing.
- Files: `page = contents of path otherwise fail`, `save text to path otherwise fail`, `append text to path otherwise fail`, `files in folder otherwise fail`, `is_file at path`.
- Lists: `sorted of list`, `sort changing list`, `reversed of list`, `filled with 0 by 240`, `position of x in list` (or nothing), `ordered of list by weight_of`, `filtered of list by is_heavy`, `converted of list by name_of`, `items of list from 0 to 2`, `keys of map`, `values of map`, `root of x`.
- Random: `random from 1 to 6`, `random_item of list`, `shuffle changing list`.

Dates and the clock, JSON, databases, web sites and other connections, and files that aren't text are in [library.md](library.md). Read it when a program needs one of them.
