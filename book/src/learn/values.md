# Values and text

A line with `=` stores a value under a name. The name then stands for that value.

```flowt
hens = 12
eggs_per_hen = 5
eggs = hens * eggs_per_hen
print "{hens} hens lay {eggs} eggs a week."
```

```text
12 hens lay 60 eggs a week.
```

Names are small letters, digits and `_`. Storing again replaces the old value:
`hens = hens + 1`.

## Numbers

There are whole numbers, called `Int`, and numbers with a point, called `Float`.

```flowt
print 7 + 2 * 3
print 7 / 2
print 7 // 2
print 7 % 2
print Float of 3 / 4
print Int of 2.9
```

```text
13
3.5
3
1
0.75
2
```

`/` always gives a `Float`. `//` says how often one number fits into the other, and
`%` what is left over. `Float of` and `Int of` turn one kind into the other.

A number that gets too large stops the program with an error. It never turns into
a wrong number without a word.

## Text

Text stands between quotes. `{ }` puts a value into it, and that is also how texts
are joined:

```flowt
use text

name = "Bella"
price = 7.5
print "{name} costs ${price with 2 decimals}."
print "In capitals: {uppercase of name}, with {length of name} letters."
print "One line\nand the next. A brace looks like {{ this }}."
```

```text
Bella costs $7.50.
In capitals: BELLA, with 5 letters.
One line
and the next. A brace looks like { this }.
```

A text of several lines stands between `"""` and `"""`. Its lines are 4 spaces deeper,
and those spaces don't count:

```flowt
name = "Ines"
letter = """
    Dear {name},

    the "best" eggs are here:
      - brown ones
      - white ones
"""
print letter
```

```text
Dear Ines,

the "best" eggs are here:
  - brown ones
  - white ones
```

`use text` brings in the part of the library that works with text. You can leave
such lines out: `flowt fix` adds them.

## Yes and no

`true` and `false` are values too, called `Bool`. Comparing gives one:

```flowt
eggs = 12
print eggs > 10
print eggs is 12 and not (eggs is 13)
```

```text
true
true
```

`is` and `is not` compare. `=` only ever stores.
