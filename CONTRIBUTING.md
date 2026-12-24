# Contributing to Flowt

Thank you for helping. You don't have to write code for it: telling us that an error message
made no sense is worth as much as a fix.

## Without code

- **Something is wrong or hard to understand?** Open an
  [issue](https://github.com/ahutlet/flowt/issues) with the program, what Flowt said, and what
  you expected. The smaller the program, the better.
- **Something about security?** Please don't write down how it works where everybody can read
  it. Open an issue that only says that there is something, and you will hear how to send the
  rest.
- **Made something with Flowt?** Give it a home of its own. A
  [library](https://ahutlet.github.io/flowt/learn/libraries) needs no permission from anybody.

## The idea behind it

Agents write Flowt, and a person who may not program reads it. When something can be easy to
write or easy to read, reading wins. [SPEC.md](SPEC.md) is the authority on the language. For
a change of the language, open an issue first and show a program before and after, so that
nobody works for nothing.

## Build it

You need `clang`, and Rust for the tool that runs the tests.

```sh
./build.sh                                   # builds the compiler with itself, to build/flowt
./test.sh                                    # every test, which takes a few minutes
FLOWT_TEST=for_ ./test.sh --test programs    # only programs whose path contains "for_"
```

`compiler/` is the compiler, and `library/` what programs can use. Both are written in Flowt.
`runtime/` is the C underneath, and [its page](runtime/README.md) says why each part is in C.
The [book](https://ahutlet.github.io/flowt/inside/compiler) explains how the parts of the
compiler work together.

## A change

1. **The test comes first.** Put a small program into `tests/run/` with what it should print,
   or into `tests/reject/` with the error it should get. See that it fails, and then make it
   pass.
2. **Never weaken a test or a safety rule** to make something pass. If a test is wrong, say
   why.
3. **Error codes keep their meaning.** A new kind of error gets a new code in
   `compiler/codes.txt`.
4. **Format it:** `build/flowt fmt compiler library examples`.
5. **Say it in the docs** if people will notice it: `SPEC.md`, the book, and `CHANGELOG.md`.
   `python3 tools/book_pages.py` writes the pages that come from the code.
6. Run `./build.sh --starter` and `./test.sh`, and open a pull request. One change at a time is
   easier to read.

Text for people is short and plain, in Canadian spelling. An error says what is wrong, where,
and what to write, in words that don't need a background in programming.

## With an agent

Agents are welcome, and [CLAUDE.md](CLAUDE.md) has the rules for them. You answer for what you send: read it, run the tests yourself, and say what
you didn't check.

## Licence

Flowt has the [MIT licence](LICENSE). By sending a change you agree that it is under the same
one.
