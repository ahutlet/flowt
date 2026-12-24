# Benchmarks

Six programs, each written in Flowt and in C with the same steps.
`cd tests/harness && cargo bench` builds both with the same clang and `-O3`, checks that they print the same, runs
them in turns seven times, and shows the fastest time of each.

| Program | Flowt | C | Flowt takes |
|---|---|---|---|
| `n_body` | 0.30 s | 0.30 s | the same time |
| `spectral_norm` | 0.35 s | 0.35 s | the same time |
| `matrix` | 0.26 s | 0.26 s | the same time |
| `sort` | 0.85 s | 0.79 s | 8% longer |
| `number_map` | 0.40 s | 0.21 s | 91% longer |
| `blur` | 0.28 s | 0.14 s | 105% longer |

Measured on 2026-12-23 on an Intel i5-1135G7 with Linux and clang 23.1.5.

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

**Blur** checks nine positions for each point of the picture. That they are all
right follows from the width and the height, and Flowt doesn't see that yet. With
the same check in C, C takes 70% to 80% longer than without it.

Not in the table: a function that does little but call itself, such as `fib`,
takes 60% longer. C turns half of those calls into a loop. In Flowt recursion
without an end has to stop with an error, so they stay calls.
