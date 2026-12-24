# Benchmarks

Ten programs, each written in Flowt and in C with the same steps.
`cd tests/harness && cargo bench` builds both with the same clang and `-O3`, checks that they print the same, runs
them in turns seven times, and shows the fastest time of each.

| Program | What it does | Flowt | C | Flowt takes |
|---|---|---|---|---|
| `n_body` | moves planets | 0.30 s | 0.30 s | the same time |
| `spectral_norm` | math with a large table | 0.36 s | 0.35 s | the same time |
| `matrix` | multiplies tables | 0.27 s | 0.29 s | 9% less time |
| `sort` | sorts numbers | 0.86 s | 0.80 s | 8% longer |
| `words` | counts words in a map | 0.28 s | 0.24 s | 15% longer |
| `trees` | makes and counts trees | 0.35 s | 0.26 s | 34% longer |
| `number_map` | counts numbers in a map | 0.29 s | 0.21 s | 36% longer |
| `blur` | blurs a picture | 0.19 s | 0.14 s | 36% longer |
| `fib` | a function that calls itself | 0.99 s | 0.61 s | 63% longer |
| `collatz` | halves and triples numbers | 0.70 s | 0.42 s | 68% longer |

Measured on 2026-12-24 on an Intel i5-1135G7 with Linux and clang 23.1.5. A few
percent change from one time to the next, so `matrix` isn't really faster.

## Where the time goes

**n-body** is the same math on decimals over and over, with no checks left in
it, so it takes as long as in C.

**Spectral norm** and **matrix** multiply whole numbers in their innermost loops,
and the answers could be too large. Flowt looks at the numbers once before such a
loop. If all of them are below a billion nothing in it can get too large, and a
version of the loop without those checks runs.

**Sort** looks at list items in an order that nothing can predict, so every
position is checked. C with the same check takes about as long as Flowt.

**The map** waits for the memory most of the time. Flowt keeps what is in a map in
the order in which it was added, so each lookup goes to two places. The C program
has no such map to use, and its own small table only fits these numbers. Rust's
`HashMap` takes 0.35 s for the same.

**Blur** adds up nine points for each point of the picture. Before the loop, Flowt works
out how high the positions can get, which is `width * height - 1`, and looks once
whether the list is that long. So no position is checked in the loop. What is left is a
check after each of the nine additions, because the sum could be too large.

**Words** makes a text for each word before it looks that up. C does that on the
stack, and in Flowt each text has memory of its own.

**Trees** are pieces of memory that point at each other. In Flowt a part also says
whether it is there, each call looks whether there is room for more, and a tree is
freed in a way that works for any depth.

**Fib** does little but call itself. C turns half of those calls into a loop. In Flowt
recursion without an end has to stop with an error, so they stay calls, and each
looks whether there is room for more.

**Collatz** triples numbers that could get too large, so Flowt checks that. C can do
both cases of the loop at once and pick one, and with a check that isn't possible.
Nobody can predict which case comes, and a wrong guess costs the processor time.
