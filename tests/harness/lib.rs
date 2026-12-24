//! What the tests share. They run the programs in `tests/` with a compiler that
//! is built already, and look at nothing but what it does.

use std::path::Path;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

pub mod any_json;

/// The folder of the whole project.
pub fn root() -> &'static Path {
    static ROOT: OnceLock<&'static Path> = OnceLock::new();
    ROOT.get_or_init(|| {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        Box::leak(root.canonicalize().unwrap().into_boxed_path())
    })
}

/// The compiler that the tests start: the one in `build/`, or the one that
/// `FLOWT_COMPILER` names.
pub fn flowt() -> String {
    std::env::var("FLOWT_COMPILER").unwrap_or_else(|_| {
        let flowt = root().join("build/flowt");
        assert!(flowt.exists(), "run ./build.sh first");
        flowt.to_str().unwrap().into()
    })
}

/// Does this with every item, on as many threads as the computer has.
pub fn each<T: Sync>(items: &[T], work: impl Fn(usize, &T) + Sync) {
    let next = AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(4, usize::from);
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                loop {
                    let at = next.fetch_add(1, Ordering::Relaxed);
                    let Some(item) = items.get(at) else { break };
                    work(at, item);
                }
            });
        }
    });
}
