# Things and choices

## Things

A thing groups values that belong together:

```flowt
thing Animal
    name: Text
    age: Int

bella = Animal(name: "Bella", age: 3)
bella.age = bella.age + 1
print "{bella.name} is {bella.age}."
print bella
```

```text
Bella is 4.
Animal(name: "Bella", age: 4)
```

Every field gets a value when a thing is made. There are no half-finished ones.

A field can have a usual value. Then a new thing only says what is different:

```flowt
thing Booking
    name: Text
    people: Int = 1
    wishes: List of Text = []

print Booking(name: "Ola")
print Booking(name: "Kim", people: 3, wishes: ["a quiet room"])
```

```text
Booking(name: "Ola", people: 1, wishes: [])
Booking(name: "Kim", people: 3, wishes: ["a quiet room"])
```

## Things inside themselves

A thing can have another one of its own kind in it, if that one may be missing. That is how
a family tree is written, or folders in folders:

```flowt
thing Person
    name: Text
    mother: Person or nothing = nothing

to line_of person: Person returns Text
    if person.mother is nothing, return copy of person.name
    return "{person.name}, child of {line_of person.mother}"

rosa = Person(name: "Rosa")
ines = Person(name: "Ines", mother: give rosa)
mia = Person(name: "Mia", mother: give ines)
print line_of mia
```

```text
Mia, child of Ines, child of Rosa
```

## Choices

A choice is a value that has one of several shapes. Each shape can have fields of its
own:

```flowt
choice Payment
    Cash
        amount: Float
    Card
        last_digits: Text
    Unpaid

to describe payment: Payment returns Text
    match payment
        Cash, return "${payment.amount with 2 decimals} in cash"
        Card, return "by card ending in {payment.last_digits}"
        Unpaid, return "not paid"

for payment in [Cash(amount: 20.0), Card(last_digits: "4417"), Unpaid]
    print describe payment
```

```text
$20.00 in cash
by card ending in 4417
not paid
```

`match` has to deal with every shape, or say `else`. If someone adds a fourth way to
pay, Flowt shows every place that has to know about it.

`if payment is Cash` looks at one shape, and under it `payment.amount` works.
