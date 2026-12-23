# Benchmarks

Three programs, each written in Flowt and in C with the same steps. `cargo
bench` builds both with the same clang and `-O3`, checks that they print the
same, runs them in turns seven times, and shows the fastest time of each.

| Program | Flowt | C | Flowt takes |
|---|---|---|---|
| `n_body` | 0.35 s | 0.30 s | 16% longer |
| `spectral_norm` | 0.40 s | 0.35 s | 12% longer |
| `sort` | 0.87 s | 0.79 s | 10% longer |

Measured on 2026-12-22 on an Intel i5-1135G7 with Linux and clang 23.1.5.

## Where the time goes

**n-body** is the same math on decimals over and over. By default C may do a
multiplication and an addition as one step, which can change the last digits
of the answer. Flowt never does, so that a program gives the same answer on
every machine. Told to follow the same rule, with `-ffp-contract=off`, C takes
0.44 s.

**Spectral norm** multiplies two whole numbers in its innermost loop, and the
answer could be too large. That check has to stay. The other four in the same
line are removed, because the compiler can work out that those numbers fit.

**Sort** looks at list items in an order that nothing can predict, so every
position is checked.
