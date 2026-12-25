# Changes

## 0.7.0

- **A new version of Flowt can't break a program any more by having more in its library.** If
  your program or a library beside it has a function, a thing, a constant or a library with the
  same name as one of Flowt's, yours is meant. That was an error before.

New parts of the library:

- **`use math`**: rounding, powers, logarithms, sines and `pi`. It is written in Flowt, so a
  number comes out the same on every computer. `flowt fix` turns `math.floor(x)`,
  `round(x, 2)` and the like into it.
- **`use pages`** makes web pages from HTML files with places such as `{{hen.name}}`. What
  visitors typed can't change the page, wherever it goes.
- `use email` sends emails, also with HTML and files, and only over a safe connection. It was
  only tried with servers made for testing so far.
- `use patterns` finds things in a text by how it looks: `"<year>-<month>-<day>"`. No text can
  make it slow, and a slip in a pattern is an error before the program runs.
- `use options` reads words such as `--port 9000` into a thing with the settings.
- `use shared` is for what several answers of a site change together, such as a count.

More in the parts that were there:

- Files: `delete_folder`, `all_files`, `everything in folder`, `is_link`, `append_bytes`,
  `temporary_folder`, the parts of a path, and `file_lines` for files that are too large to read
  at once.
- Databases: `all_or_nothing` for changes that belong together, and `rows_changed`.
- Asking other sites: `answer_for WebRequest(...)` can send and get what isn't text.
- Codes: `locked bytes with key` and `unlocked bytes with key`, for what nobody else may read.
- `json_page`, `readable_json`, `world_time`, `record_page`, `show_problem` and `end_program`.

The [guest book](https://github.com/ahutlet/flowt/tree/main/examples/guest_book) in the
examples is a whole site with these: templates, a database, a login for its owner, and a
Dockerfile.

Better sites:

- **Nobody can try many passwords:** `may_sign_in name from request with key`. The tries still
  count after a restart. With `signed_in_since`, a site can sign somebody out everywhere.
- **Films play on iPhones too.** Files go out bit by bit, browsers can ask for a part of one,
  and they don't get a file again that they already have.
- One visitor could keep everybody else out by opening 512 connections. Now those who only
  sit there make room.
- After Ctrl+C or `docker stop`, a site finishes its answers, and the program goes on after
  `serve`.
- A program can do other work beside its site, with a second round of a parallel loop.
- A form that another site sends in the name of a visitor counts as sent by nobody.
- `request.visitor` is the address of whoever asks. `file_page` finds the `index.html` of a
  folder. `values_for "day" in request` has all ticks with one name.

Mistakes that are gone:

- **`last_id` could give one visitor the number of another visitor's new row.** Each answer now
  gets its own.
- In the hour that clocks show twice in autumn, a `Time` was an hour off. Now it knows which of
  the two it is: `is_repeated`.
- `password_hash of ""` worked, so a forgotten setting could be a password. Now it fails.
- `time_from "2026-02-29"` said that this looks wrong. Now it says that February has 28 days.
- `files in` had pipes in its list, and reading one could wait for ever.
- Many errors for what other languages write, or for a forgotten word, say what to write.

## 0.6.1

- **`flowt add github.com/someone/charts`** puts a library from somebody else beside your
  program. It says first what the library is, and whether it has C or uses files, the
  network, databases or other programs. `flowt update` and `flowt remove` go with it, and
  anybody can [make a library](https://ahutlet.github.io/flowt/learn/libraries).

New parts of the library:

- `use logins` stores passwords safely and knows who is signed in on a site.
- `use programs` starts other programs and reads what they say.
- `use tables` reads and writes tables from spreadsheets (CSV).
- `use codes` has fingerprints, base64, secret keys and signatures.
- Sites can take files: `uploads of request`. `cookies of request` and `response.cookies`
  are what a browser keeps.

Changed:

- A site used to refuse what isn't text. Now `request.bytes` has it, and `request.body` is
  empty.
- A program that has a library of its own called `codes`, `logins`, `programs` or `tables`
  gets Flowt's with `use`. Give yours another name, or use its path:
  `use "libraries/tables.flowt"`.

Corrected:

- A text in a list shows a carriage return as `\r`, the way it is written in code.

## 0.6.0

- **Programs start much sooner.** What is under every program is built once and kept, so
  `flowt run` takes about 0.05 seconds for a small program, and took 0.3.
- **More of Flowt is written in Flowt**: JSON, numbers, dates, files, sorting, and what the
  web says before a page. About 4,700 lines of C are left under a program.

New in the language and the library:

- `use bits` has functions for single bits and for math that goes around, such as
  `shared_bits of a with b`.
- `use memory` gives a program memory that it looks after itself, only under `unsafe`. A
  list written with it is as fast as the built-in one.
- A thing can say how it is copied and freed: `copied by copy_row` and `freed by free_row`.
- `changed_at path` says when somebody last wrote into a file.

Faster:

- Sorting takes about half the time. Looking for an item in a list, and comparing lists,
  takes up to six times less.
- `Float from "2.5"` is three to four times as fast for ordinary numbers, and showing long
  decimals about six times.
- Checking that bytes are text is nearly three times as fast for English.
- `text_bytes of word` makes no copy while nobody changes the bytes or the text. Going
  through the bytes of a text is nearly as fast as in C.
- Tables that are constants are a part of the program itself, so nothing has to make them
  when it starts.

Slower: reading JSON takes about 12% longer.

Corrected:

- If JSON has two mistakes in one place, the reason names the one that breaks it.
- An answer from the web without a status no longer gets one from its body.
- `make_folder` says it if a link is in the way.
- The error for a `use` that doesn't exist names all parts of the library.
- `flowt fmt` no longer gives up on a line with `- =` in it, which is a mistake anyway.

## 0.5.0

- **The compiler is written in Flowt now**, and builds itself. To build Flowt from its
  source you need only clang. Installing works as before.

New in the language:

- A thing or a choice can contain itself, which is how trees and lists of any kind are
  written: `next: Chain or nothing`.
- Files can use each other.
- One call can change one part of a thing and use another: `feed changing farm.hens with
  farm.corn`.
- A function that changes something can stand alone on its line, also if it returns
  something that nobody needs.
- `is` with a shape works for a choice that may be missing.
- After `if name is in ages` the compiler knows that `ages[name]` is there.
- In a `check`, a call that can fail needs no `otherwise` anywhere, and `check a and b` says
  which of the two is wrong.
- `\r` in a text is a carriage return.

Better help:

- Habits from other languages, such as `x == 1 && y`, `{"a": 1}`, `list.append(3)`, `f"{x}"`,
  `null` or `enum`, get an error that says what to write in Flowt. `flowt fix` writes it
  where there is only one way to mean it. It can often [turn a small program in Python
  or JavaScript into Flowt](https://ahutlet.github.io/flowt/start/other-languages).
- `flowt fix` puts parentheses where they were meant in more cases, mends braces in texts of
  one line, and never renames a type or a shape. `flowt fmt` leaves a `use` line in the wrong
  place for its error to explain.

Faster:

- **Queues:** `remove at 0` takes no longer for a long list than for a short one. A queue of
  300,000 numbers took 3.7 seconds, and now a few thousandths of one.
- A loop over a picture or a board looks once before it starts whether every position is in
  the list, and maps with number keys find a key faster. The benchmark that blurs a picture
  takes a third less time, and the one with a map a quarter less.
- Adding to a text in a field or a list, dates in a parallel loop, `items of list from a to b`
  far into a list, and building a program with thousands of lines or long tables.

Fixed:

- A list without gaps was accepted as a `List of (any Item or nothing)`, which read the wrong
  memory. It is an error now, like it is for a `List of (Int or nothing)`.
- A function with `any` that stores nothing in a value, such as `to empty changing place: any
  Value or nothing`, stored it in the wrong place after a check with `is not nothing`.
- `read_json` and `read_rows` can store `nothing` in a value that may be missing, also after
  the program knew that something was in it.
- If rounds of a parallel loop stop with an error, it is always the first of them that is
  shown, after everything that the rounds before it printed.
- In JSON a shape is its name as the key of a map too: `{"Sunday": 2}`.
- `remove -13 from changing seen` works. The minus was read as "remove minus 13".
- Web sites answer strange and slow requests more strictly.

## 0.4.0

- Texts can go over several lines, between `"""` and `"""`. `flowt fix` mends the braces
  in a page with styles or scripts that was pasted into one.
- A field can have a usual value, such as `people: Int = 1`, and a new thing can leave it
  out. A `Response` has them: `Response(body: "Hello")` is enough.
- `fail "Say which file to read."` outside a function ends the program with only that
  sentence. Before, it also showed the code of the error and the line. `otherwise fail`
  still does, and so does `--json`.
- The guide for agents is shorter. Dates, JSON, databases and the network are
  on a [second page](https://ahutlet.github.io/flowt/agents/library), for programs that
  need them. `flowt skills` installs both.

## 0.3.2

- **Editors:** VS Code and Grok Build (formerly Cursor) now show mistakes while you
  type, write fixes and explain words, and have a button beside each test. The extension
  is the file `flowt.vsix` here. [Neovim and
  Helix](https://ahutlet.github.io/flowt/start/editor) are new.
- `flowt test --json` says which test a failure belongs to.
- `flowt fix` puts a new `use` line above a comment that belongs to what comes next.

## 0.3.1

- **Databases:** `use database` keeps things in a file, with SQLite. `run_sql_with`
  puts a thing or a list of them in, and `read_rows` fills a list from a table. SQLite
  comes with Flowt and goes into your program, so nothing has to be installed. The
  first program with a database takes about 20 seconds longer to build.
- **Editors:** an [extension for Zed](https://ahutlet.github.io/flowt/start/editor), with
  mistakes while you type and an explanation of the word you point at. `flowt lsp` is a
  language server that other editors can use too.
- **Settings:** `setting "FARM_PASSWORD"` reads an environment variable.
- **`encoded of`** makes a text ready for a web address.
- Ending `flowt run` ends the program too. Before, the program could go on alone.
- `flowt test` could stop on a Mac when it built several files at the same moment.
- `flowt fix` formats a file even if nothing else is wrong with it, and finds a missing
  `use` inside of `Hen(...)` and lists.
- Clearer errors for `exit`, for `or fails` in the wrong place, for changing what a loop
  goes through, and for a page that isn't JSON at all.
- `save` replaces a file in one step, so nobody ever sees half of it, and the old one
  stays if the disk is full.

If a function of yours is called `setting` and its file has `use input`, or `encoded` with
`use network`, Flowt asks you to rename it.

## 0.3.0

- **Tests:** a program can say what has to be true, in lines like
  `check price of 12 at 45 is 5.4`. `flowt test` does the tests in a file or a folder,
  and shows what came out instead if one fails.
- **JSON:** `json_of` turns any value into JSON, and `read_json` fills a thing or a
  list from it. `number_at "days.0.high" in page` takes out one value.
- **Dates:** `time_from` reads one, `in_days` and `in_months` count on from it, and
  `days_from` says how far apart two are. There are also `weekday` and `month_name`.

New functions in a part of the library can have the same name as one of yours, and then
Flowt asks you to rename yours. In `time` these are `days_from`, `in_days`, `in_months`,
`in_seconds`, `month_name`, `seconds_at`, `seconds_from`, `time_at`, `time_from` and
`weekday`.

## 0.2.0

- **`flowt skills`** teaches your agents Flowt: one skill for writing programs, and
  one for explaining them to someone who doesn't program.
- **A book:** [ahutlet.github.io/flowt](https://ahutlet.github.io/flowt/), with an
  introduction for people who have never programmed, and every function and error.
- **The internet:** `fetch` opens `https://` addresses, and follows pages that have
  moved. `send_request` sends any kind of request, and `connect` talks to programs
  that aren't websites.
- **Files that aren't text,** such as pictures: `file_bytes`, `save_bytes`,
  `fetch_bytes`, and `file_page` to show them on a site.
- **Tables:** the columns of numbers on several lines line up, and `flowt fmt` keeps
  them so.
- **Library:** `filled with 0 by 240` makes a list, `program_folder` finds the files
  that belong to a program, and `serve_sharing` answers visitors from tables that
  aren't copied.
- What a program printed goes out while it waits for a line of input.
- A mistake inside of `( )` says what is wrong there, and no longer that the bracket
  is never closed.

A program that makes a `Response` by hand has to change: add `bytes: nothing` to it.

## 0.1.0

The first release. Flowt is a compiled language that reads like instructions:
agents write it, and people can follow it.

- **Install:** `curl -fsSL https://raw.githubusercontent.com/ahutlet/flowt/main/install.sh | sh`
  on Linux or a Mac. Flowt needs `clang` 18 or newer to build programs.
- **Start with** [two minutes and a game of chess](https://github.com/ahutlet/flowt/blob/v0.1.0/docs/start.md).
- **The language:** lists, maps, sets, things, choices, functions for any type,
  values that may be missing, functions that can fail, loops on several cores,
  and C libraries. Memory is checked when a program is built.
- **The library:** text, files, input, sorting, random numbers, the clock, and
  web pages over `http://`.
- **The tools:** `run`, `build`, `check`, `fix`, `fmt` and `outline`, and an
  extension for VS Code in `editors/vscode`.

Tested on Linux (x86-64 and ARM) and on Intel Macs. The file for Macs with Apple
chips is built the same way, but nobody has tried it yet.

It is early: the language will still change.
