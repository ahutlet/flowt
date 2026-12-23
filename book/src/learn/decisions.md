# Decisions and loops

## If

```flowt
eggs = 7
if eggs > 10
    print "That is a lot."
else if eggs > 5
    print "That is fine."
else
    print "Look at the hens."

if eggs is 7, print "Exactly seven."
```

```text
That is fine.
Exactly seven.
```

What belongs to the `if` is indented by four spaces. A single action can go on the
same line, after a comma.

## For

`for` does something once for each item, or for each number:

```flowt
for name in ["Bella", "Rosa"]
    print name
for day in 1 to 3
    print "Day {day}"
for place, name in ["Bella", "Rosa"]
    print "{place}: {name}"
```

```text
Bella
Rosa
Day 1
Day 2
Day 3
0: Bella
1: Rosa
```

`1 to 3` includes the 3. Positions in a list count from 0.

## While

`while` goes on as long as something is so:

```flowt
money = 100.0
years = 0
while money < 200
    money = money * 1.05
    years = years + 1
print "It doubles in {years} years."
```

```text
It doubles in 15 years.
```

`break` leaves a loop, and `continue` goes on with the next round.
