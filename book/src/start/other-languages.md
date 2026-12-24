# Coming from another language

Nobody has to know Flowt to begin. Write what you would write elsewhere, and
`flowt fix` turns much of it into Flowt. This is Python, in a file called
`hens.flowt`:

```python
class Hen:
    name: str
    eggs: int = 0

def is_good(hen: Hen) -> bool:
    return hen.eggs > 4

hens = [Hen("Bella", 5), Hen("Ada", 2), Hen("Rosa")]
for hen in hens:
    if is_good(hen):
        print(hen.name, "is good")
total = 0
for hen in hens:
    total += hen.eggs
print(f"{len(hens)} hens laid {total} eggs")
```

After `flowt fix hens.flowt` the file has this in it, and it runs:

```flowt
thing Hen
    name: Text
    eggs: Int = 0

to is_good of hen: Hen returns Bool
    return hen.eggs > 4

hens = [Hen(name: "Bella", eggs: 5), Hen(name: "Ada", eggs: 2), Hen(name: "Rosa")]
for hen in hens
    if is_good of hen, print "{hen.name} is good"
total = 0
for hen in hens
    total = total + hen.eggs
print "{count of hens} hens laid {total} eggs"
```

```text
Bella is good
3 hens laid 7 eggs
```

It does the same for blocks between `{ }`, `let` and `const`, `x++`, `&&`,
`===`, `for (let i = 0; i < 10; i++)`, `console.log` and more.

## What it leaves to you

`flowt fix` only writes what can be meant in one way. For everything else there
is an error that says what to do:

- **What happens if something isn't there.** Where other languages throw or
  crash, Flowt wants an answer: `ages["Ann"] otherwise 0`.
- **Whether a list is handed over or copied.** That is `give` or `copy of`.
  [Copying and changing](/learn/owners) has more about it.
- **What an empty list will hold**, as in `names: List of Text = []`.
- **Words that mean different things elsewhere**, such as `replace`, which
  changes one place in some languages and all of them in others.

## What has another name

| Elsewhere | In Flowt |
|---|---|
| `len(names)`, `names.length` | `count of names`, and `length of name` for a text |
| `names.append("Ann")` | `add "Ann" to changing names` |
| `names.pop(0)` | `remove at 0 from changing names` |
| `"Ann" in names` | `"Ann" is in names` |
| `{"Ann": 41}` | `["Ann": 41]` |
| `null`, `None` | `nothing` |
| `x == 1`, `x != 1` | `x is 1`, `x is not 1` |
| `range(10)` | `0 to 9` |
| `raise`, `throw` | `fail "The reason."` |
| `try` and `catch` | `otherwise`, right behind the call |
| `class`, `struct`, `interface` | `thing` |
| `enum` | `choice` |
