# Benchmarks

Three programs, each written in Flowt and in C with the same steps. `cargo
bench` builds both with the same clang and `-O3`, checks that they print the
same, runs them in turns seven times, and shows the fastest time of each.

| Program | Flowt | C | Flowt takes |
|---|---|---|---|
| `n_body` | 0.30 s | 0.30 s | the same time |
| `spectral_norm` | 0.39 s | 0.35 s | 12% longer |
| `sort` | 0.87 s | 0.79 s | 10% longer |

Measured on 2026-12-22 on an Intel i5-1135G7 with Linux and clang 23.1.5.

## Where the time goes

**n-body** is the same math on decimals over and over, with no checks left in
it, so it takes as long as in C.

**Spectral norm** multiplies two whole numbers in its innermost loop, and the
answer could be too large. That check has to stay, and it is the whole
difference: without it, both take the same time. The other four in the same line
are removed, because the compiler can work out that those numbers fit.

**Sort** looks at list items in an order that nothing can predict, so every
position is checked.
