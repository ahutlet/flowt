//! The compiler and what it makes of a program: it builds itself, removes the
//! checks that can't fail, and keeps long programs quick to build.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use flowt_tests::root;

fn folder(name: &str) -> PathBuf {
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&path);
    fs::create_dir_all(&path).unwrap();
    path
}

fn run(compiler: &str, words: &[&str], folder: &Path) {
    let result = Command::new(compiler)
        .args(words)
        .env("FLOWT_LIBRARY", root().join("library"))
        .current_dir(folder)
        .output()
        .unwrap();
    let errors = String::from_utf8_lossy(&result.stderr);
    assert!(result.status.success(), "{errors}");
}

/// The text that a program becomes for LLVM.
fn llvm(source: &str, name: &str) -> String {
    let folder = folder(name);
    fs::write(folder.join("test.flowt"), source).unwrap();
    let words = ["llvm", "test.flowt", "test.ll"];
    run(&flowt_tests::flowt(), &words, &folder);
    fs::read_to_string(folder.join("test.ll")).unwrap()
}

#[test]
fn it_builds_itself() {
    let folder = folder("itself");
    let main = root().join("compiler/flowt.flowt");
    let main = main.to_str().unwrap();
    let first = flowt_tests::flowt();
    run(&first, &["build", main], &folder);
    let second = folder.join("flowt").to_str().unwrap().to_string();
    run(&first, &["llvm", main, "first.ll"], &folder);
    run(&second, &["llvm", main, "second.ll"], &folder);
    let text = |name: &str| fs::read_to_string(folder.join(name)).unwrap();
    assert!(
        text("first.ll") == text("second.ll"),
        "what it built writes something else. Is build/flowt up to date?"
    );
}

/// A release and the starter are built from these files with only clang, so all
/// that a program stands on has to be in them.
#[test]
fn a_program_can_be_built_from_its_llvm_files() {
    let programs = [
        ("small", "print 1 + 1\n", "2\n"),
        (
            "large",
            r#"use json
use network
use text

number = Float from "2.5" otherwise fail
print number
print text_from [72, 105] otherwise "?"
numbers: List of Float = []
read_json "[1.5, 2]" into changing numbers otherwise fail
print numbers
print status_of "http://127.0.0.1:1/"

to status_of address: Text returns Text
    answer = fetch from address otherwise return problem
    return "{answer.status}"
"#,
            "2.5\nHi\n[1.5, 2.0]\n127.0.0.1:1 doesn't answer.\n",
        ),
    ];
    let folder = folder("llvm_files");
    for (name, program, expected) in programs {
        fs::write(folder.join("test.flowt"), program).unwrap();
        let words = ["llvm", "test.flowt", "test.ll", "test.c", "part.ll"];
        run(&flowt_tests::flowt(), &words, &folder);
        // The settings of tools/package.sh.
        let mut clang = vec!["-O3", "-Wno-override-module", "-pthread"];
        clang.extend(["test.ll", "test.c", "part.ll", "-o", name, "-lm", "-ldl"]);
        run("clang", &clang, &folder);
        let output = Command::new(folder.join(name)).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&output.stdout), expected, "{name}");
    }
}

/// How many places can stop because a number doesn't fit, or for a zero. A loop
/// can have a second version for small numbers, with the same places.
fn checks(source: &str, name: &str) -> usize {
    let text = llvm(source, name);
    let stops = text.lines().filter(|line| line.starts_with("@stop"));
    let messages = stops.filter_map(|line| line.split_once("c\"").map(|(_, message)| message));
    let is_check = |message: &&str| {
        ["E0901", "E0902", "E0907"]
            .iter()
            .any(|code| message.starts_with(code))
    };
    messages.filter(is_check).collect::<BTreeSet<_>>().len()
}

#[test]
fn checks_that_cannot_fail_are_removed() {
    let programs: &[(&str, usize, &str)] = &[
        (
            "a sum of positions in a list",
            0,
            "
to show of items: List of Int
    last = count of items - 1
    for i in 0 to last
        for j in i + 1 to last
            print i + j

show of [1, 2, 3]
",
        ),
        (
            "through a call",
            // Only the multiplication.
            1,
            "
to cell at row by column
    return (row + column) * (row + column + 1) // 2 + row + 1

to show of items: List of Int
    last = count of items - 1
    for row in 0 to last
        for column in 0 to last
            print cell at row by column

show of [1, 2, 3]
",
        ),
        (
            "counting while looking at items",
            0,
            "
to first_above limit: Int in items: List of Int
    place = 0
    while items[place] <= limit
        place = place + 1
    return place

print first_above 2 in [1, 2, 3]
",
        ),
        (
            "a condition on the number itself",
            0,
            "
to raise of n: Int
    if n < 100
        return n + 1
    if not (n <= 1000)
        return n - 1
    return n * 1000

print raise of 5
print raise of 9223372036854775807
print raise of -9223372036854775807
",
        ),
        (
            "a remainder and a conversion",
            0,
            "
to digit of n: Int
    return UInt8 of (n * n % 10 + 48)

for n in 1 to 1000
    print digit of n
",
        ),
        (
            "a total that can grow without end",
            1,
            "
to total of items: List of Int
    result = 0
    for item in items
        result = result + item
    return result

print total of [1, 2, 3]
",
        ),
        (
            "any number at all",
            2,
            "
to change of n: Int
    if n > 5 or n < -5
        return n + 1
    return 100 // n

for item in [9223372036854775807, -4]
    print change of item
",
        ),
    ];
    let mut wrong = String::new();
    for (name, expected, source) in programs {
        let left = checks(source.trim_start(), "checks");
        if left != *expected {
            wrong += &format!("{name}: {left} checks are left, expected {expected}\n");
        }
    }
    assert!(wrong.is_empty(), "\n{wrong}");
}

#[test]
fn numbers_are_followed_through_many_calls() {
    let mut source = String::from("to f0 of n: Int returns Int\n    return n + 1\n\n");
    for at in 1..300 {
        let before = at - 1;
        source +=
            &format!("to f{at} of n: Int returns Int\n    return (f{before} of (n + 1)) + 1\n\n");
    }
    source += "print f299 of 5\n";
    assert_eq!(checks(&source, "many_calls"), 0);
}

/// LLVM takes ever longer for a function with thousands of steps. The top level
/// runs only once, so without a loop there is nothing to win.
#[test]
fn a_long_top_level_is_not_optimized() {
    let top_level = |source: &str| {
        let text = llvm(source, "long");
        let line = text.lines().find(|line| line.contains("@flowt_main()"));
        line.unwrap().to_string()
    };
    let lines: String = (0..500)
        .map(|at| format!("name{at} = \"a{at}\"\nprint \"{{name{at}}}!\"\n"))
        .collect();
    assert!(top_level(&lines).contains("noinline optnone"));
    let loops = format!("{lines}for i in 1 to 9\n    print i\n");
    assert!(!top_level(&loops).contains("optnone"));
    assert!(!top_level("print 1\n").contains("optnone"));
}

/// Each value of a long table would be a step of its own.
#[test]
fn a_table_is_one_step() {
    for value in ["1", "\"hen\""] {
        let values = vec![value; 1000].join(", ");
        let text = llvm(&format!("list = [{values}]\nprint list\n"), "table");
        assert!(text.contains("[1000 x "));
        let start = text.find("@flowt_main()").unwrap();
        let end = start + text[start..].find("\n}").unwrap();
        assert!(text[start..end].lines().count() < 40);
    }
}
