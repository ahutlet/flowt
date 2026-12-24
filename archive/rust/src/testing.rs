//! `flowt test`: builds programs with only their tests in them, and runs each
//! test by itself. So one that stops, or changes something, doesn't disturb the
//! others.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, ExitStatus, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use flowt::diagnostic::Format;
use flowt::driver::{Compiler, Failure, Scratch, Speed};
use flowt::json::Json;

use crate::{STACK, tools, wrong};

/// Building needs much memory, so only this many programs are built at once.
const BUILDS: usize = 4;

/// How long a test can take, in seconds.
const TIME_LIMIT: u64 = 60;

/// A program with its tests, ready to run.
struct Built {
    path: PathBuf,
    program: PathBuf,
    tests: Vec<Turn>,
}

struct Turn {
    /// Which of all tests in the program it is.
    number: usize,
    name: String,
    file: String,
    line: usize,
}

enum Outcome {
    Built(Built),
    /// What is wrong with the program, ready to show.
    Wrong(String),
    Without,
}

pub fn test(paths: &[String], format: Format, set_up: fn(Format) -> Compiler) -> ExitCode {
    let here = [String::from(".")];
    let paths = if paths.is_empty() { &here } else { paths };
    let mut files = Vec::new();
    for path in paths {
        if let Err(message) = tools::find(Path::new(path), true, &mut files) {
            return wrong(&message);
        }
    }
    files.sort();
    files.dedup();
    // A single file comes with the ones that it uses. In a folder those are
    // there anyway, so each file only has its own.
    let is_single = matches!(paths, [path] if Path::new(path).is_file());
    let folder = match Scratch::new() {
        Ok(folder) => folder,
        Err(error) => {
            return wrong(&format!("Flowt couldn't make a temporary folder: {error}."));
        }
    };
    let outcomes = build_all(&files, is_single, &folder.path, format, set_up);
    let mut count = 0;
    let mut failed = 0;
    let mut has_mistakes = false;
    let mut shown = Report {
        format,
        names: is_single,
        failures: String::new(),
    };
    for outcome in outcomes {
        match outcome {
            Outcome::Built(built) => {
                count += built.tests.len();
                failed += shown.run(&built);
            }
            Outcome::Wrong(message) => {
                has_mistakes = true;
                eprint!("{message}");
            }
            Outcome::Without => {}
        }
    }
    if count == 0 && !has_mistakes {
        let what = match paths {
            [path] if path == "." => "This folder".to_string(),
            paths => paths.join(", "),
        };
        return wrong(&format!(
            "{what} has no tests. One looks like this:\n\ntest \"adding works\"\n    check 1 + 1 is 2"
        ));
    }
    shown.end(count, failed);
    ExitCode::from(u8::from(failed > 0 || has_mistakes))
}

fn build_all(
    files: &[PathBuf],
    is_single: bool,
    folder: &Path,
    format: Format,
    set_up: fn(Format) -> Compiler,
) -> Vec<Outcome> {
    let next = AtomicUsize::new(0);
    let outcomes: Vec<Mutex<Option<Outcome>>> = files.iter().map(|_| Mutex::new(None)).collect();
    std::thread::scope(|scope| {
        for _ in 0..BUILDS.min(files.len()) {
            let work = || {
                while let Some((at, path)) = {
                    let at = next.fetch_add(1, Ordering::Relaxed);
                    files.get(at).map(|path| (at, path))
                } {
                    let program = folder.join(format!("tests{at}"));
                    let outcome = build(set_up(format), path, &program, is_single);
                    *outcomes[at].lock().expect("nobody panicked") = Some(outcome);
                }
            };
            std::thread::Builder::new()
                .stack_size(STACK)
                .spawn_scoped(scope, work)
                .expect("the system can start a thread");
        }
    });
    (outcomes.into_iter())
        .filter_map(|outcome| outcome.into_inner().expect("nobody panicked"))
        .collect()
}

fn build(mut compiler: Compiler, path: &Path, program: &Path, is_single: bool) -> Outcome {
    let shown = path.display().to_string();
    let shown = shown.strip_prefix("./").unwrap_or(&shown);
    // Most files in a folder have none, and don't have to be built for that.
    let has_tests = fs::read_to_string(path)
        .is_ok_and(|text| text.lines().any(|line| line.starts_with("test \"")));
    if !is_single && !has_tests {
        return Outcome::Without;
    }
    compiler.runs_tests = true;
    if let Err(failure) = compiler.build(shown, program, Speed::Quick) {
        return Outcome::Wrong(match failure {
            Failure::Other(message) => format!("{}\n", message.trim_end()),
            Failure::Mistakes(mistakes) => (mistakes.iter())
                .map(|mistake| compiler.format.render(mistake, &compiler.sources))
                .collect(),
        });
    }
    let tests = compiler.tests.iter().enumerate();
    let tests = tests.filter(|(_, test)| is_single || test.file == shown);
    let tests: Vec<_> = tests
        .map(|(number, test)| Turn {
            number,
            name: test.name.clone(),
            file: test.file.clone(),
            line: test.line,
        })
        .collect();
    if tests.is_empty() {
        return Outcome::Without;
    }
    Outcome::Built(Built {
        path: shown.into(),
        program: program.into(),
        tests,
    })
}

struct Report {
    format: Format,
    /// Whether it says the name of each test, or only how many went well.
    names: bool,
    /// What went wrong, which comes at the end.
    failures: String,
}

impl Report {
    /// Runs the tests of one file, and returns how many failed.
    fn run(&mut self, built: &Built) -> usize {
        let path = built.path.display();
        let is_person = self.format == Format::Person;
        if is_person && self.names {
            println!("{path}");
        }
        let mut failed = 0;
        for test in &built.tests {
            let problem = run_one(built, test.number, self.format);
            if is_person && self.names {
                let word = if problem.is_none() {
                    "passed"
                } else {
                    "FAILED"
                };
                let from = match Path::new(&test.file) == built.path {
                    true => String::new(),
                    false => format!(" ({})", test.file),
                };
                println!("  {word}  {}{from}", test.name);
            }
            let Some(problem) = problem else {
                continue;
            };
            if is_person {
                let Turn {
                    name, file, line, ..
                } = test;
                self.failures += &format!("\n{file} line {line}, \"{name}\"\n{problem}");
            } else {
                print!("{}", with_name(&problem, &test.name));
            }
            failed += 1;
        }
        if is_person && !self.names {
            let count = built.tests.len();
            println!(
                "{path}: {}",
                match failed {
                    0 if count == 1 => "its test passed".to_string(),
                    0 => format!("all {count} tests passed"),
                    failed => format!("{failed} of {} FAILED", counted(count)),
                }
            );
        }
        failed
    }

    fn end(&self, count: usize, failed: usize) {
        if self.format == Format::Json {
            println!("{{\"tests\":{count},\"failed\":{failed}}}");
            return;
        }
        print!("{}", self.failures);
        println!(
            "\n{}",
            match (count, failed) {
                (0, _) => "No test ran.".to_string(),
                (1, 0) => "The test passed.".to_string(),
                (_, 0) => format!("All {count} tests passed."),
                _ => format!("{failed} of {} failed.", counted(count)),
            }
        );
    }
}

/// Each line is one JSON object. It says which test it belongs to, because the
/// place of a mistake can be in a function that several tests use.
fn with_name(problem: &str, name: &str) -> String {
    let name = Json::from(name).write();
    let lines = problem.lines().map(|line| match line.strip_suffix('}') {
        Some(start) => format!("{start},\"test\":{name}}}\n"),
        None => format!("{line}\n"),
    });
    lines.collect()
}

fn counted(tests: usize) -> String {
    match tests {
        1 => "1 test".into(),
        _ => format!("{tests} tests"),
    }
}

/// What went wrong in a test, and what it printed before that. Nothing if all
/// is right.
fn run_one(built: &Built, number: usize, format: Format) -> Option<String> {
    let source = fs::canonicalize(&built.path).unwrap_or_else(|_| built.path.clone());
    let seconds = std::env::var("FLOWT_TEST_SECONDS").ok();
    let seconds = (seconds.and_then(|seconds| seconds.parse().ok())).unwrap_or(TIME_LIMIT);
    let child = Command::new(&built.program)
        .env("FLOWT_TEST_NUMBER", number.to_string())
        .env(
            "FLOWT_PROGRAM_FOLDER",
            source.parent().unwrap_or(Path::new("/")),
        )
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn();
    let mut child = match child {
        Ok(child) => child,
        Err(error) => return Some(plain(&format!("It couldn't start: {error}."), format)),
    };
    // Somebody has to read all the time, or a test with much output waits.
    let mut printed = child.stdout.take().expect("it is piped");
    let mut errors = child.stderr.take().expect("it is piped");
    let printed = std::thread::spawn(move || {
        let mut text = Vec::new();
        let _ = printed.read_to_end(&mut text);
        String::from_utf8_lossy(&text).into_owned()
    });
    let errors = std::thread::spawn(move || {
        let mut text = Vec::new();
        let _ = errors.read_to_end(&mut text);
        String::from_utf8_lossy(&text).into_owned()
    });
    let start = Instant::now();
    let mut pause = Duration::from_micros(200);
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if start.elapsed() < Duration::from_secs(seconds) => {
                std::thread::sleep(pause);
                pause = (pause * 2).min(Duration::from_millis(20));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    let printed = printed.join().unwrap_or_default();
    let mut problem = errors.join().unwrap_or_default();
    match status {
        Some(status) if status.success() => return None,
        Some(status) if problem.is_empty() => problem = plain(&ended(status), format),
        Some(_) => {}
        None => {
            let word = if seconds == 1 { "second" } else { "seconds" };
            problem = plain(
                &format!("It was still running after {seconds} {word}."),
                format,
            );
        }
    }
    if format == Format::Person && !printed.is_empty() {
        problem += "It printed:\n";
        for line in printed.lines() {
            problem += &format!("    {line}\n");
        }
    }
    Some(problem)
}

fn ended(status: ExitStatus) -> String {
    #[cfg(unix)]
    if let Some(signal) = std::os::unix::process::ExitStatusExt::signal(&status) {
        return format!("The system stopped it, with signal {signal}.");
    }
    format!("It ended with the status {}.", status.code().unwrap_or(1))
}

/// A sentence that isn't about a place in the program.
fn plain(message: &str, format: Format) -> String {
    match format {
        Format::Person => format!("{message}\n"),
        Format::Json => format!("{{\"message\":{}}}\n", Json::from(message).write()),
    }
}
