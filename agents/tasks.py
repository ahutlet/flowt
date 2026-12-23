"""The 50 tasks of the agent benchmark.

A task is a text for the agent and a few cases. Each case has the input, the
words the program is started with, and the files in its folder. The function
after the text is the reference: it gives the right output for a case. The
agent sees the output of the first case and is judged on all of them.
"""

import math
from collections import Counter, OrderedDict


class Case:
    def __init__(self, input="", words=(), files=None):
        self.input = input
        self.words = list(words)
        self.files = dict(files or {})

    @property
    def lines(self):
        return self.input.splitlines()


TASKS = []


def task(text, *cases):
    def add(solve):
        TASKS.append((solve.__name__, " ".join(text.split()), cases or (Case(),), solve))
        return solve

    return add


def shown(lines):
    return "\n".join(str(line) for line in lines)


# Numbers and loops


@task("Print the numbers from 1 to 30, each on its own line. For multiples of 3 print Fizz instead, for multiples of 5 Buzz, and for multiples of both FizzBuzz.")
def fizzbuzz(case):
    return shown("FizzBuzz" if n % 15 == 0 else "Fizz" if n % 3 == 0 else "Buzz" if n % 5 == 0 else n for n in range(1, 31))


@task("Print the first 40 Fibonacci numbers, starting with 0 and 1, each on its own line.")
def fibonacci(case):
    a, b, out = 0, 1, []
    for _ in range(40):
        out.append(a)
        a, b = b, a + b
    return shown(out)


@task("Print all prime numbers below 200 on one line, separated by single spaces.")
def primes(case):
    return " ".join(str(n) for n in range(2, 200) if all(n % d for d in range(2, n)))


@task("Read one whole number n from the input and print its factorial. If n is below 0, print: no factorial",
      Case("10\n"), Case("0\n"), Case("-3\n"), Case("20\n"))
def factorial(case):
    n = int(case.input)
    return "no factorial" if n < 0 else str(math.factorial(n))


@task("Read two whole numbers from the input, each on its own line, and print their greatest common divisor.",
      Case("48\n36\n"), Case("17\n5\n"), Case("1000000\n2500\n"))
def divisor(case):
    a, b = map(int, case.lines)
    return str(math.gcd(a, b))


@task("Read a whole number from the input. Print how many steps the Collatz rule needs to reach 1: an even number is halved, an odd one is multiplied by 3 and then gets 1 added.",
      Case("27\n"), Case("1\n"), Case("97\n"))
def collatz(case):
    n, steps = int(case.input), 0
    while n != 1:
        n = n // 2 if n % 2 == 0 else 3 * n + 1
        steps += 1
    return str(steps)


@task("Print a multiplication table from 1 to 9. Each of the 9 lines has 9 products, and each product is right-aligned to a width of 4.")
def table(case):
    return shown("".join(f"{a * b:4}" for b in range(1, 10)) for a in range(1, 10))


@task("A loan of 1000.00 grows by 4 percent each year. Print the balance after each of the first 10 years, one per line, as: Year 1: 1040.00. Always show two decimals.")
def interest(case):
    out, balance = [], 1000.0
    for year in range(1, 11):
        balance *= 1.04
        out.append(f"Year {year}: {balance:.2f}")
    return shown(out)


@task("Read a whole number above zero from the input and print it in binary, without any prefix.",
      Case("10\n"), Case("1\n"), Case("1023\n"), Case("4096\n"))
def binary(case):
    return f"{int(case.input):b}"


@task("Print every perfect number below 10000, one per line. A perfect number is the sum of its divisors, not counting itself.")
def perfect(case):
    return shown(n for n in range(2, 10000) if sum(d + (n // d if d * d != n and d != 1 else 0) for d in range(1, int(n**0.5) + 1) if n % d == 0) == n)


# Input


@task("Read all lines of the input. Each has one whole number. Print their sum.",
      Case("4\n5\n6\n"), Case("-1\n1\n"), Case("100\n"))
def add_lines(case):
    return str(sum(map(int, case.lines)))


@task("Read whole numbers from the input, one per line. Print the smallest, the largest and the average with two decimals, as: min 1, max 9, average 4.50. If there are no numbers, print: nothing",
      Case("3\n9\n1\n5\n"), Case(""), Case("-2\n-8\n"))
def statistics(case):
    numbers = [int(line) for line in case.lines]
    if not numbers:
        return "nothing"
    return f"min {min(numbers)}, max {max(numbers)}, average {sum(numbers) / len(numbers):.2f}"


@task("Read lines from the input until the end. Print each line with its number before it, as: 1: first line",
      Case("cow\nhen\n\ngoat\n"), Case("one\n"))
def number_lines(case):
    return shown(f"{i}: {line}" for i, line in enumerate(case.lines, 1))


@task("Read lines from the input. Some are whole numbers and some are not. Print the sum of the ones that are whole numbers, and on a second line how many lines were not.",
      Case("4\nx\n5\n\n1.5\n"), Case("a\nb\n"), Case("-3\n10\n"))
def sum_valid(case):
    total = bad = 0
    for line in case.lines:
        try:
            if line != line.strip():
                raise ValueError
            total += int(line)
        except ValueError:
            bad += 1
    return f"{total}\n{bad}"


@task("Read a temperature in Celsius from the input, which may have decimals. Print it in Fahrenheit with one decimal.",
      Case("21.5\n"), Case("-40\n"), Case("100\n"))
def fahrenheit(case):
    return f"{float(case.input) * 9 / 5 + 32:.1f}"


@task("The program is started with some words. Print them in reverse order on one line, separated by single spaces. If there are none, print: no words",
      Case(words=["a", "bc", "def"]), Case(), Case(words=["x"]))
def reverse_words(case):
    return " ".join(reversed(case.words)) if case.words else "no words"


@task("Read commands from the input, one per line. 'push N' puts the whole number N on a stack, 'pop' takes the top number off and prints it, or prints: empty. Ignore all other lines.",
      Case("push 3\npush 4\npop\npop\npop\n"), Case("pop\nhello\npush -5\npop\n"))
def stack(case):
    items, out = [], []
    for line in case.lines:
        words = line.split()
        if len(words) == 2 and words[0] == "push":
            items.append(int(words[1]))
        elif words == ["pop"]:
            out.append(items.pop() if items else "empty")
    return shown(out)


@task("Read lines of the form 'name score' from the input, where the score is a whole number. Print the name with the highest score. If several have it, print the first of them.",
      Case("ann 5\nbo 9\ncy 7\n"), Case("x 1\ny 1\n"))
def winner(case):
    return max((line.split() for line in case.lines), key=lambda words: int(words[1]))[0]


# Text


@task("Read one line from the input and print it reversed, letter by letter.",
      Case("hello\n"), Case("été\n"), Case("a b\n"))
def reverse(case):
    return case.lines[0][::-1]


@task("Read one line from the input. Print yes if it is a palindrome when only its letters count and capitals don't matter, and no otherwise.",
      Case("A man, a plan, a canal: Panama\n"), Case("hello\n"), Case("Noon\n"))
def palindrome(case):
    letters = [c.lower() for c in case.lines[0] if c.isalpha()]
    return "yes" if letters == letters[::-1] else "no"


@task("Read one line from the input and print how many vowels it has. The vowels are a, e, i, o and u, small or capital.",
      Case("The quick brown fox\n"), Case("AEIOU xyz\n"), Case("\n"))
def vowels(case):
    return str(sum(c in "aeiou" for c in case.lines[0].lower()))


@task("Read one line from the input and print its longest word. Words are separated by spaces. If several are equally long, print the first.",
      Case("the quick brown foxes\n"), Case("a bb cc\n"))
def longest(case):
    return max(case.lines[0].split(), key=len)


@task("Read all of the input. Print how often each word comes in it, one per line as: word 3. Turn all letters into small letters first. Words are separated by spaces and line ends. Sort by the count, largest first, and then by the word.",
      Case("the hen and the cow\nthe End and\n"), Case("b a b a\n"))
def count_words(case):
    counts = Counter(case.input.lower().split())
    return shown(f"{word} {count}" for word, count in sorted(counts.items(), key=lambda pair: (-pair[1], pair[0])))


@task("Read one line from the input and print it with the first letter of every word as a capital and all others small. Words are separated by single spaces.",
      Case("the QUICK brown fOX\n"), Case("a\n"))
def title(case):
    return " ".join(word[:1].upper() + word[1:].lower() for word in case.lines[0].split(" "))


@task("Read two lines from the input. The first is a whole number k, and the second a text. Move every small letter a to z forward by k places in the alphabet, going from z back to a, and keep all other letters. Print the result.",
      Case("3\nhello, xyz!\n"), Case("25\nabc\n"), Case("13\nuryyb\n"))
def caesar(case):
    k = int(case.lines[0])
    return "".join(chr((ord(c) - 97 + k) % 26 + 97) if "a" <= c <= "z" else c for c in case.lines[1])


@task("Read one line from the input. Shorten it by writing each run of equal letters as the letter and the length of the run, and print that. For example aaabcc becomes a3b1c2.",
      Case("aaabcc\n"), Case("x\n"), Case("zzzzzzzzzzzz\n"))
def runs(case):
    out, line, at = "", case.lines[0], 0
    while at < len(line):
        end = at
        while end < len(line) and line[end] == line[at]:
            end += 1
        out += f"{line[at]}{end - at}"
        at = end
    return out


@task("Read two lines from the input. Print yes if the second has exactly the same letters as the first in some order, and no otherwise. Ignore spaces, and treat capitals like small letters.",
      Case("Listen\nSilent\n"), Case("aab\nabb\n"), Case("dormitory\ndirty room\n"))
def anagram(case):
    a, b = (sorted(line.lower().replace(" ", "")) for line in case.lines)
    return "yes" if a == b else "no"


@task("Read one line with round, square and curly brackets and other letters from the input. Print ok if every bracket is closed by the right one in the right order, and bad otherwise.",
      Case("(a[b]{c})\n"), Case("(]\n"), Case("((\n"), Case("x\n"))
def brackets(case):
    pairs, open_ones = {")": "(", "]": "[", "}": "{"}, []
    for c in case.lines[0]:
        if c in "([{":
            open_ones.append(c)
        elif c in pairs and (not open_ones or open_ones.pop() != pairs[c]):
            return "bad"
    return "bad" if open_ones else "ok"


@task("Read a line such as '12 + 30' from the input: two whole numbers with +, -, * or / between them, separated by single spaces. Print the result. For / print the result with two decimals, and if the second number is 0, print: cannot divide by zero",
      Case("12 + 30\n"), Case("7 / 2\n"), Case("5 / 0\n"), Case("-3 * 4\n"), Case("3 - 10\n"))
def calculate(case):
    a, sign, b = case.lines[0].split()
    a, b = int(a), int(b)
    if sign == "/":
        return "cannot divide by zero" if b == 0 else f"{a / b:.2f}"
    return str({"+": a + b, "-": a - b, "*": a * b}[sign])


@task("Read a whole number from 1 to 3999 from the input and print it as a Roman numeral.",
      Case("1994\n"), Case("4\n"), Case("3888\n"))
def roman(case):
    n, out = int(case.input), ""
    for value, letters in [(1000, "M"), (900, "CM"), (500, "D"), (400, "CD"), (100, "C"), (90, "XC"), (50, "L"), (40, "XL"), (10, "X"), (9, "IX"), (5, "V"), (4, "IV"), (1, "I")]:
        while n >= value:
            out += letters
            n -= value
    return out


@task("Read lines from the input, each with a name and a price separated by a comma. Print them as a table: the name left-aligned to a width of 12, and then the price with two decimals, right-aligned to a width of 8.",
      Case("eggs,0.4\nhay,7.5\nmilk,1200\n"))
def price_table(case):
    return shown(f"{name:12}{float(price):8.2f}" for name, price in (line.split(",") for line in case.lines))


# Files


@task("Print how many lines, words and letters the file text.txt has, as: 3 lines, 7 words, 42 letters. Words are separated by spaces and line ends. Count spaces as letters, but not the ends of lines.",
      Case(files={"text.txt": "The hen\nlays an egg\n\n"}), Case(files={"text.txt": "é\n"}))
def count_file(case):
    text = case.files["text.txt"]
    lines = text.splitlines()
    return f"{len(lines)} lines, {len(text.split())} words, {sum(map(len, lines))} letters"


@task("Copy the lines of the file in.txt that contain the text 'hen' to a new file out.txt, and print how many there were. Then print what is in out.txt.",
      Case(files={"in.txt": "a hen\na cow\nhens\n"}), Case(files={"in.txt": "when\n"}))
def filter_file(case):
    kept = [line for line in case.files["in.txt"].splitlines() if "hen" in line]
    return shown([len(kept)] + kept)


@task("The file sales.csv has the columns product, amount and price, with a first line that names them. Print the total of amount times price over all lines, with two decimals.",
      Case(files={"sales.csv": "product,amount,price\neggs,12,0.40\nhay,3,7.50\n"}), Case(files={"sales.csv": "product,amount,price\n"}))
def csv_total(case):
    rows = [line.split(",") for line in case.files["sales.csv"].splitlines()[1:]]
    return f"{sum(int(amount) * float(price) for _, amount, price in rows):.2f}"


@task("The program is started with the name of a file. Print the file's text in capitals. If there is no such file, print: no file",
      Case(words=["a.txt"], files={"a.txt": "one\ntwo\n"}), Case(words=["b.txt"]))
def capitals(case):
    text = case.files.get(case.words[0])
    return "no file" if text is None else text.upper().rstrip("\n")


@task("The file config.txt has lines of the form key=value. Read a key from the input and print its value, or print: unknown. If a key comes several times, the last one counts.",
      Case("port\n", files={"config.txt": "host=farm\nport=80\nport=8080\n"}), Case("name\n", files={"config.txt": "host=farm\n"}))
def config(case):
    values = dict(line.split("=", 1) for line in case.files["config.txt"].splitlines())
    return values.get(case.lines[0], "unknown")


@task("The files a.txt and b.txt have one name on each line. Print the names that are in both files, sorted, one per line.",
      Case(files={"a.txt": "hen\ncow\ngoat\n", "b.txt": "goat\npig\nhen\n"}), Case(files={"a.txt": "x\n", "b.txt": "x\nx\n"}))
def in_both(case):
    a, b = (set(case.files[name].splitlines()) for name in ("a.txt", "b.txt"))
    return shown(sorted(a & b))


@task("Read all lines of the input and add them to the end of the file log.txt, each on its own line. The file may not exist yet. Then print how many lines the file has.",
      Case("c\nd\n", files={"log.txt": "a\nb\n"}), Case("x\n"))
def log(case):
    return str(len((case.files.get("log.txt", "") + case.input).splitlines()))


@task("The file grid.txt has lines of whole numbers separated by spaces, all with as many numbers. Print the sum of each column on one line, separated by single spaces.",
      Case(files={"grid.txt": "1 2 3\n4 5 6\n"}), Case(files={"grid.txt": "-1\n1\n7\n"}))
def columns(case):
    rows = [[int(n) for n in line.split()] for line in case.files["grid.txt"].splitlines()]
    return " ".join(str(sum(column)) for column in zip(*rows))


# Lists, records and small programs


@task("Read whole numbers from the input, one per line. Print them sorted from the smallest to the largest on one line, separated by single spaces, and leave out numbers that came before.",
      Case("5\n3\n5\n-1\n"), Case("2\n"))
def sort_unique(case):
    return " ".join(map(str, sorted(set(map(int, case.lines)))))


@task("Read a line of whole numbers separated by spaces from the input, already sorted, and then a line with one number. Find that number by binary search and print its position, counted from 0, or -1 if it isn't there. All numbers are different.",
      Case("1 3 5 7 9 11\n7\n"), Case("2 4\n3\n"), Case("8\n8\n"))
def search(case):
    numbers = [int(n) for n in case.lines[0].split()]
    wanted = int(case.lines[1])
    return str(numbers.index(wanted) if wanted in numbers else -1)


@task("Read lines of the form 'name age' from the input. Print the people sorted by age, the youngest first, as: name (age). People of the same age stay in the order of the input.",
      Case("ann 41\nbo 7\ncy 41\ndee 30\n"))
def by_age(case):
    people = [line.split() for line in case.lines]
    return shown(f"{name} ({age})" for name, age in sorted(people, key=lambda person: int(person[1])))


@task("Read lines of the form 'kind name' from the input. Print each kind, in the order in which it first comes, with all its names, as: cow: Bella, Clara",
      Case("cow Bella\nhen Henry\ncow Clara\n"), Case("a b\n"))
def group(case):
    groups = OrderedDict()
    for line in case.lines:
        kind, name = line.split()
        groups.setdefault(kind, []).append(name)
    return shown(f"{kind}: {', '.join(names)}" for kind, names in groups.items())


@task("Read a square grid of whole numbers from the input, one row per line with single spaces between the numbers. Print it turned by a quarter to the right, in the same form.",
      Case("1 2\n3 4\n"), Case("1 2 3\n4 5 6\n7 8 9\n"))
def turn(case):
    rows = [line.split() for line in case.lines]
    return shown(" ".join(row) for row in zip(*rows[::-1]))


@task("Keep bank accounts. Read commands from the input: 'open NAME' makes an account with 0, 'pay NAME AMOUNT' adds a whole amount, 'take NAME AMOUNT' removes it. After each command print the new balance as 'NAME BALANCE', or 'no account' if there is none, or 'not enough' if a balance would go below 0.",
      Case("open ann\npay ann 50\ntake ann 70\ntake ann 20\npay bo 1\n"), Case("take x 1\nopen x\ntake x 1\n"))
def bank(case):
    accounts, out = {}, []
    for words in map(str.split, case.lines):
        name = words[1]
        if words[0] == "open":
            accounts[name] = 0
        elif name not in accounts:
            out.append("no account")
            continue
        else:
            amount = int(words[2]) * (1 if words[0] == "pay" else -1)
            if accounts[name] + amount < 0:
                out.append("not enough")
                continue
            accounts[name] += amount
        out.append(f"{name} {accounts[name]}")
    return shown(out)


@task("Work out expressions in postfix form. Read one line with whole numbers and the signs + - * from the input, separated by single spaces, such as '3 4 + 2 *'. Print the result, or 'error' if a sign has too few numbers before it or more than one number is left at the end.",
      Case("3 4 + 2 *\n"), Case("5 1 2 + 4 * + 3 -\n"), Case("1 +\n"), Case("1 2\n"))
def postfix(case):
    items = []
    for word in case.lines[0].split():
        if word in "+-*":
            if len(items) < 2:
                return "error"
            b, a = items.pop(), items.pop()
            items.append({"+": a + b, "-": a - b, "*": a * b}[word])
        else:
            items.append(int(word))
    return str(items[0]) if len(items) == 1 else "error"


@task("Play the game of life on a grid of 8 by 8 cells that doesn't wrap around. Read 8 lines of 8 letters from the input, where # is a living cell and . a dead one. Print the grid after 4 rounds in the same form. A living cell with 2 or 3 living neighbours stays alive, a dead cell with exactly 3 comes alive, and all others are dead. Each cell has up to 8 neighbours.",
      Case(".#......\n..#.....\n###.....\n........\n........\n........\n........\n........\n"), Case("........\n........\n...#....\n...#....\n...#....\n........\n........\n........\n"))
def life(case):
    grid = [list(line) for line in case.lines]
    for _ in range(4):
        def alive(r, c):
            near = sum(grid[y][x] == "#" for y in range(max(0, r - 1), min(8, r + 2)) for x in range(max(0, c - 1), min(8, c + 2)) if (y, x) != (r, c))
            return near == 3 or (near == 2 and grid[r][c] == "#")
        grid = [["#" if alive(r, c) else "." for c in range(8)] for r in range(8)]
    return shown("".join(row) for row in grid)


@task("Find the shortest way through a maze. Read lines from the input, where # is a wall, . is free, S is the start and E the end. You can move up, down, left and right. Print the smallest number of moves from S to E, or: no way",
      Case("S.#\n..#\n#.E\n"), Case("S#E\n"), Case("S....\n####.\nE....\n"))
def maze(case):
    grid = case.lines
    places = {c: (y, x) for y, line in enumerate(grid) for x, c in enumerate(line) if c in "SE"}
    steps, now = {places["S"]: 0}, [places["S"]]
    for y, x in now:
        for y2, x2 in ((y - 1, x), (y + 1, x), (y, x - 1), (y, x + 1)):
            if 0 <= y2 < len(grid) and 0 <= x2 < len(grid[y2]) and grid[y2][x2] != "#" and (y2, x2) not in steps:
                steps[y2, x2] = steps[y, x] + 1
                now.append((y2, x2))
    return str(steps.get(places["E"], "no way"))


@task("Read shapes from the input, one per line: 'circle R', 'box W H' or 'triangle B H', with decimal numbers. Print the area of each with two decimals. Use 3.14159 for pi. For any other line print: unknown shape",
      Case("circle 2\nbox 2 3.5\ntriangle 4 5\nstar 1\n"))
def areas(case):
    out = []
    for words in map(str.split, case.lines):
        kind, sizes = words[0], [float(word) for word in words[1:]]
        if kind == "circle":
            out.append(f"{3.14159 * sizes[0] ** 2:.2f}")
        elif kind in ("box", "triangle"):
            out.append(f"{sizes[0] * sizes[1] * (1 if kind == 'box' else 0.5):.2f}")
        else:
            out.append("unknown shape")
    return shown(out)


@task("Put 8 queens on a chess board so that none attacks another. Print how many ways there are to do that.")
def queens(case):
    def ways(row, columns, up, down):
        if row == 8:
            return 1
        return sum(ways(row + 1, columns | {c}, up | {row + c}, down | {row - c}) for c in range(8) if c not in columns and row + c not in up and row - c not in down)
    return str(ways(0, frozenset(), frozenset(), frozenset()))
