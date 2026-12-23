# Building and testing it

You need [Rust](https://rustup.rs) 1.88 or newer, and `clang` 18 or newer.

```sh
git clone https://github.com/ahutlet/flowt
cd flowt
cargo build --release
./target/release/flowt run examples/thermostat.flowt
```

| Command | Does |
|---|---|
| `cargo test` | runs all tests |
| `FLOWT_TEST=for_ cargo test --test programs` | runs only the test programs with "for_" in their path |
| `./target/release/flowt test examples` | does the tests that the examples have themselves |
| `cargo bench` | compares the speed with C, on a quiet computer |
| `python3 tools/book_pages.py` | makes the pages about the library and the errors |
| `cd book && npm ci && npm run dev` | shows this book while you write on it |

## Changing something

- Every bug gets a test before it gets a fix.
- A test is a `.flowt` file in `tests/run`, `tests/stop` or `tests/reject`, with what it
  prints, or with the errors it has to give.
- Judge every word and every message by whether someone who has never programmed would
  understand it. If not, that is a bug.

An [issue](https://github.com/ahutlet/flowt/issues) that says "I didn't understand this line"
is as welcome as a fix.
