# Math

`+ - * /` and `root of` are always there. `use math` brings the rest:

```flowt
use math

print rounded of 2.5
print rounded_down of 2.9
print nearest 0.05 to 2.47
print power of 2.0 by 10.0
print absolute of -1.5
```

```text
3
2
2.45
1024.0
1.5
```

`rounded` gives a whole number, and a half goes away from zero. `nearest` is for prices and
sizes: with `0.01` it rounds to cents, and with `100.0` to hundreds.

To show a number with some digits, no rounding is needed: `"{price with 2 decimals}"`.

## Angles

Angles are in radians, where all of the way around is `2 * pi`:

```flowt
use math

print cosine of pi
print degrees of (angle to 1.0 by 1.0)
```

`angle to right by up` is the angle of the way to a point, such as from a ship to a harbour.

## The same on every computer

In most languages the last digits of a sine depend on the computer. In Flowt they don't,
because these functions are written in Flowt too. So a program that worked in a test gives the
same numbers everywhere.

The [library](/reference/library#math) has all of them.
