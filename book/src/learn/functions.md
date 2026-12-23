# Functions

A function is a piece of work with a name. Its first line says what it needs, and it
reads like a sentence:

```flowt
to price of eggs: Int at cents: Int returns Float
    return Float of (eggs * cents) / 100

print price of 12 at 45
total = price of 6 at 45 + price of 30 at 40
print "Together ${total with 2 decimals}"
```

```text
5.4
Together $14.70
```

After `to` come the name and the things it needs, its parameters. Before each one is a
small word that connects it: `of`, `about`, `to`, `from`, `with`, `in`, `by`, `into` or
`at`. A call uses the same words. Only the first parameter may go without one.

`eggs: Int` says which type a parameter has, and `returns Float` which one comes back.

## Calls inside calls

A call inside another call stands between `( )`. So does math at the end of a call:

```flowt
use text

to area of width: Float by height: Float returns Float
    return width * height

line = "three small hens"
size = 4.0
print count of (words of line)
print area of 3.0 by (size - 1)
```

```text
3
9.0
```

## What a function can see

A function sees what it is given and the constants of the program, and nothing else.
That is why you can understand one without reading the rest:

```flowt
constant tax = 0.13

to with_tax price: Float returns Float
    return price * (1 + tax)

print with_tax 20.0
```

```text
22.599999999999998
```

A function that needs nothing is called by its name alone.
