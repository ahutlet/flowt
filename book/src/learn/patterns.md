# Patterns

Many texts always look the same: a date, a line that a server writes, an address. A pattern
looks like that text, with a name in `< >` where something changes:

```flowt
use patterns

line = "203.0.113.7 GET /hens 200"
found = fields_like "<address> <method> <path> <status: digits>" in line
if found is nothing
    print "This line is another kind."
else
    print "{found["address"] otherwise ""} wants {found["path"] otherwise ""}"
```

```text
203.0.113.7 wants /hens
```

`fields_like` gives nothing if the text looks different. `is_like` only says whether it does.

## Everything that looks like it

```flowt
use patterns

page = "Write to zoe@farm.ca or bo@barn.org."
for mail in all_like "<user: word>@<site: word>.<end: letters>" in page
    print mail["user"] otherwise ""
```

```text
zoe
bo
```

## What a name can take

| In a pattern | Takes |
|---|---|
| `<name>` | one letter or more, but as few as it can |
| `<age: digits>` | digits, as many as there are |
| `<name: letters>` | letters of any alphabet |
| `<name: word>` | letters, digits and `_` |
| `<price: number>` | a number, such as `12`, `-5` or `2.50` |
| `<rest: any>` | anything, also nothing |

A space stands for one or more spaces. `<>` takes something without a name for it. At the end
of a pattern for `all_like`, `<name>` goes on to the next space.

A slip in a pattern, such as `<age: digit>`, is an error before the program runs.

Other languages have regular expressions for this. They can do more, but few people can read
`(\\d{4})-(\\d{2})-(\\d{2})`. In Flowt that is `<year: digits>-<month: digits>-<day: digits>`.
