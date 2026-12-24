# Larger programs

## Several files

`use "shapes.flowt"` brings in another file next to this one. Only what it calls
`public` can be used from outside:

```flowt
# This is shapes.flowt.
public thing Box
    width: Float
    height: Float

public to area of box: Box returns Float
    return box.width * box.height
```

A file that is brought in only has definitions. It never does anything by itself, and two
files can't get in each other's way with the same names. Two files can also use each other. The
[chess example](https://github.com/ahutlet/flowt/tree/main/examples/chess) has a dozen
files, each with one clear job.

`flowt outline file.flowt` shows what a file offers, without the details.

## Several things at once

`parallel for` works on the rounds of a loop at the same time, on all cores:

```flowt
to is_prime n: Int returns Bool
    d = 2
    while d * d <= n
        if n % d is 0, return false
        d = d + 1
    return n > 1

primes: List of Int = []
parallel for n in 1 to 200000
    if is_prime n, add n to changing primes
print count of primes
```

```text
17984
```

The result is the same as without `parallel`, only sooner. Rounds that would get in each
other's way are an error when the program is built. Only random numbers are others than without
it, and the same ones each time if you choose where they start.

## For any type

```flowt
to last_of list: List of any Item returns Item or nothing
    if count of list is 0, return nothing
    return copy of list[count of list - 1]

print last_of [1, 2, 3] otherwise 0
print last_of ["a", "b"] otherwise ""
```

```text
3
b
```

A function that has to know which of two is larger says so at the end of its first line. Then
it takes numbers and texts:

```flowt
to larger_of first: any Item with second: Item returns Item needs Item to compare
    if first > second, return copy of first
    return copy of second

print larger_of 3 with 8
```

```text
8
```

## Functions as values

```flowt
use lists

thing Animal
    name: Text
    weight: Int

to weight_of animal: Animal returns Int
    return animal.weight

animals = [Animal(name: "cow", weight: 600), Animal(name: "hen", weight: 2)]
for animal in ordered of animals by weight_of
    print animal.name
```

```text
hen
cow
```

## C libraries

Flowt can use libraries that are written in C, and C programs can use Flowt. Calls to C
stand under the word `unsafe`, because Flowt can't check them. The
[spec](/reference/language#_23-calling-c-and-being-called-from-it) explains how, and
[Egg catcher](https://github.com/ahutlet/flowt/tree/main/examples/egg_catcher), a game
with a window, does it.
