# Lists and maps

## Lists

A list has several values of one type, in order:

```flowt
use lists

temperatures = [18.5, 21.0, 19.5]
add 23.0 to changing temperatures
temperatures[0] = 17.0
print temperatures
print "{count of temperatures} days, {average of temperatures with 1 decimal} on average"
print largest of temperatures
print sorted of temperatures
```

```text
[17.0, 21.0, 19.5, 23.0]
4 days, 20.1 on average
23.0
[17.0, 19.5, 21.0, 23.0]
```

The first item is number 0. Asking for one that isn't there stops the program with an
error that says which one and how many there are.

`add` and `remove` change the list itself, and the word `changing` says so:

```flowt
names = ["Bella", "Rosa", "Ada"]
first = remove at 0 from changing names
print "{first} left, {names} stay."
if "Ada" is in names, print "Ada is here."
```

```text
Bella left, ["Rosa", "Ada"] stay.
Ada is here.
```

An empty list has to say what will be in it: `names: List of Text = []`.

## Tables

Numbers on several lines line up by themselves with `flowt fmt`:

```flowt
board = [
    -20, -10,  -5,
    -10,   5,  10,
     -5,  10, 120,
]
print board[8]
```

```text
120
```

## Maps

A map finds a value by its key:

```flowt
prices = ["eggs": 3.5, "hay": 7.0]
prices["milk"] = 2.0
prices["hay"] = nothing
for thing_sold, price in prices
    print "{thing_sold}: {price}"
print prices["corn"] otherwise 0.0
```

```text
eggs: 3.5
milk: 2.0
0.0
```

There may be nothing under a key, so a lookup needs an answer for that: `otherwise`. Or ask
first, and Flowt knows that it is there:

```flowt
counts: Map of Text to Int = []
for word in ["hen", "cow", "hen"]
    if word is in counts
        counts[word] = counts[word] + 1
    else
        counts[word] = 1
print counts
```

```text
["hen": 2, "cow": 1]
```

Storing `nothing` takes a key out. The order is the one in which they came.

A **set** only knows what is in it: `seen: Set of Text = []`.
