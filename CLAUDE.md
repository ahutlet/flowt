# CLAUDE.md

Flowt is a compiled systems language. The compiler is in Rust with no
dependencies, and it emits textual LLVM IR for `clang`. `SPEC.md` is the
authority on the language. Agents write Flowt code and a person who may not
program reads it, so judge every syntax and error message by whether that
person would understand it.

## Commands

```sh
cargo build --release
cargo test                                   # everything
cargo test --test programs                   # only the .flowt programs in tests/
FLOWT_TEST=for_ cargo test --test programs   # only programs whose path contains "for_"
cargo test --release --test itself           # the compiler in Flowt says the same as this one
FLOWT_COMPILER=path/to/flowt cargo test      # the tests that start "flowt" use this one
FLOWT_RANDOM=1500 cargo test --release --test random --test ranges   # more random programs
cargo bench                                  # speed against C, on a quiet machine
cargo clippy --all-targets -- -D warnings
cargo fmt --check
./target/release/flowt fmt examples library compiler
./target/release/flowt fix my_program.flowt  # writes what its errors say to write
./target/release/flowt test examples         # the tests inside of our own programs
./target/release/flowt run examples/thermostat.flowt
```

## Testing rules (SPEC.md section 16)

- Every example in the spec is a test. One that needs a later milestone is
  kept and marked with that milestone.
- Each test is a `.flowt` file with its expected output or expected error code.
- Every bug gets a test before it gets a fix.
- Never weaken a test or a safety rule to make something pass.

Write the tests for a feature first, including programs that must be rejected.

## Compiler rules (SPEC.md section 15)

- Keep parsing, types, ownership and code generation as separate stages with
  their own data structures.
- Give the type system room for generics and choice types. Don't hard-code the
  built-in types throughout the compiler.
- Keep list and text operations in the runtime library where possible, so they
  can later be rewritten in Flowt.
- Don't assume a 64-bit desktop target outside the code generator.
- The ownership checker records which value each borrow came from.
- Keep the reserved words reserved.
- `compiler/` is the compiler in Flowt itself. A change to a stage in `src/`
  goes there too; `tests/itself.rs` compares what both say about every program
  here, and the text that they write for LLVM.
- Library functions go in `library/`, in Flowt. Only what needs the system or
  would be slow goes in `runtime/library.c`. They never stop the program: they
  fail with a reason, or give something sensible.
- When a shortcut would block something in section 15, stop and ask.

## Working rules

- Build one milestone at a time. At the end of each: run everything, show one
  real Flowt program with its output, say what is weak, and stop for a go-ahead.
- If the spec is wrong, say so and propose a change. Don't work around it.
- Error codes never change meaning. A new kind of error gets a new code.
- Commit when the tests pass, and push. Messages are `Area: what changed`, with
  no trailers.
- Public text (docs, comments, errors, commits) is plain and short, in Canadian
  spelling. No em dashes, hype or filler.
