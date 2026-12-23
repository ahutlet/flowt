# Reading Flowt

This page is for you if you have never programmed. After ten minutes you can
follow most Flowt programs, and tell an agent what to change.

A program is a list of steps, and it starts at the top. Here is a whole one:

```flowt
# Which guests get the small-group discount, and what they pay.
constant price_per_night = 80.0
constant discount = 10

thing Booking
    guest: Text
    people: Int
    nights: Int

to price of booking: Booking returns Float
    price = price_per_night * booking.nights
    if booking.people < 3, price = price - price * discount / 100
    return price

bookings = [
    Booking(guest: "Ines", people: 2, nights: 3),
    Booking(guest: "Omar", people: 4, nights: 1),
]
for booking in bookings
    print "{booking.guest} pays ${price of booking with 2 decimals}."
```

```text
Ines pays $216.00.
Omar pays $80.00.
```

## Line by line

**`constant price_per_night = 80.0`** gives a number a name. It is the same in the
whole program. Numbers like this are what you will want to change most often, and
they are at the top.

**`thing Booking`** says what every booking has: who comes, how many people, and for
how many nights.

**`to price of booking`** explains how to work something out, and does nothing yet.
Read it as a sentence: "to price a booking, take the price per night times the
nights. If it is for fewer than 3 people, take the discount off. Return the price."

**`bookings = [ ... ]`** is a list with two bookings in it.

**`for booking in bookings`** goes through that list, one booking after the other, and
does what is indented under it.

**`print "..."`** shows a line. What is between `{` and `}` is worked out first.

## Signs

| Sign | Means |
|---|---|
| `=` | store what is on the right under the name on the left |
| `+ - * /` | plus, minus, times, divided by |
| `// %` | how often it fits, and what is left over: `7 // 2` is 3 and `7 % 2` is 1 |
| `< > <= >=` | less, more, at most, at least |
| `is`, `is not` | the same, not the same |
| `list[0]` | the first item. Counting starts at 0, so `list[1]` is the second |
| `booking.guest` | the guest of this booking |

## Words

| Words | Mean |
|---|---|
| `if`, `else` | do this only if it is so, and otherwise that |
| `for ... in ...` | once for each |
| `while` | again and again, as long as it is so |
| `return` | this is the answer, and the function is done |
| `x otherwise 0` | x, or 0 if there is no x |
| `nothing` | there is no value |
| `changing` | this function changes what it gets |
| `copy of` | another one of the same, so that both can change separately |
| `test`, `check` | an example of what has to be true |

## Examples that are checked

Some programs have lines like these. Read them first, because they say what the program
promises:

```flowt
to price of nights: Int returns Float
    return nights * 80.0

test "three nights"
    check price of 3 is 240.0
```

They don't do anything when the program runs. The command `flowt test` goes through them
and says which ones are true. If an example isn't what you meant, you have found a mistake
without reading the rest. [Tests](/learn/tests) says more.

## Now direct it

You don't have to write the change yourself. Say it to the agent in your words:

- "Give the discount to groups of up to 3."
- "People who stay a week or longer should get 15 percent instead."
- "Show how much each guest saves."

Then read what it changed. If you can't follow it, ask for a clearer version. That
isn't your fault. In Flowt it counts as a mistake in the program.

Do you want to see how much you can read already? There are
[ten questions](https://github.com/ahutlet/flowt/blob/main/docs/reading_test.md) about
five programs.
