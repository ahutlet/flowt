# JSON

This needs Flowt 0.3.0 or newer. `flowt --version` says which one you have.

Most programs on the web answer with JSON. It is a text that looks like this:

```json
{"city": "Ottawa", "days": [{"high": -3.5}, {"high": 1}]}
```

## Taking one value out

```flowt
use json
use network

to high_in city: Text returns Float or fails
    page = fetch from "https://example.com/weather/{city}" otherwise fail
    high = number_at "days.0.high" in page.body otherwise fail
    return high
```

`"days.0.high"` is the way to the value: the field `days`, its first item, and the field
`high` in that. `text_at`, `whole_at` and `bool_at` do the same for other values. Each of them
fails with a reason if it isn't there, or isn't what you asked for.

`items_at "days" in page.body` gives the days one by one, to go through them with `for`.

## Reading all of it

A thing says what you expect, and `read_json` fills it:

```flowt
use json

thing Animal
    name: Text
    legs: Int
    owner: Text or nothing

page = json_of [
    Animal(name: "Bella", legs: 4, owner: "Ines"),
    Animal(name: "Rosa", legs: 2, owner: nothing),
]
print page

animals: List of Animal = []
read_json page into changing animals otherwise fail
for animal in animals
    print "{animal.name} has {animal.legs} legs."
```

```text
[{"name": "Bella", "legs": 4, "owner": "Ines"}, {"name": "Rosa", "legs": 2, "owner": null}]
Bella has 4 legs.
Rosa has 2 legs.
```

`json_of` turns any value into JSON. So these two lines are also the shortest way to keep
something in a file: `save (json_of animals) to "animals.json"`, and `read_json` to get it
back.

Other languages write `firstName` for `first_name`. Reading finds both. What the thing doesn't
have is left out, and if something is wrong, nothing changes and the reason says where:
`[1].legs is a text, and not a number.`
