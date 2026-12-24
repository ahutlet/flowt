//! Compares the compiler in `compiler/`, which is written in Flowt, with this
//! one. Both have to say the same about every program here, and write the same
//! text for LLVM (SPEC.md section 14, milestone 11).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

use flowt::diagnostic::Format;
use flowt::driver::{Compiler, Failure};

/// The compiler in Rust follows a program with recursion, and `flowt` gives it as
/// much room as this.
const STACK: usize = 256 << 20;

fn root() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

/// Every Flowt file in this folder and the ones inside it, in order.
fn find(folder: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut folders = vec![PathBuf::from(folder)];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(root().join(&folder)).unwrap() {
            let entry = entry.unwrap();
            let path = folder.join(entry.file_name());
            if entry.path().is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|end| end == "flowt") {
                found.push(path.to_str().unwrap().to_string());
            }
        }
    }
    found.sort();
    found
}

/// The compiler in Flowt, built with the one in Rust.
fn compiler() -> &'static Path {
    static BUILT: OnceLock<PathBuf> = OnceLock::new();
    BUILT.get_or_init(|| {
        let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("itself");
        fs::create_dir_all(&folder).unwrap();
        let output = folder.join("flowt");
        let built = Command::new(env!("CARGO_BIN_EXE_flowt"))
            .arg("build")
            .arg(root().join("compiler/flowt.flowt"))
            .current_dir(&folder)
            .status()
            .unwrap();
        assert!(built.success(), "the compiler in Flowt doesn't build");
        output
    })
}

/// What the compiler in Rust says: the text for LLVM, or its errors.
fn expected(path: &str) -> Result<String, String> {
    let mut compiler = Compiler::new(Format::Person);
    let result = compiler.llvm(path);
    result.map_err(|failure| match failure {
        Failure::Mistakes(mistakes) => mistakes
            .iter()
            .map(|mistake| compiler.format.render(mistake, &compiler.sources))
            .collect(),
        Failure::Other(message) => format!("{message}\n"),
    })
}

fn found(path: &str, output: &Path) -> Result<String, String> {
    let result = Command::new(compiler())
        .args(["llvm", path])
        .arg(output)
        .env("FLOWT_LIBRARY", root().join("library"))
        .current_dir(root())
        .output()
        .unwrap();
    match result.status.success() {
        true => Ok(fs::read_to_string(output).unwrap()),
        false => Err(String::from_utf8_lossy(&result.stderr).into_owned()),
    }
}

/// Some of an error is only for `flowt fix`, so both fix a copy of every program
/// with mistakes.
#[test]
fn both_compilers_fix_the_same() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("itself/fixed");
    let _ = fs::remove_dir_all(&folder);
    let flowt = compiler().to_str().unwrap();
    let both = [("rust", env!("CARGO_BIN_EXE_flowt")), ("flowt", flowt)];
    for (name, _) in both {
        for programs in ["tests/reject", "tests/fix"] {
            copy(&root().join(programs), &folder.join(name).join(programs));
        }
    }
    let mut programs = find("tests/reject");
    programs.extend(find("tests/fix"));
    programs.retain(|path| {
        let [rust, flowt] = both.map(|(name, compiler)| {
            let folder = folder.join(name);
            let output = Command::new(compiler)
                .args(["fix", path])
                .env("FLOWT_LIBRARY", root().join("library"))
                .current_dir(&folder)
                .output()
                .unwrap();
            let shown = [output.stdout, output.stderr].concat();
            (shown, fs::read(folder.join(path)).unwrap())
        });
        rust != flowt
    });
    assert!(programs.is_empty(), "these differ: {programs:#?}");
}

/// Copies a folder.
fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let new = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy(&entry.path(), &new);
        } else {
            fs::copy(entry.path(), new).unwrap();
        }
    }
}

#[test]
fn the_compiler_builds_itself() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("itself/second");
    fs::create_dir_all(&folder).unwrap();
    let main = root().join("compiler/flowt.flowt");
    let library = root().join("library");
    let flowt = |compiler: &Path, words: &[&str]| {
        let result = Command::new(compiler)
            .args(words)
            .env("FLOWT_LIBRARY", &library)
            .current_dir(&folder)
            .output()
            .unwrap();
        let errors = String::from_utf8_lossy(&result.stderr);
        assert!(result.status.success(), "{errors}");
    };
    let main = main.to_str().unwrap();
    flowt(compiler(), &["build", main]);
    flowt(compiler(), &["llvm", main, "first.ll"]);
    flowt(&folder.join("flowt"), &["llvm", main, "second.ll"]);
    let text = |name: &str| fs::read_to_string(folder.join(name)).unwrap();
    assert!(
        text("first.ll") == text("second.ll"),
        "the compiler that Flowt built writes something else"
    );
}

/// The first line that isn't the same, for a person to look at.
fn difference(rust: &str, flowt: &str) -> String {
    let mut lines = (1..).zip(rust.lines().zip(flowt.lines()));
    match lines.find(|(_, (rust, flowt))| rust != flowt) {
        Some((line, (rust, flowt))) => format!("line {line}\n  Rust:  {rust}\n  Flowt: {flowt}"),
        None => "one of them has more lines".into(),
    }
}

#[test]
fn both_compilers_say_the_same() {
    std::env::set_current_dir(root()).unwrap();
    let mut programs: Vec<String> = ["tests", "examples", "compiler"]
        .into_iter()
        .flat_map(find)
        .collect();
    if let Ok(part) = std::env::var("FLOWT_TEST") {
        programs.retain(|path| path.contains(&part));
    }
    compiler();
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("itself");
    let next = AtomicUsize::new(0);
    let differences = Mutex::new(Vec::new());
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    std::thread::scope(|scope| {
        for _ in 0..threads {
            let work = || {
                loop {
                    let at = next.fetch_add(1, Ordering::Relaxed);
                    let Some(path) = programs.get(at) else { break };
                    let output = folder.join(format!("{at}.ll"));
                    let (rust, flowt) = (expected(path), found(path, &output));
                    if rust != flowt {
                        let what = match (&rust, &flowt) {
                            (Ok(rust), Ok(flowt)) | (Err(rust), Err(flowt)) => {
                                difference(rust, flowt)
                            }
                            (Ok(_), Err(flowt)) => format!("only Flowt rejects it: {flowt}"),
                            (Err(rust), Ok(_)) => format!("only Rust rejects it: {rust}"),
                        };
                        differences.lock().unwrap().push(format!("{path}: {what}"));
                    }
                    let _ = fs::remove_file(output);
                }
            };
            let thread = std::thread::Builder::new().stack_size(STACK);
            thread.spawn_scoped(scope, work).unwrap();
        }
    });
    let mut differences = differences.into_inner().unwrap();
    differences.sort();
    assert!(
        differences.is_empty(),
        "{} of {} programs differ:\n{}",
        differences.len(),
        programs.len(),
        differences.join("\n")
    );
}
