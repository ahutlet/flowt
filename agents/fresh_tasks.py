"""25 more tasks, for an honest number.

The guide and `flowt fix` were improved after looking at mistakes in the 50
tasks of tasks.py. These were written afterwards, and nothing was changed
because of how they went.
"""

import tasks
from tasks import Case, shown

BEFORE = list(tasks.TASKS)
task = tasks.task


@task("Print the squares of the numbers from 1 to 20 on one line, separated by commas without spaces.")
def squares(case):
    return ",".join(str(n * n) for n in range(1, 21))


@task("Read a whole number from the input and print the sum of its digits. A minus sign doesn't count.",
      Case("1234\n"), Case("-905\n"), Case("0\n"))
def digit_sum(case):
    return str(sum(int(c) for c in case.input if c.isdigit()))


@task("Read a year from the input. Print leap if it is a leap year and common otherwise. A leap year can be divided by 4, but not by 100 unless it can also be divided by 400.",
      Case("2024\n"), Case("1900\n"), Case("2000\n"), Case("2023\n"))
def leap(case):
    y = int(case.input)
    return "leap" if y % 4 == 0 and (y % 100 != 0 or y % 400 == 0) else "common"


@task("Read a whole number of seconds from the input and print it as hours, minutes and seconds, like 1:05:09. Minutes and seconds always have two digits.",
      Case("3909\n"), Case("59\n"), Case("86400\n"))
def clock(case):
    n = int(case.input)
    return f"{n // 3600}:{n // 60 % 60:02}:{n % 60:02}"


@task("Read a whole number n from the input and print a triangle of stars with n lines: one star on the first line, two on the second, and so on.",
      Case("4\n"), Case("1\n"))
def triangle(case):
    return shown("*" * n for n in range(1, int(case.input) + 1))


@task("Print the number of ways to pay 100 cents with coins of 1, 5, 10, 25 and 50 cents.")
def coins(case):
    ways = [1] + [0] * 100
    for coin in (1, 5, 10, 25, 50):
        for n in range(coin, 101):
            ways[n] += ways[n - coin]
    return str(ways[100])


@task("Read whole numbers from the input, one per line. Print them in the order they came, but each number only once.",
      Case("3\n1\n3\n2\n1\n"), Case("5\n"), Case("7\n7\n7\n"))
def unique(case):
    return shown(dict.fromkeys(case.lines))


@task("Read whole numbers from the input, one per line. Print the second largest different number, or print: none, if there is no such number.",
      Case("4\n9\n9\n7\n"), Case("5\n5\n"), Case("-1\n-2\n"))
def second(case):
    numbers = sorted({int(line) for line in case.lines})
    return str(numbers[-2]) if len(numbers) > 1 else "none"


@task("Read numbers with decimals from the input, one per line. Print their median with two decimals. With an even count that is the average of the two in the middle.",
      Case("3.5\n1.0\n2.25\n"), Case("4\n1\n3\n2\n"))
def median(case):
    n = sorted(float(line) for line in case.lines)
    middle = len(n) // 2
    return f"{n[middle] if len(n) % 2 else (n[middle - 1] + n[middle]) / 2:.2f}"


@task("Read one line from the input and print how many words in it start with a capital letter. Words are separated by spaces.",
      Case("The hen saw Anna and Bob\n"), Case("no names here\n"))
def capital_words(case):
    return str(sum(word[0].isupper() for word in case.input.split()))


@task("Read one line from the input and print each letter of it that comes more than once, in the order of the first time, on one line without spaces. Print none if there is no such letter. Capitals and small letters are different.",
      Case("balloon\n"), Case("abc\n"), Case("Aabab\n"))
def repeated(case):
    text = case.lines[0]
    return "".join(c for c in dict.fromkeys(text) if text.count(c) > 1) or "none"


@task("Read one line from the input and print it with all vowels a, e, i, o and u taken out, small and capital.",
      Case("Every Old Umbrella leaks\n"), Case("xyz\n"))
def without_vowels(case):
    return "".join(c for c in case.lines[0] if c.lower() not in "aeiou")


@task("Read lines from the input and print them in reverse order: the last line first.",
      Case("one\ntwo\nthree\n"), Case("alone\n"))
def reverse_lines(case):
    return shown(reversed(case.lines))


@task("Read lines from the input. Print only those that are longer than 10 letters, with their length before them, as: 12: twelve signs",
      Case("short\na longer line\n1234567890\n12345678901\n"), Case("no\n"))
def long_lines(case):
    return shown(f"{len(line)}: {line}" for line in case.lines if len(line) > 10)


@task("Read a line such as '3,8,12' from the input: whole numbers separated by commas. Print yes if they go up all the time and no otherwise. Equal numbers don't go up.",
      Case("3,8,12\n"), Case("3,3,4\n"), Case("9\n"), Case("5,2\n"))
def rising(case):
    n = [int(part) for part in case.input.split(",")]
    return "yes" if all(a < b for a, b in zip(n, n[1:])) else "no"


@task("Read lines of the form 'fruit amount' from the input. Add up the amounts of each fruit and print them as: apples: 7, one per line, sorted by the name of the fruit.",
      Case("pears 2\napples 3\npears 5\napples 4\n"), Case("figs 1\n"))
def stock(case):
    total = {}
    for line in case.lines:
        name, amount = line.split()
        total[name] = total.get(name, 0) + int(amount)
    return shown(f"{name}: {total[name]}" for name in sorted(total))


@task("Read lines of the form 'child parent' from the input. The last line has one name alone. Print the line of parents of that name on one line, separated by ' < ', starting with the name itself.",
      Case("tim ann\nann joe\njoe eva\ntim\n"), Case("a b\nb\n"))
def ancestors(case):
    parent = dict(line.split() for line in case.lines[:-1])
    names = [case.lines[-1]]
    while names[-1] in parent:
        names.append(parent[names[-1]])
    return " < ".join(names)


@task("Read a whole number n from the input and print the first n lines of Pascal's triangle, the numbers of each line separated by single spaces.",
      Case("5\n"), Case("1\n"))
def pascal(case):
    row, out = [1], []
    for _ in range(int(case.input)):
        out.append(" ".join(map(str, row)))
        row = [1] + [a + b for a, b in zip(row, row[1:])] + [1]
    return shown(out)


@task("The input has a grid of 3 lines with 3 signs each, x, o or a dot for empty. It is a game of tic-tac-toe. Print x or o if that player has three in a row, across, down or diagonally, and otherwise print nobody.",
      Case("xox\n.xo\no.x\n"), Case("oxo\nxox\nxox\n"), Case("ooo\nxx.\n..x\n"), Case(".xo\n.xo\n.x.\n"))
def noughts(case):
    g = case.lines
    rows = [list(row) for row in g] + [[g[r][c] for r in range(3)] for c in range(3)]
    rows += [[g[i][i] for i in range(3)], [g[i][2 - i] for i in range(3)]]
    return next((player for player in "xo" if [player] * 3 in rows), "nobody")


@task("The input has a map with several lines of the same length, made of # and dots. Print how many separate islands of # there are. Two # belong together if they touch across or down, not diagonally.",
      Case("##..\n.#.#\n...#\n#...\n"), Case("...\n...\n"), Case("#.#\n.#.\n#.#\n"))
def islands(case):
    land = {(r, c) for r, line in enumerate(case.lines) for c, sign in enumerate(line) if sign == "#"}
    count = 0
    while land:
        count += 1
        open_ = [land.pop()]
        while open_:
            r, c = open_.pop()
            for place in ((r + 1, c), (r - 1, c), (r, c + 1), (r, c - 1)):
                if place in land:
                    land.remove(place)
                    open_.append(place)
    return str(count)


@task("A lift starts on floor 0. Read commands from the input, one per line: 'up N', 'down N' or 'show', where N is a whole number. 'show' prints the floor. The lift never goes below -2 or above 10: then it stops there.",
      Case("up 4\nshow\ndown 9\nshow\nup 50\nshow\n"), Case("show\n"))
def lift(case):
    floor, out = 0, []
    for line in case.lines:
        word, *rest = line.split()
        if word == "show":
            out.append(floor)
        else:
            floor += int(rest[0]) * (1 if word == "up" else -1)
            floor = max(-2, min(10, floor))
    return shown(out)


@task("The file marks.txt has lines of the form name;mark;mark;... with whole numbers as marks. Print each name with the average of its marks, as: Ann 4.50, one per line, in the order of the file. Leave out lines without any mark.",
      Case(files={"marks.txt": "Ann;4;5\nBo\nCy;3;3;4\n"}))
def marks(case):
    out = []
    for line in case.files["marks.txt"].splitlines():
        name, *rest = line.split(";")
        if rest:
            out.append(f"{name} {sum(map(int, rest)) / len(rest):.2f}")
    return shown(out)


@task("The file story.txt has some text. Write the same text to the file numbered.txt, with the number of each line and a tab before it, starting with 1. Then print what is in numbered.txt.",
      Case(files={"story.txt": "Once\nthere was\na hen.\n"}))
def numbered(case):
    lines = case.files["story.txt"].splitlines()
    return shown(f"{i}\t{line}" for i, line in enumerate(lines, 1))


@task("The program is started with the names of some files. Print each name with how many lines the file has, as: a.txt 3, or as: a.txt missing, if there is no such file.",
      Case(words=["a.txt", "no.txt", "b.txt"], files={"a.txt": "1\n2\n3\n", "b.txt": "x\n"}))
def line_counts(case):
    return shown(f"{name} {len(case.files[name].splitlines()) if name in case.files else 'missing'}" for name in case.words)


@task("Read a line with a sum such as '7 + 12 - 3 + 1' from the input: whole numbers with + or - between them, separated by single spaces. Print the result.",
      Case("7 + 12 - 3 + 1\n"), Case("5\n"), Case("1 - 10\n"))
def long_sum(case):
    parts = case.input.split()
    total = int(parts[0])
    for sign, number in zip(parts[1::2], parts[2::2]):
        total += int(number) if sign == "+" else -int(number)
    return str(total)


FRESH = tasks.TASKS[len(BEFORE):]
del tasks.TASKS[len(BEFORE):]
