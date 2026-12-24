//! A loop that may be `parallel` does the same with it as without it. This
//! writes `parallel` before every loop of the test programs where the compiler
//! accepts it, and compares what they print.
//!
//! FLOWT_PARALLEL=<folder> does this with the programs in another folder.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use flowt_tests::root;

/// Whether the compiler has nothing against this text. It goes to a file of its
/// own, for this program.
fn is_accepted(path: &Path, text: &str) -> bool {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("parallel/tried");
    fs::create_dir_all(&folder).unwrap();
    let parent = path.parent().unwrap().file_name().unwrap();
    let name = path.file_name().unwrap();
    let file = folder.join(format!("{}-{}", parent.display(), name.display()));
    fs::write(&file, text).unwrap();
    let mut command = Command::new(flowt_tests::flowt());
    let output = command.arg("check").arg(&file).output().unwrap();
    output.status.success()
}

/// The program with every loop parallel that can be, and how many those are.
fn made_parallel(path: &Path, text: &str) -> (String, usize) {
    let mut lines: Vec<String> = text.lines().map(String::from).collect();
    let mut count = 0;
    for at in 0..lines.len() {
        let start = lines[at].trim_start();
        if !start.starts_with("for ") {
            continue;
        }
        let spaces = " ".repeat(lines[at].len() - start.len());
        let plain = std::mem::take(&mut lines[at]);
        lines[at] = format!("{spaces}parallel {}", plain.trim_start());
        if is_accepted(path, &(lines.join("\n") + "\n")) {
            count += 1;
        } else {
            lines[at] = plain;
        }
    }
    (lines.join("\n") + "\n", count)
}

fn run(path: &Path, runtimes: &Path, threads: Option<&str>) -> Output {
    let mut command = Command::new(flowt_tests::flowt());
    command.arg("run").arg(path).current_dir(root());
    command.env("FLOWT_BUILT_RUNTIMES", runtimes);
    if let Some(threads) = threads {
        command.env("FLOWT_THREADS", threads);
    }
    command.output().unwrap()
}

#[test]
fn parallel_loops_do_the_same_as_others() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("parallel");
    let _ = fs::remove_dir_all(&folder);
    let runtimes = folder.join("runtimes");
    fs::create_dir_all(&runtimes).unwrap();
    let folders: Vec<PathBuf> = match std::env::var_os("FLOWT_PARALLEL") {
        Some(folder) => vec![folder.into()],
        None => (["tests/run", "tests/spec", "tests/stop", "examples"].iter())
            .map(|folder| root().join(folder))
            .collect(),
    };
    let mut paths: Vec<PathBuf> = Vec::new();
    for folder in &folders {
        let files = fs::read_dir(folder).unwrap();
        paths.extend(files.map(|entry| entry.unwrap().path()));
    }
    paths.retain(|path| path.extension().is_some_and(|end| end == "flowt"));
    paths.sort();

    let next = AtomicUsize::new(0);
    let loops = AtomicUsize::new(0);
    let failures = Mutex::new(Vec::new());
    let work = || {
        while let Some(path) = paths.get(next.fetch_add(1, Ordering::Relaxed)) {
            let text = fs::read_to_string(path).unwrap();
            // Those that say so need more than their file.
            let is_plain = ["# input:", "# arguments:", "# folder:", "use \""]
                .iter()
                .all(|line| !text.contains(line));
            if !is_plain || !is_accepted(path, &text) {
                continue;
            }
            let (new, count) = made_parallel(path, &text);
            if count == 0 {
                continue;
            }
            loops.fetch_add(count, Ordering::Relaxed);
            let copy = folder.join(path.file_name().unwrap());
            fs::write(&copy, &new).unwrap();
            let expected = run(path, &runtimes, None);
            for threads in [None, Some("1"), Some("3")] {
                let actual = run(&copy, &runtimes, threads);
                // What comes before the program stops can differ.
                let is_same = actual.status == expected.status
                    && (actual.stdout == expected.stdout || expected.status.code() == Some(2));
                if !is_same {
                    failures.lock().unwrap().push(format!(
                        "{} with {threads:?} threads\n{}\n{}",
                        copy.display(),
                        String::from_utf8_lossy(&actual.stdout),
                        String::from_utf8_lossy(&actual.stderr)
                    ));
                }
            }
        }
    };
    std::thread::scope(|scope| {
        for _ in 0..std::thread::available_parallelism().map_or(4, usize::from) {
            scope.spawn(work);
        }
    });
    let loops = loops.into_inner();
    println!("{loops} parallel loops");
    let failures = failures.into_inner().unwrap();
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
    assert!(loops > 50, "only {loops} loops could be parallel");
}
