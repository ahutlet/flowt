# Copying and changing

In many languages, `b = a` gives the same list a second name, and changing one changes
the other. In Flowt a value has one owner, so that can't happen by accident.

## Copy or give

```flowt
herd = ["Bella", "Rosa"]
backup = copy of herd
add "Ada" to changing herd
print backup
moved = give herd
print moved
```

```text
["Bella", "Rosa"]
["Bella", "Rosa", "Ada"]
```

- `copy of herd` makes another list. They go their own ways from then on.
- `give herd` hands the list over. The name `herd` has nothing any more, and using it
  after that is an error when the program is built.

This is only about text, lists, maps, and things that have these in them. Numbers, and
things that only have numbers in them, are always copied. `flowt fix` writes `copy of` before a text for you. For lists and things
it asks you, because you may have meant the original.

To change something in a list, change it in its place:

```flowt
thing Cow
    name: Text
    age: Int

cows = [Cow(name: "Bella", age: 3)]
cows[0].age = 4
print cows[0].age
```

```text
4
```

## Changing

A function only looks at what it gets, unless its first line says `changing`. Then the
call says it too:

```flowt
to feed changing stock: List of Int by amount: Int
    for i in 0 to count of stock - 1
        stock[i] = stock[i] - amount

hay = [30, 25]
feed changing hay by 5
print hay
```

```text
[25, 20]
```

So you can tell from a single line whether a value may be different after it. A call
with `changing` stands alone on its line, or after `=`.

While something is being changed, nothing else can use it. But one call can change one part of
a thing and look at another:

```flowt
thing Farm
    hens: List of Int
    corn: Int

to feed changing hens: List of Int with corn: Int
    for i in 0 to count of hens - 1
        hens[i] = hens[i] + corn

farm = Farm(hens: [3, 5], corn: 2)
feed changing farm.hens with farm.corn
print farm.hens
```

```text
[5, 7]
```

## Why it is like this

Flowt has no garbage collector. Because every value has one owner, the compiler knows
when it isn't needed any more, and frees its memory right then. Programs stay fast, and
the mistakes with memory that make C dangerous can't happen outside of a block that
says `unsafe`.
