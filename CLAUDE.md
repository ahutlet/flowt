# CLAUDE.md

Flowt is a compiled systems language. The compiler is written in Flowt, in
`compiler/`, and it emits textual LLVM IR for `clang`. `SPEC.md` is the
authority on the language. Agents write Flowt code and a person who may not
program reads it, so judge every syntax and error message by whether that
person would understand it.

## Commands

```sh
./build.sh                                   # builds the compiler with itself, to build/flowt
./build.sh --starter                         # the same, starting from compiler/starter.tar.gz
./test.sh                                    # every test, with build/flowt
./test.sh --test programs                    # only the .flowt programs in tests/
FLOWT_TEST=for_ ./test.sh --test programs    # only programs whose path contains "for_"
FLOWT_RANDOM=1500 ./test.sh --test random    # more random programs about owners
FLOWT_RANDOM=1500 ./test.sh --test ranges    # the same for math and positions
cd tests/harness && cargo bench              # speed against C, on a quiet machine
build/flowt fmt examples library compiler
build/flowt fix my_program.flowt             # writes what its errors say to write
build/flowt test examples                    # the tests inside of our own programs
build/flowt run examples/thermostat.flowt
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
- The compiler can only use what the starter knows. For something new in the
  language: add it, build, and only then use it in `compiler/`. After that
  `./build.sh --renew` makes a new starter. Do that rarely, it is 1.9 MB.
- The starter brings its own library and runtime, so those here can change. But if
  `compiler/` uses a new function of the library, the starter doesn't have it. So
  before a push run `./build.sh --starter`, as GitHub does.
- A new error code goes into `compiler/codes.txt` too.
- The only Rust is `tests/harness`, the tool that runs the tests, and
  `editors/zed`, because Zed wants its extensions in it.
- Library functions go in `library/`, in Flowt. Only what needs the system or
  would be slow goes in `runtime/library.c`. They never stop the program: they
  fail with a reason, or give something sensible.
- C needs a reason, which stands in `runtime/README.md`. "Slow" counts only if it
  was measured.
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
