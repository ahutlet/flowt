# Tests

This needs Flowt 0.3.0 or newer. `flowt --version` says which one you have.

A test is a promise about a program, with examples. You can read it without knowing how the
program works:

```flowt
to price of eggs: Int at cents: Int returns Float or fails
    if eggs < 0, fail "There are no {eggs} eggs."
    return Float of (eggs * cents) / 100

test "a dozen eggs, and none"
    check price of 12 at 45 is 5.4
    check price of 0 at 45 is 0

test "fewer than none"
    check price of -1 at 45 fails
```

`flowt test eggs.flowt` does them:

```txt
eggs.flowt
  passed  a dozen eggs, and none
  passed  fewer than none

All 2 tests passed.
```

If somebody breaks the function later, the test says what came out instead:

```txt
eggs.flowt line 5, "a dozen eggs, and none"
E0911 eggs.flowt line 6
        check price of 12 at 45 is 5.4
              ^^^^^^^^^^^^^^^^^
This is 5.0, and not 5.4.
```

Then either the program is wrong or the example is. Only you can say which.

## What can be checked

| Line | Is right if |
|---|---|
| `check count of hens is 3` | both are the same |
| `check price < 10` | that is true. Every comparison works, also `is in` and `is not nothing` |
| `check price of -1 at 45 fails` | the call fails |
| `check price of -1 at 45 fails with "There are no -1 eggs."` | it fails with this reason |

`check a and b` checks both, and says which of them isn't true. A call that can fail needs no
`otherwise` in a check: if it fails, the test does too.

The lines of a test can do anything else that a program does, such as storing something
first. A test only sees functions, constants and what it stores itself. Each one starts
fresh, so they can't get in each other's way.

Decimals are compared the way people write them. `0.1 + 0.2` is really
0.30000000000000004, but a check says that it is 0.3.

## When they run

Only `flowt test` does the tests. `flowt run` and `flowt build` leave them out, so they
cost nothing. Without a name, `flowt test` does all of them in this folder.
