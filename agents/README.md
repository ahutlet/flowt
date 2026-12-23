# Can an agent write Flowt?

50 small tasks, each solved in Flowt, Python and C by the same model. Some read
input, some work with text and files, and some are small programs: a bank, a
maze, the game of life. The model gets the task and one example. For Flowt it
also gets the [guide](../docs/guide.md), 1,844 tokens long then, because it has never
seen the language. It has no tools. A program that is wrong comes back with the
error, up to five times.

Tokens are everything the model read and wrote until the program was right,
the guide and the retries included. Measured on 2026-12-22 with Claude Haiku
5.5, one run for each language:

| Language | Solved | At the first try | Tokens per task | Of them written |
|---|---|---|---|---|
| Python | 50 of 50 | 50 | 353 | 227 |
| C | 50 of 50 | 46 | 1,031 | 857 |
| Flowt | 50 of 50 | 36 | 5,096 | 2,096 |

An agent can write working Flowt from the guide alone, but it costs far more
than Python. About half of Flowt's tokens are the guide, read again at each
try. Most of the rest is the model thinking about a language it doesn't know.

## What went wrong, and what changed

In the first run 29 Flowt programs were right at the first try, and since then
36 in each of two runs. The guide was changed after seeing mistakes in these
same tasks, so new tasks may go a little worse.

| Mistake | Change |
|---|---|
| `add copy of name to changing names` needed parentheses | it doesn't any more |
| a `use` line that nothing needs stopped the build | it does no harm now |
| `"{"` for a brace gave an error about quotes | the error now says to write `{{` |
| `part of w from 0 to 1` was taken for one letter | the guide says that the end is included |
| storing or adding a text without `copy of` or `give` | the guide shows it, and the rule stays |

The last one is still the most common mistake. The error says what to write,
so the second try is nearly always right.

## Running it

It needs the `claude` command, `bwrap`, `clang` and a release build of Flowt.
Each program runs in a closed folder without the network.

```sh
python3 agents/run.py flowt python c     # about $0.10
python3 agents/run.py flowt --only maze  # one task, and shows the programs
python3 agents/run.py --report
```

[tasks.py](tasks.py) has the tasks, and `results/` every program that was
written.
