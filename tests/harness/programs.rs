//! Runs every `.flowt` program in `tests/` and `examples/`.
//!
//! Comments at the top of a program say what to expect:
//!
//! ```text
//! # milestone: 3            needs a later milestone, so it must not compile yet
//! # error: E0201 line 3     must be rejected, or stopped, with exactly these errors
//! # ends: There is no goat.   must stop with exactly this sentence from the program
//! # arguments: a b            started with these
//! # input: Ada                a line of input
//! # folder: tests/files       runs there, or in an empty one if it says "new"
//! ```
//!
//! A `.out` file next to it holds the expected output, and a `.err` file the
//! exact error text. Programs that run are run three ways: `flowt run`, an
//! optimized `flowt build`, and under AddressSanitizer. Those with parallel
//! loops also run under ThreadSanitizer.

use std::collections::BTreeSet;
use std::fs;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock, mpsc};
use std::time::Duration;

use flowt_tests::root;

/// The milestone the compiler has reached (SPEC.md section 14).
const MILESTONE: u32 = 14;

/// How long one program may take before it counts as stuck.
const TIME_LIMIT: Duration = Duration::from_secs(60);

struct Program {
    /// Relative to the repository, as it appears in error messages.
    path: PathBuf,
    milestone: u32,
    errors: Vec<String>,
    /// The lines of the sentence that it ends with.
    ends: Vec<String>,
    /// What comes after the program's name.
    arguments: Vec<String>,
    input: String,
    /// Where it runs: a folder in the repository, or `new` for an empty one.
    folder: String,
    /// It has a parallel loop, so ThreadSanitizer looks at it too.
    is_parallel: bool,
}

fn programs() -> Vec<Program> {
    let mut found = Vec::new();
    for folder in [
        "tests/run",
        "tests/reject",
        "tests/stop",
        "tests/spec",
        "examples",
    ] {
        for entry in fs::read_dir(root().join(folder)).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|e| e == "flowt") {
                found.push(read_program(&path));
            }
        }
    }
    found.sort_by(|a, b| a.path.cmp(&b.path));
    found
}

fn read_program(path: &Path) -> Program {
    let bytes = fs::read(path).unwrap();
    let source = String::from_utf8_lossy(&bytes);
    let mut program = Program {
        path: path.strip_prefix(root()).unwrap().to_path_buf(),
        milestone: 0,
        errors: Vec::new(),
        ends: Vec::new(),
        arguments: Vec::new(),
        input: String::new(),
        folder: ".".into(),
        is_parallel: source.contains("parallel for "),
    };
    for line in source.lines() {
        if let Some(number) = line.strip_prefix("# milestone: ") {
            program.milestone = number.parse().unwrap();
        } else if let Some(error) = line.strip_prefix("# error: ") {
            program.errors.push(error.to_string());
        } else if let Some(line) = line.strip_prefix("# ends: ") {
            program.ends.push(line.to_string());
        } else if let Some(arguments) = line.strip_prefix("# arguments: ") {
            program.arguments = arguments.split(' ').map(String::from).collect();
        } else if let Some(line) = line.strip_prefix("# input: ") {
            program.input += &format!("{line}\n");
        } else if let Some(folder) = line.strip_prefix("# folder: ") {
            program.folder = folder.into();
        } else if !line.starts_with('#') {
            break;
        }
    }
    program
}

fn flowt(arguments: &[&str]) -> Command {
    let mut command = Command::new(flowt_tests::flowt());
    command.args(arguments).current_dir(root());
    command.env("FLOWT_BUILT_RUNTIMES", built_runtimes());
    command
}

/// Building the runtime once is much faster than building it for every program.
fn built_runtimes() -> &'static Path {
    static FOLDER: OnceLock<PathBuf> = OnceLock::new();
    FOLDER.get_or_init(|| {
        let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("runtimes");
        // It may have changed since the last time.
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        folder
    })
}

/// Runs a command to its end. One that is stuck is stopped, together with the
/// programs it started.
fn finish(command: &mut Command) -> Result<Output, String> {
    finish_with(command, Stdio::null())
}

fn finish_with(command: &mut Command, input: Stdio) -> Result<Output, String> {
    let child = command
        .process_group(0)
        .stdin(input)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let group = format!("-{}", child.id());
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || sender.send(child.wait_with_output()));
    receiver
        .recv_timeout(TIME_LIMIT)
        .map(Result::unwrap)
        .map_err(|_| {
            Command::new("kill")
                .args(["-KILL", &group])
                .status()
                .unwrap();
            format!("still running after {} seconds", TIME_LIMIT.as_secs())
        })
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// The errors in the output, written the way the tests write them.
fn reported(stderr: &str) -> Vec<String> {
    let mut errors = Vec::new();
    for line in stderr.lines() {
        let words: Vec<&str> = line.split(' ').collect();
        if let [code, _, "line", number] = words[..]
            && code.len() == 5
            && code.starts_with('E')
        {
            errors.push(format!("{code} line {number}"));
        }
    }
    errors
}

fn same(what: &str, expected: &str, actual: &str) -> Result<(), String> {
    if expected == actual {
        return Ok(());
    }
    Err(format!(
        "{what} differs\n--- expected\n{expected}\n--- actual\n{actual}"
    ))
}

fn check_run(how: &str, program: &Program, output: &Output) -> Result<(), String> {
    let stops = !program.errors.is_empty() || !program.ends.is_empty();
    let stderr = text(&output.stderr);
    let expected_status = if stops { 2 } else { 0 };
    if output.status.code() != Some(expected_status) {
        return Err(format!(
            "{how}: ended with {}, expected status {expected_status}\n{stderr}",
            output.status
        ));
    }
    let expected = fs::read_to_string(root().join(program.path.with_extension("out")))
        .map_err(|_| "there is no .out file".to_string())?;
    same(&format!("{how}: output"), &expected, &text(&output.stdout))?;
    if !stops {
        return same(&format!("{how}: stderr"), "", &stderr);
    }
    if !program.ends.is_empty() {
        let sentence = program.ends.join("\n") + "\n";
        return same(&format!("{how}: the last sentence"), &sentence, &stderr);
    }
    same(
        &format!("{how}: errors"),
        &program.errors.join("\n"),
        &reported(&stderr).join("\n"),
    )
}

fn check_exact_message(program: &Program, output: &Output) -> Result<(), String> {
    match fs::read_to_string(root().join(program.path.with_extension("err"))) {
        Ok(expected) => same("message", &expected, &text(&output.stderr)),
        Err(_) => Ok(()),
    }
}

fn test(program: &Program, scratch: &Path) -> Result<(), String> {
    let path = program.path.to_str().unwrap();

    if program.milestone > MILESTONE {
        let output = finish(&mut flowt(&["check", path]))?;
        return match output.status.code() {
            Some(1) => Ok(()),
            Some(0) => Err("this works now, so remove its milestone line".into()),
            _ => Err(format!("the compiler crashed\n{}", text(&output.stderr))),
        };
    }

    let rejected = program.errors.iter().any(|error| !error.starts_with("E09"));
    if rejected {
        let output = finish(&mut flowt(&["check", path]))?;
        let stderr = text(&output.stderr);
        if output.status.code() != Some(1) {
            return Err(format!("ended with {}\n{stderr}", output.status));
        }
        same(
            "errors",
            &program.errors.join("\n"),
            &reported(&stderr).join("\n"),
        )
        .map_err(|problem| format!("{problem}\n--- full output\n{stderr}"))?;
        return check_exact_message(program, &output);
    }

    let folder = scratch.join(program.path.file_stem().unwrap());
    fs::create_dir_all(&folder).unwrap();
    // Runs the program the way its first lines ask for.
    let start = |command: &mut Command| {
        let own = folder.join("own");
        match program.folder.as_str() {
            "." => {}
            "new" => {
                let _ = fs::remove_dir_all(&own);
                fs::create_dir(&own).unwrap();
                command.current_dir(&own);
            }
            other => {
                command.current_dir(root().join(other));
            }
        }
        let input = folder.join("input");
        fs::write(&input, &program.input).unwrap();
        finish_with(
            command.args(&program.arguments),
            fs::File::open(&input).unwrap().into(),
        )
    };
    // Errors show the path as it was given.
    let absolute = root().join(path);
    let path = match program.folder.as_str() {
        "." => path,
        _ => absolute.to_str().unwrap(),
    };

    let output = start(&mut flowt(&["run", path]))?;
    check_run("run", program, &output)?;
    check_exact_message(program, &output)?;

    let mut build = flowt(&["build", root().join(path).to_str().unwrap()]);
    let built = finish(build.current_dir(&folder))?;
    if !built.status.success() {
        return Err(format!("build failed\n{}", text(&built.stderr)));
    }
    let binary = folder.join(program.path.file_stem().unwrap());
    let output = start(Command::new(binary).current_dir(root()))?;
    check_run("build", program, &output)?;

    let output = start(flowt(&["run", path]).env("FLOWT_SANITIZE", "1"))?;
    check_run("sanitizer", program, &output)?;
    if !program.is_parallel {
        return Ok(());
    }
    let output = start(flowt(&["run", path]).env("FLOWT_SANITIZE", "threads"))?;
    check_run("threads", program, &output)
}

#[test]
fn every_program_behaves() {
    let filter = std::env::var("FLOWT_TEST").unwrap_or_default();
    let programs: Vec<Program> = programs()
        .into_iter()
        .filter(|program| program.path.to_str().unwrap().contains(&filter))
        .collect();
    assert!(!programs.is_empty(), "no program matches {filter:?}");

    let scratch = Path::new(env!("CARGO_TARGET_TMPDIR")).join("programs");
    let next = AtomicUsize::new(0);
    let failures = Mutex::new(Vec::new());
    let workers = std::thread::available_parallelism().map_or(4, |n| n.get());
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                while let Some(program) = programs.get(next.fetch_add(1, Ordering::Relaxed)) {
                    if let Err(problem) = test(program, &scratch) {
                        let failure = format!("{}: {problem}", program.path.display());
                        failures.lock().unwrap().push(failure);
                    }
                }
            });
        }
    });

    let mut failures = failures.into_inner().unwrap();
    failures.sort();
    let waiting = programs.iter().filter(|p| p.milestone > MILESTONE).count();
    println!(
        "{} programs, {} failed, {waiting} waiting for a later milestone",
        programs.len(),
        failures.len()
    );
    assert!(failures.is_empty(), "\n\n{}\n", failures.join("\n\n"));
}

#[test]
fn the_readme_example_is_an_example_file() {
    let readme = fs::read_to_string(root().join("README.md")).unwrap();
    let example = readme.split("\n```\n").nth(1).unwrap();
    let file = fs::read_to_string(root().join("examples/monthly_payment.flowt")).unwrap();
    same("README.md", file.trim_end(), example).unwrap();
}

/// SPEC.md section 16: every example in the spec is a test. A test may add
/// lines around the example, but must keep all of its lines, in order.
#[test]
fn every_spec_example_is_a_test() {
    let spec = fs::read_to_string(root().join("SPEC.md")).unwrap();
    let mut tests: Vec<String> = programs()
        .iter()
        .filter(|program| program.path.starts_with("tests/spec"))
        .map(|program| fs::read_to_string(root().join(&program.path)).unwrap())
        .collect();
    // These need somebody at the other end, so tests/network.rs runs them.
    for program in [
        "hello_site.flowt",
        "database.flowt",
        "login_site.flowt",
        "shared_counter.flowt",
        "hens_site.flowt",
        "eggs_email.flowt",
        "beside_site.flowt",
    ] {
        let path = root().join("tests/network").join(program);
        tests.push(fs::read_to_string(path).unwrap());
    }
    let examples: Vec<&str> = spec
        .split("```flowt\n")
        .skip(1)
        .map(|rest| rest.split("```").next().unwrap())
        .collect();
    assert!(examples.len() >= 10, "found only {}", examples.len());
    for example in examples {
        let covered = tests.iter().any(|test| {
            let mut lines = test.lines();
            example.lines().all(|line| lines.any(|other| other == line))
        });
        assert!(covered, "no test in tests/spec contains:\n{example}");
    }
}

/// One program uses every part of the library.
#[test]
fn all_parts_are_used_together() {
    let loader = fs::read_to_string(root().join("compiler/load.flowt")).unwrap();
    let list = loader
        .lines()
        .find(|line| line.starts_with("constant part_names"))
        .unwrap();
    let program = fs::read_to_string(root().join("tests/run/all_parts_together.flowt")).unwrap();
    for part in list.split('"').skip(1).step_by(2) {
        assert!(program.contains(&format!("use {part}\n")), "{part}");
    }
}

#[test]
fn every_error_code_is_tested() {
    let tested: BTreeSet<String> = programs()
        .iter()
        .filter(|program| program.milestone <= MILESTONE)
        .flat_map(|program| program.errors.clone())
        .map(|error| error[..5].to_string())
        .collect();
    // These need a full disk, or limits on memory; tests/commands.rs has them.
    // Only `flowt test` shows the last one, and tests/testing.rs has that.
    let elsewhere = ["E0903", "E0904", "E0909", "E0911"];
    let codes = codes();
    for code in &codes {
        assert!(
            tested.contains(code) || elsewhere.contains(&code.as_str()),
            "{code} has no test"
        );
    }
}

/// What `compiler/codes.txt` lists.
fn codes() -> BTreeSet<String> {
    let list = fs::read_to_string(root().join("compiler/codes.txt")).unwrap();
    let codes = list.lines().filter(|line| line.starts_with('E'));
    codes.map(|line| line[..5].to_string()).collect()
}

#[test]
fn every_error_code_is_in_the_list() {
    let mut used = BTreeSet::new();
    for entry in fs::read_dir(root().join("compiler")).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|end| end == "flowt") {
            let text = fs::read_to_string(&path).unwrap();
            for piece in text.split('"').filter(|piece| piece.len() == 5) {
                if piece.starts_with('E') && piece[1..].bytes().all(|b| b.is_ascii_digit()) {
                    used.insert(piece.to_string());
                }
            }
        }
    }
    assert_eq!(used, codes());
}
