//! Which compiler the tests start.

/// The one that was just built, or the one that `FLOWT_COMPILER` names. That is
/// for the compiler in `compiler/`, which has to do all the same.
pub fn flowt() -> String {
    std::env::var("FLOWT_COMPILER").unwrap_or_else(|_| env!("CARGO_BIN_EXE_flowt").into())
}
