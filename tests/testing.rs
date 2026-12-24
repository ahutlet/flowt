//! `flowt test`: what it says about right and wrong tests, in one file and in a
//! folder.

use std::path::Path;
use std::process::{Command, Output};

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

fn flowt(folder: &str, arguments: &[&str]) -> Output {
    let runtimes = Path::new(env!("CARGO_TARGET_TMPDIR")).join("testing");
    std::fs::create_dir_all(&runtimes).unwrap();
    Command::new(env!("CARGO_BIN_EXE_flowt"))
        .args(arguments)
        .env("FLOWT_BUILT_RUNTIMES", runtimes)
        .current_dir(root().join(folder))
        .output()
        .unwrap()
}

fn shown(output: &Output) -> String {
    let errors = String::from_utf8_lossy(&output.stderr);
    assert_eq!(errors, "");
    String::from_utf8(output.stdout.clone()).unwrap()
}

/// The expected text is in a file, which `FLOWT_WRITE=1` writes again.
fn compare(name: &str, shown: &str) {
    let path = root().join("tests/testing").join(name);
    if std::env::var_os("FLOWT_WRITE").is_some() {
        std::fs::write(&path, shown).unwrap();
    }
    let expected = std::fs::read_to_string(&path).unwrap_or_default();
    assert_eq!(shown, expected, "{name}");
}

#[test]
fn tests_that_are_right() {
    let output = flowt("tests/testing", &["test", "hens.flowt"]);
    compare("hens.out", &shown(&output));
    assert_eq!(output.status.code(), Some(0));
}

#[test]
fn tests_that_are_wrong_show_both_values() {
    let output = flowt("tests/testing", &["test", "wrong.flowt"]);
    compare("wrong.out", &shown(&output));
    assert_eq!(output.status.code(), Some(1));
}

/// Tests are no part of the program itself.
#[test]
fn a_program_runs_without_its_tests() {
    let output = flowt("tests/testing", &["run", "hens.flowt"]);
    assert_eq!(shown(&output), "This only comes when the program runs.\n");
    let output = flowt("tests/testing", &["run", "wrong.flowt"]);
    assert_eq!(shown(&output), "");
    assert_eq!(output.status.code(), Some(0));
}

/// Each test in a folder runs once, and a file with the ones it uses.
#[test]
fn a_folder_and_a_file_with_others() {
    let output = flowt("tests/testing", &["test", "folder"]);
    compare("folder.out", &shown(&output));
    assert_eq!(output.status.code(), Some(0));
    // Without a name it is this folder.
    let here = flowt("tests/testing/folder", &["test"]);
    assert_eq!(
        shown(&here).replace("folder/", ""),
        shown(&output).replace("folder/", "")
    );
    let output = flowt("tests/testing/folder", &["test", "first.flowt"]);
    compare("first.out", &shown(&output));
    let output = flowt("tests/testing/folder", &["test", "third.flowt"]);
    assert_eq!(output.status.code(), Some(1));
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(errors.contains("third.flowt has no tests."), "{errors}");
}

#[test]
fn tools_get_one_line_for_each() {
    let output = flowt("tests/testing", &["test", "--json", "wrong.flowt"]);
    let shown = shown(&output);
    let lines: Vec<&str> = shown.lines().collect();
    assert_eq!(lines.len(), 22, "{shown}");
    assert!(
        lines[0].starts_with("{\"code\":\"E0911\",\"file\":\"wrong.flowt\",\"line\":29,"),
        "{}",
        lines[0]
    );
    assert!(
        lines[0].contains("\"message\":\"This is 22.599999999999998, and not 22.5.\""),
        "{}",
        lines[0]
    );
    assert!(
        lines[0].ends_with(",\"test\":\"decimals\"}"),
        "{}",
        lines[0]
    );
    // This one stops outside of any check.
    assert!(lines[18].contains("\"code\":\"E0910\"") && lines[18].ends_with(",\"test\":\"fail\"}"));
    // Its own words are for whoever wrote it, so this one shows its line too.
    assert!(lines[20].contains("\"line\":97,") && lines[20].ends_with(",\"test\":\"own words\"}"));
    assert_eq!(lines[21], "{\"tests\":22,\"failed\":21}");
}

/// A mistake in a test is found before anything runs, also by `flowt run`.
#[test]
fn a_mistake_in_a_test_is_a_mistake() {
    for command in ["check", "run", "test"] {
        let output = flowt("tests/reject", &[command, "test_meaning.flowt"]);
        assert_eq!(output.status.code(), Some(1), "{command}");
        let errors = String::from_utf8_lossy(&output.stderr);
        assert!(
            errors.starts_with("E0219 test_meaning.flowt line 15\n"),
            "{errors}"
        );
    }
}

/// Every library and example of our own that has tests passes them.
#[test]
fn our_own_tests_pass() {
    let output = flowt("", &["test", "examples"]);
    let shown = shown(&output);
    assert_eq!(output.status.code(), Some(0), "{shown}");
}

#[test]
fn a_test_that_never_ends_is_stopped() {
    let runtimes = Path::new(env!("CARGO_TARGET_TMPDIR")).join("testing");
    let output = Command::new(env!("CARGO_BIN_EXE_flowt"))
        .args(["test", "tests/testing/slow.flowt"])
        .env("FLOWT_BUILT_RUNTIMES", runtimes)
        .env("FLOWT_TEST_SECONDS", "1")
        .current_dir(root())
        .output()
        .unwrap();
    let shown = String::from_utf8_lossy(&output.stdout);
    assert!(
        shown.contains("It was still running after 1 second."),
        "{shown}"
    );
    assert_eq!(output.status.code(), Some(1));
}

/// What a check keeps is freed again, also when it isn't true.
#[test]
fn tests_with_checked_memory() {
    let runtimes = Path::new(env!("CARGO_TARGET_TMPDIR")).join("testing");
    for (name, status) in [("hens", 0), ("wrong", 1)] {
        let output = Command::new(env!("CARGO_BIN_EXE_flowt"))
            .args(["test", &format!("{name}.flowt")])
            .env("FLOWT_BUILT_RUNTIMES", &runtimes)
            .env("FLOWT_SANITIZE", "1")
            .current_dir(root().join("tests/testing"))
            .output()
            .unwrap();
        compare(&format!("{name}.out"), &shown(&output));
        assert_eq!(output.status.code(), Some(status));
    }
}
