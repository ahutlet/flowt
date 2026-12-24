# The first compiler, in Rust

Flowt's compiler was written in Rust until version 0.4.0. Since 0.5.0 it is written in
Flowt itself, in [`compiler/`](../compiler). This one stays here for a while, to compare the
two. Nothing outside of this folder needs it, and it doesn't get anything new.

When the new one replaced it, both reported the same mistakes for every program in this
repository and wrote the same code for LLVM, to the last byte. `tests/itself.rs` checks
that:

```sh
cd archive/rust
cargo test --release --test itself
```
