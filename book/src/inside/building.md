# Building and testing it

All you need is `clang` 18 or newer.

```sh
git clone https://github.com/ahutlet/flowt
cd flowt
./build.sh
./build/flowt run examples/thermostat.flowt
```

The compiler is written in Flowt, so something has to build the first one. That is in
`compiler/starter.tar.gz`: an earlier compiler, already translated for clang. It builds the
compiler here, which then builds itself. That takes less than a minute.

| Command | Does |
|---|---|
| `./build.sh` | builds the compiler in `compiler/` with the one in `build/`, and then with itself |
| `./test.sh` | runs all tests. What runs them is a tool in [Rust](https://rustup.rs), so this needs 1.88 or newer |
| `FLOWT_TEST=for_ ./test.sh --test programs` | runs only the test programs with "for_" in their path |
| `./build/flowt test examples` | does the tests that the examples have themselves |
| `cd tests/harness && cargo bench` | compares the speed with C, on a quiet computer |
| `python3 tools/book_pages.py` | makes the pages about the library and the errors |
| `cd book && npm ci && npm run dev` | shows this book while you write on it |

## Changing something

- If the compiler starts to use something new in the language, the starter doesn't know that
  yet. First add it to the language and build, then use it, and run `./build.sh --renew`.
- Every bug gets a test before it gets a fix.
- A test is a `.flowt` file in `tests/run`, `tests/stop` or `tests/reject`, with what it
  prints, or with the errors it has to give.
- Judge every word and every message by whether someone who has never programmed would
  understand it. If not, that is a bug.

An [issue](https://github.com/ahutlet/flowt/issues) that says "I didn't understand this line"
is as welcome as a fix.
