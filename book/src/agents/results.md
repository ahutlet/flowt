# How well agents do

We let the same small model solve the same tasks in three languages. It knows Python and C
from millions of programs. Flowt it only knows from the [guide](/agents/guide), which it
gets with each task.

| Language | Solved | At the first try | Tokens per task |
|---|---|---|---|
| Python | 50 of 50 | 50 | 353 |
| C | 50 of 50 | 46 | 1,031 |
| Flowt | 50 of 50 | 47 | 3,590 |

The guide was improved while looking at these tasks. So there are 25 more that nobody
looked at before measuring:

| Language | Solved | At the first try | Tokens per task |
|---|---|---|---|
| Python | 25 of 25 | 24 | 331 |
| C | 25 of 25 | 24 | 840 |
| Flowt | 25 of 25 | 24 | 3,514 |

An agent writes working Flowt from two pages of guide. It costs about ten times as much as
Python, half of it for reading the guide. An agent that writes several programs reads it
only once.

Measured with Claude Haiku 5.5 on 2026-12-22 and 23, before Flowt 0.2.0. The guide had
about 1,900 tokens then and has 2,050 now. Nobody has measured with the new one yet. The
tasks, every program that was written, and how to repeat it are in
[agents](https://github.com/ahutlet/flowt/tree/main/agents).

## The other half

Whether people can read it is harder to measure, and nobody has done that properly yet. If
you have never programmed, the
[ten questions](https://github.com/ahutlet/flowt/blob/main/docs/reading_test.md) take a
quarter of an hour. [Tell us](https://github.com/ahutlet/flowt/issues) where you got stuck.
