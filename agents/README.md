# Can an agent write Flowt?

50 small tasks, each solved in Flowt, Python and C by the same model. Some read
input, some work with text and files, and some are small programs: a bank, a
maze, the game of life. The model gets the task and one example. For Flowt it
also gets the [guide](../docs/guide.md), because it has never seen the language. It has no tools. A Flowt program goes through `flowt
fix` first, which costs no tokens. A program that is wrong comes back with the
error, up to five times.

Tokens are everything the model read and wrote until the program was right, the
guide and the retries included. Measured with Claude Haiku 5.5, one run for each
language, Flowt on 2026-12-23 and the others the day before. The guide had about
1,900 tokens then. It has 2,050 now, and nobody has measured with that one yet.
What these tasks don't need, such as dates and databases, is on a
[second page](../docs/library.md):

| Language | Solved | At the first try | Tokens per task | Of them written |
|---|---|---|---|---|
| Python | 50 of 50 | 50 | 353 | 227 |
| C | 50 of 50 | 46 | 1,031 | 857 |
| Flowt | 50 of 50 | 47 | 3,590 | 1,414 |

The guide and `flowt fix` were changed after seeing mistakes in these same tasks.
So there are 25 [fresh tasks](fresh_tasks.py), written after that. Nothing was
changed because of how they went:

| Language | Solved | At the first try | Tokens per task | Of them written |
|---|---|---|---|---|
| Python | 25 of 25 | 24 | 331 | 208 |
| C | 25 of 25 | 24 | 840 | 716 |
| Flowt | 25 of 25 | 24 | 3,514 | 1,307 |

An agent can write working Flowt from the guide alone, but it costs ten times as
much as Python. Half of that is reading the guide. An agent that writes several
programs reads it once. Most of the rest is the model thinking about a language
it doesn't know.

## What went wrong, and what changed

In the first run 29 Flowt programs were right at the first try, at the end of the
first day 36, and now 47. The tokens fell from 5,096 to 3,590.

| Mistake | Change |
|---|---|
| storing or adding a text without `copy of` or `give` | `flowt fix` writes it, and the reader still sees it. For things and lists the agent has to decide |
| no `use` line for a part of the library | `flowt fix` adds it |
| a call inside a call, or math at its end, without parentheses | `flowt fix` adds them |
| `add x to list` without `changing` | the same, but only for `add` and `remove` |
| `add copy of name to changing names` needed parentheses | it doesn't any more |
| a `use` line that nothing needs stopped the build | it does no harm now |
| `"{"` for a brace gave an error about quotes | the error now says to write `{{` |
| `joined from numbers with ", "` only took texts | it takes anything |

## Running it

It needs the `claude` command, `bwrap`, `clang` and Flowt itself, built with `./build.sh`.
Each program runs in a closed folder without the network.

```sh
python3 agents/run.py flowt python c     # about $0.10
python3 agents/run.py flowt --only maze  # one task, and shows the programs
python3 agents/run.py flowt --fresh       # the fresh tasks
python3 agents/run.py --report
```

[tasks.py](tasks.py) has the tasks, and `results/` every program that was
written.
