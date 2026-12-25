"""Writes the pages of the book that come from the source code:

    python3 tools/book_pages.py

The library page comes from library/, and the page with all errors from
compiler/codes.txt and the programs in tests/reject/. CI checks that both are up
to date.
"""

import re
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PAGES = ROOT / "book/src/reference"

PARTS = [
    ("text", "Taking text apart, joining it, and finding things in it. Positions count letters from 0."),
    ("lists", "Putting lists in order, and finding things in them."),
    ("patterns", "Finding things in a text by how it looks. [Patterns](/learn/patterns) shows how."),
    ("files", "Files and folders. A path is a text, such as `\"photos/2026/hen.jpg\"`."),
    ("database", "Databases in a file, with SQLite. [Databases](/learn/database) shows how."),
    ("input", "What a person types, and the words after the program's name."),
    ("math", "Rounding, powers, logarithms and angles. [Math](/learn/math) shows how."),
    ("time", "The clock, dates, and waiting."),
    ("json", "The text that most programs on the web answer with."),
    ("tables", "Tables as spreadsheets save them (CSV). [Tables](/learn/tables) shows how."),
    ("programs", "Starting other programs. [Other programs](/learn/programs) shows how."),
    ("options", "The options of a program that is used in a terminal. [Options](/learn/options) shows how."),
    ("pages", "Web pages from files with HTML. [Pages](/learn/pages) shows how."),
    ("shared", "What several answers or rounds of a loop change together."),
    ("logins", "Passwords, and who is signed in on a site. [Logins](/learn/logins) shows how."),
    ("email", "Sending emails. [Emails](/learn/email) shows how."),
    ("codes", "Fingerprints, base64, secret keys, signatures, and locking."),
    ("random", "Random numbers. They are for games and tests, not for keeping secrets."),
    ("bits", "Single bits of a number, for formats and codes that other programs made."),
    ("memory", "Memory that a program looks after itself, only under `unsafe`. It is for building things such as lists."),
    ("network", "Web pages: asking for them, and answering those who ask."),
    ("numbers", "Reading numbers that are written in a text. Every program has this part, without a `use`."),
]


def escaped(text):
    text = text.replace("<", "&lt;").replace("|", "\\|")
    # The book would look for a value in there.
    return re.sub(r"\{\{.*?\}\}", r"<code v-pre>\g<0></code>", text)


CONNECTORS = {"of", "about", "to", "from", "with", "in", "by", "into", "at"}


def read_header(header):
    """How a call looks, with the names of the parameters, and what it gives."""
    words, depth = [], 0
    for word in header.split(" "):
        # What is inside of ( ) belongs to a type.
        words.append((word, depth > 0 or word.startswith("(")))
        depth += word.count("(") - word.count(")")
    call, gives, at = [], [], 0
    while at < len(words):
        word, is_inside = words[at]
        if not is_inside and word == "returns":
            for word, is_inside in words[at + 1:]:
                if word == "needs" and not is_inside:
                    break
                gives.append(word)
            break
        if word == "needs" and not is_inside:
            break
        if word.endswith(":"):
            call.append(word[:-1])
            at += 1
            # The type goes on until a connector with a parameter after it.
            while at < len(words):
                word, is_inside = words[at]
                after = [word for word, _ in words[at + 1:at + 3]]
                starts = word in CONNECTORS and any(
                    after[:at] and after[at - 1].endswith(":") for at in (1, 2)
                    if at == 1 or after[0] in ("changing", "take")
                )
                if not is_inside and (starts or word in ("returns", "needs")):
                    break
                at += 1
            continue
        call.append(word)
        at += 1
    return " ".join(call), " ".join(gives)


def library():
    out = [
        "# The library",
        "",
        "Each part comes in with a line like `use text` at the top of a program. `flowt fix` adds",
        "it for you. This page is made from",
        "[the library itself](https://github.com/ahutlet/flowt/tree/main/library).",
        "",
        "`or fails` means that the call needs an `otherwise`, and `or nothing` that there may be",
        "no value. [Missing and failing](/learn/missing) explains both.",
        "",
        "`count of`, `sum of`, `average of`, `smallest of`, `largest of`, `root of`, `add` and",
        "`remove` are built in and need no `use`.",
        "",
    ]
    for part, about in PARTS:
        out += [f"## {part}", "", about, "", "| Call | Gives | |", "|---|---|---|"]
        comment, things, thing = [], [], None
        for line in (ROOT / f"library/{part}.flowt").read_text().splitlines():
            if line.startswith("#"):
                comment.append(line[1:].strip())
                continue
            if line.startswith("public to "):
                call, gives = read_header(line.removeprefix("public to "))
                if gives == "nothing or fails":
                    gives = "or fails"
                out.append(f"| `{call}` | {escaped(gives)} | {escaped(' '.join(comment))} |")
            elif line.startswith("public thing "):
                thing = (line.removeprefix("public thing "), " ".join(comment), [])
                things.append(thing)
            elif thing and line.startswith("    ") and not line.strip().startswith("#"):
                thing[2].append(line.strip())
            elif not line.startswith("    "):
                thing = None
            comment = []
        for name, words, fields in things:
            out += ["", f"A **`{name}`** has " + ", ".join(f"`{field}`" for field in fields) + ". " + words]
        out.append("")
    return "\n".join(out).rstrip() + "\n"


GROUPS = {
    "E01": "How the code is written",
    "E02": "Names, types and calls",
    "E03": "Who owns a value",
    "E09": "While a program runs",
}


def errors():
    source = (ROOT / "compiler/codes.txt").read_text()
    codes = re.findall(r"(?m)^(E\d{4})  (.+)$", source)
    examples = {}
    paths = sorted((ROOT / "tests/reject").glob("*.err")) + sorted((ROOT / "tests/stop").glob("*.err"))
    # Every test that failed ends with an empty line.
    for path in paths + [ROOT / "tests/testing/wrong.out"]:
        text = path.read_text()
        if path.suffix == ".out":
            blocks = re.findall(r"(?m)^E\d{4} (?:.+\n)+", text)
            text = "".join(block for block in blocks if ", and not " in block)
        for block in re.split(r"(?m)^(?=E\d{4} )", text):
            if block.strip():
                code = block[:5]
                block = re.sub(r"^(E\d{4}) \S+/(\S+) line", r"\1 \2 line", block.rstrip())
                # A short one in plain letters says it best.
                rank = lambda block: (not block.isascii(), len(block))
                if "tests/" not in block and (code not in examples or rank(block) < rank(examples[code])):
                    examples[code] = block
    out = [
        "# All errors",
        "",
        "Every error has a code, the line, what is wrong, and mostly a `Fix:` that says what to",
        "write. `flowt fix` does many of those by itself. The examples here are real: they come",
        "from Flowt's own tests.",
        "",
    ]
    group = None
    for code, about in codes:
        if code[:3] != group and code[:3] in GROUPS:
            group = code[:3]
            out += [f"## {GROUPS[group]}", ""]
        elif group is None:
            group = "E01"
            out += [f"## {GROUPS[group]}", ""]
        out += [f"### {code}", "", escaped(about), ""]
        if code in examples:
            out += ["```text", examples[code], "```", ""]
    return "\n".join(out).rstrip() + "\n"


if __name__ == "__main__":
    PAGES.mkdir(parents=True, exist_ok=True)
    (PAGES / "library.md").write_text(library())
    (PAGES / "errors.md").write_text(errors())
