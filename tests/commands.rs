//! The `flowt` command itself: exit codes, `--json`, where files go, and the
//! two errors that need special conditions.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

/// An empty folder for one test.
fn folder(name: &str) -> PathBuf {
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&path);
    fs::create_dir_all(&path).unwrap();
    path
}

fn flowt(arguments: &[&str], folder: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_flowt"))
        .args(arguments)
        .current_dir(folder)
        .output()
        .unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[test]
fn json_has_one_object_per_error() {
    let output = flowt(&["check", "--json", "tests/reject/text_plus.flowt"], root());
    assert_eq!(output.status.code(), Some(1));
    let expected = concat!(
        r#"{"code":"E0205","file":"tests/reject/text_plus.flowt","line":5,"column":7,"length":12,"#,
        r#""message":"Text can't be joined with +.","#,
        r#""fix":"put the values inside one text: \"{first}{last}\"."}"#,
        "\n",
        r#"{"code":"E0205","file":"tests/reject/text_plus.flowt","line":6,"column":7,"length":13,"#,
        r#""message":"Text can't be joined with +.","#,
        r#""fix":"put the values inside one text: \"total: {5}\"."}"#,
        "\n",
    );
    assert_eq!(text(&output.stderr), expected);
}

#[test]
fn json_covers_a_program_that_stops() {
    let output = flowt(&["run", "--json", "tests/stop/overflow_add.flowt"], root());
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(text(&output.stdout), "9223372036854775807\n");
    let error = text(&output.stderr);
    assert!(
        error.starts_with(
            r#"{"code":"E0901","file":"tests/stop/overflow_add.flowt","line":5,"column":5,"length":5,"#
        ),
        "{error}"
    );
    assert!(error.ends_with("\"fix\":null}\n"), "{error}");
}

/// The reason comes from the program, so it can hold anything.
#[test]
fn json_covers_a_reason_with_symbols() {
    let output = flowt(
        &["run", "--json", "tests/stop/fail_with_symbols.flowt"],
        root(),
    );
    assert_eq!(output.status.code(), Some(2));
    let expected = concat!(
        r#"{"code":"E0910","file":"tests/stop/fail_with_symbols.flowt","line":5,"column":5,"length":11,"#,
        r#""message":"The program stopped: It is 2, {\u0022quoted\u0022}\u000aand on two lines \u005c here.","#,
        r#""fix":null}"#,
        "\n",
    );
    assert_eq!(text(&output.stderr), expected);
}

#[test]
fn columns_count_characters() {
    let folder = folder("columns");
    fs::write(folder.join("a.flowt"), "print \"é日\" is missing\n").unwrap();
    let output = flowt(&["check", "--json", "a.flowt"], &folder);
    let error = text(&output.stderr);
    assert!(error.contains(r#""column":15,"length":7"#), "{error}");
}

#[test]
fn check_is_silent_when_all_is_well() {
    let output = flowt(&["check", "tests/run/hello.flowt"], root());
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(text(&output.stdout) + &text(&output.stderr), "");
}

#[test]
fn build_puts_the_program_in_the_current_folder() {
    let folder = folder("build");
    let source = root().join("tests/run/hello.flowt");
    let output = flowt(&["build", source.to_str().unwrap()], &folder);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    let program = Command::new(folder.join("hello")).output().unwrap();
    assert_eq!(text(&program.stdout), "Hello, world\n");

    // Building again replaces it.
    let output = flowt(&["build", source.to_str().unwrap()], &folder);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
}

#[test]
fn build_never_overwrites_a_file_that_is_not_a_program() {
    let folder = folder("overwrite");
    fs::write(folder.join("notes"), "my notes").unwrap();
    fs::write(folder.join("notes.flowt"), "print 1\n").unwrap();
    let output = flowt(&["build", "notes.flowt"], &folder);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        fs::read_to_string(folder.join("notes")).unwrap(),
        "my notes"
    );
}

#[test]
fn wrong_commands_explain_themselves() {
    let folder = folder("usage");
    fs::write(folder.join("plain.txt"), "print 1\n").unwrap();
    for arguments in [
        &["run"][..],
        &["run", "missing.flowt"],
        &["run", "plain.txt"],
        &["dance", "a.flowt"],
        &["check", "--fast", "a.flowt"],
        &["fmt"],
        &["fmt", "a.flowt"],
        &["fmt", "plain.txt"],
        &["outline"],
        &["outline", "a.flowt"],
    ] {
        let output = flowt(arguments, &folder);
        assert_eq!(output.status.code(), Some(1), "{arguments:?}");
        assert!(!output.stderr.is_empty(), "{arguments:?}");
    }
}

#[test]
fn fmt_works_on_files_and_folders() {
    let folder = folder("fmt");
    fs::create_dir_all(folder.join("parts/.hidden")).unwrap();
    let messy = "a=1\nif a>0\n    print a\n";
    let clean = "a = 1\nif a > 0, print a\n";
    let names = [
        "a.flowt",
        "parts/b.flowt",
        "parts/.hidden/c.flowt",
        "parts/d.txt",
    ];
    for name in names {
        fs::write(folder.join(name), messy).unwrap();
    }
    fs::write(folder.join("e.flowt"), clean).unwrap();
    let read = |name: &str| fs::read_to_string(folder.join(name)).unwrap();

    let output = flowt(&["fmt", "--check", "."], &folder);
    assert_eq!(output.status.code(), Some(1));
    let shown = text(&output.stderr);
    assert_eq!(shown.lines().count(), 2, "{shown}");
    assert_eq!(read("a.flowt"), messy);

    let output = flowt(&["fmt", "a.flowt", "parts"], &folder);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    assert_eq!(read("a.flowt"), clean);
    assert_eq!(read("parts/b.flowt"), clean);
    assert_eq!(read("parts/.hidden/c.flowt"), messy);
    assert_eq!(read("parts/d.txt"), messy);

    let output = flowt(&["fmt", "--check", "."], &folder);
    assert_eq!(output.status.code(), Some(0));
}

/// A file with a mistake stays as it is, and the others are still formatted.
#[test]
fn fmt_leaves_mistakes_alone() {
    let folder = folder("fmt_mistake");
    fs::write(folder.join("a.flowt"), "print \"a\nb=1\n").unwrap();
    fs::write(folder.join("b.flowt"), "b=1\n").unwrap();
    let output = flowt(&["fmt", "a.flowt", "b.flowt"], &folder);
    assert_eq!(output.status.code(), Some(1));
    assert!(text(&output.stderr).starts_with("E0104 a.flowt line 1\n"));
    let read = |name: &str| fs::read_to_string(folder.join(name)).unwrap();
    assert_eq!(read("a.flowt"), "print \"a\nb=1\n");
    assert_eq!(read("b.flowt"), "b = 1\n");
}

/// Editors send the text that isn't saved yet.
#[test]
fn fmt_works_on_the_input() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_flowt"))
        .args(["fmt", "-"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    std::io::Write::write_all(&mut input, "a=\"é\"\n".as_bytes()).unwrap();
    drop(input);
    let output = child.wait_with_output().unwrap();
    assert_eq!(text(&output.stdout), "a = \"é\"\n");
}

#[test]
fn outline_leaves_out_the_bodies() {
    let folder = folder("outline");
    let program = "# About birds.\n\nuse text\n\nconstant most = 3\n\n# One bird.\nthing Bird\n    # Its own name.\n    name: Text\n\nto greet bird: Bird\n    # inside\n    print bird.name\n\nbird = Bird(name: \"a\")\nif most > 2\n    greet bird\n";
    fs::write(folder.join("birds.flowt"), program).unwrap();
    let output = flowt(&["outline", "birds.flowt"], &folder);
    assert_eq!(output.status.code(), Some(0));
    let expected = "# About birds.\n\nuse text\n\nconstant most = 3  # line 5\n\n# One bird.\nthing Bird  # line 8\n    # Its own name.\n    name: Text\n\nto greet bird: Bird  # line 12\n\n# What it does is on lines 16 to 18.\n";
    assert_eq!(text(&output.stdout), expected);
}

#[test]
fn unusual_file_names_work() {
    let folder = folder("names");
    let name = "it's a \"test\" 100%.flowt";
    fs::write(folder.join(name), "print 1 // 0\n").unwrap();
    let output = flowt(&["run", name], &folder);
    assert_eq!(output.status.code(), Some(2));
    assert!(text(&output.stderr).contains(name));
}

#[cfg(target_os = "linux")]
#[test]
fn failing_to_write_output_is_an_error() {
    let full = fs::OpenOptions::new()
        .write(true)
        .open("/dev/full")
        .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_flowt"))
        .args(["run", "tests/run/hello.flowt"])
        .current_dir(root())
        .stdout(std::process::Stdio::from(full))
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(text(&output.stderr).starts_with("E0904 "));
}

#[cfg(target_os = "linux")]
#[test]
fn running_out_of_memory_is_an_error() {
    let folder = folder("memory");
    let source = "line = \"0123456789\"\nfor n in 1 to 60\n    line = \"{line}{line}\"\n";
    fs::write(folder.join("grow.flowt"), source).unwrap();
    let built = flowt(&["build", "grow.flowt"], &folder);
    assert_eq!(built.status.code(), Some(0), "{}", text(&built.stderr));
    let output = Command::new("sh")
        .args(["-c", "ulimit -v 200000; exec ./grow"])
        .current_dir(&folder)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(text(&output.stderr).starts_with("E0903 "));
}

/// A thing can hold a list of itself, and a long enough chain doesn't fit on
/// the stack when it is followed to its end.
#[test]
fn lists_too_deep_inside_each_other_are_an_error() {
    let folder = folder("nested");
    let source = "\
thing Link
    next: List of Link

chain = Link(next: [])
for n in 1 to 4000
    chain = Link(next: [copy of chain])
print \"done\"
";
    fs::write(folder.join("chain.flowt"), source).unwrap();
    let built = flowt(&["build", "chain.flowt"], &folder);
    assert_eq!(built.status.code(), Some(0), "{}", text(&built.stderr));
    let run = |stack: u32| {
        Command::new("sh")
            .arg("-c")
            .arg(format!("ulimit -s {stack}; exec ./chain"))
            .current_dir(&folder)
            .output()
            .unwrap()
    };
    assert_eq!(text(&run(4096).stdout), "done\n");
    let output = run(256);
    assert_eq!(output.status.code(), Some(2), "{}", output.status);
    let error = text(&output.stderr);
    assert!(error.starts_with("E0909 chain.flowt\n"), "{error}");
}

/// The clock follows the time zone of the place where the program runs.
#[test]
fn the_clock_shows_local_time() {
    let folder = folder("clock");
    let source = "\
use time

here = now
print seconds_since_1970
print date of here
print clock of here
print here.hour * 3600 + here.minute * 60 + here.second
";
    fs::write(folder.join("clock.flowt"), source).unwrap();
    let built = flowt(&["build", "clock.flowt"], &folder);
    assert_eq!(built.status.code(), Some(0), "{}", text(&built.stderr));
    // Five hours ahead of UTC.
    let output = Command::new(folder.join("clock"))
        .env("TZ", "XYZ-5")
        .output()
        .unwrap();
    let printed = text(&output.stdout);
    let lines: Vec<&str> = printed.lines().collect();
    let [seconds, date, clock, of_day] = lines[..] else {
        panic!("{printed}");
    };
    let seconds: i64 = seconds.parse().unwrap();
    let of_day: i64 = of_day.parse().unwrap();
    // The clock is read twice, and a second can pass in between.
    let late = (seconds + 5 * 3600 - of_day).rem_euclid(86_400);
    assert!(late <= 5, "{printed}");
    let hours = format!(
        "{:02}:{:02}:{:02}",
        of_day / 3600,
        of_day / 60 % 60,
        of_day % 60
    );
    assert_eq!(clock, hours);
    assert!(date.len() == 10 && date > "2026", "{printed}");
}

/// What comes in doesn't have to be text, or end with a line end.
#[test]
fn any_input_can_be_read() {
    let folder = folder("any_input");
    let source = "\
use input
use text

while true
    line = next_line otherwise break
    print \"{length of line}: {part of line from 0 to 5}\"
print arguments
";
    fs::write(folder.join("read.flowt"), source).unwrap();
    let mut input = b"ok\r\n\xff\xfeA\xe2\x82\n".to_vec();
    input.extend(vec![b'y'; 1_000_000]);
    input.extend(b"\n\nlast \xf0\x9f");
    fs::write(folder.join("input"), input).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_flowt"))
        .args(["run", "read.flowt", "", "a b", "--json"])
        .current_dir(&folder)
        .env("FLOWT_SANITIZE", "1")
        .stdin(fs::File::open(folder.join("input")).unwrap())
        .output()
        .unwrap();
    let expected = "\
2: ok
5: \u{fffd}\u{fffd}A\u{fffd}\u{fffd}
1000000: yyyyyy
0: 
7: last \u{fffd}
[\"\", \"a b\", \"--json\"]
";
    assert_eq!(text(&output.stdout), expected, "{}", text(&output.stderr));
}

#[cfg(target_os = "linux")]
#[test]
fn a_full_disk_is_a_reason_to_fail() {
    let folder = folder("full_disk");
    let source = "use files\n\nsave \"x\" to \"/dev/full\" otherwise fail\n";
    fs::write(folder.join("save.flowt"), source).unwrap();
    let output = flowt(&["run", "save.flowt"], &folder);
    assert_eq!(output.status.code(), Some(2));
    let error = text(&output.stderr);
    assert!(
        error.contains("The disk has no room left for /dev/full."),
        "{error}"
    );
}
