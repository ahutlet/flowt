//! The `flowt` command itself: exit codes, `--json`, where files go, and the
//! two errors that need special conditions.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use flowt_tests::root;

/// An empty folder for one test.
fn folder(name: &str) -> PathBuf {
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&path);
    fs::create_dir_all(&path).unwrap();
    path
}

fn flowt(arguments: &[&str], folder: &Path) -> Output {
    Command::new(flowt_tests::flowt())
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

/// A program that ends by itself says too if its output was lost, and a file that gets too
/// large for the limits of the system is a failure as others are.
#[cfg(target_os = "linux")]
#[test]
fn lost_output_and_too_large_files_are_noticed() {
    let folder = folder("lost_output");
    let page = "use input\n\nprint \"three hens\"\nend_program with 0\n";
    fs::write(folder.join("lost.flowt"), page).unwrap();
    let page = "use files\nuse text\n\nsave (repeated \"hen \" by 1000000) to \"large.txt\" otherwise\n    print problem\n";
    fs::write(folder.join("large.flowt"), page).unwrap();
    for name in ["lost", "large"] {
        let built = flowt(&["build", &format!("{name}.flowt")], &folder);
        assert_eq!(text(&built.stderr), "");
    }
    let run = |script: &str| {
        Command::new("sh")
            .args(["-c", script])
            .current_dir(&folder)
            .output()
            .unwrap()
    };
    let lost = run("./lost > /dev/full");
    assert_eq!(lost.status.code(), Some(2));
    assert!(text(&lost.stderr).starts_with("E0904 "));
    let large = run("ulimit -f 100; ./large");
    assert_eq!(large.status.code(), Some(0));
    assert!(text(&large.stdout).starts_with("large.txt couldn't be written: "));
    assert!(!folder.join("large.txt").exists());
}

/// What went wrong goes out beside the output, and others see how a program ended.
#[test]
fn a_program_can_say_how_it_ends() {
    let page = "use input\n\nto finish_with status: Int\n    show_problem \"The \\\"hens\\\" are out.\"\n    end_program with status\n\nprint \"before\"\nfinish_with (Int from arguments[0] otherwise 0)\nprint \"never\"\n";
    let folder = folder("status_at_the_end");
    fs::write(folder.join("ending.flowt"), page).unwrap();
    for (number, status) in [("0", 0), ("3", 3), ("255", 255), ("256", 1), ("-1", 1)] {
        let output = flowt(&["run", "ending.flowt", number], &folder);
        assert_eq!(output.status.code(), Some(status), "{number}");
        assert_eq!(text(&output.stdout), "before\n");
        assert_eq!(text(&output.stderr), "The \"hens\" are out.\n");
    }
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
        r#"{"code":"E0910","file":"tests/stop/fail_with_symbols.flowt","line":6,"column":5,"length":11,"#,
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
    let format = |page: &[u8]| {
        let mut child = Command::new(flowt_tests::flowt())
            .args(["fmt", "-"])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let mut input = child.stdin.take().unwrap();
        std::io::Write::write_all(&mut input, page).unwrap();
        drop(input);
        let output = child.wait_with_output().unwrap();
        (output.status.code(), text(&output.stdout))
    };
    assert_eq!(format("a=\"é\"\n".as_bytes()).1, "a = \"é\"\n");
    // A mark that nobody sees, and lines from Windows.
    assert_eq!(format(b"\xef\xbb\xbfa=1\n").1, "a = 1\n");
    let long = b"a=\"\"\"\r\n    b\r\n\"\"\"\r\n";
    assert_eq!(format(long).1, "a = \"\"\"\n    b\n\"\"\"\n");
    // What isn't text would be lost.
    assert_eq!(format(b"a = \"\xff\"\n"), (Some(1), String::new()));
}

/// Doing it again changes nothing.
#[test]
fn fmt_is_done_after_one_time() {
    let folder = folder("fmt-once");
    for (before, after) in [
        (
            "x = 1\nif x is 1\n\n    print x\n",
            "x = 1\nif x is 1, print x\n",
        ),
        ("x = 5 -3\nprint x -3\n", "x = 5 - 3\nprint x -3\n"),
        // A mistake stays, for its error to explain.
        (
            "x = 1\nif x is 1\n    use time\n",
            "x = 1\nif x is 1\n    use time\n",
        ),
        ("use text\n\nx = 1\n\nuse lists\n", "x = 1\n\nuse lists\n"),
        // A comment at the end of a list belongs to it.
        ("x = [\n    1,\n# end\n]\n", "x = [\n    1,\n    # end\n]\n"),
    ] {
        fs::write(folder.join("a.flowt"), before).unwrap();
        flowt(&["fmt", "a.flowt"], &folder);
        assert_eq!(fs::read_to_string(folder.join("a.flowt")).unwrap(), after);
        let again = flowt(&["fmt", "--check", "a.flowt"], &folder);
        assert_eq!(again.status.code(), Some(0), "{after}");
    }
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
    let output = Command::new(flowt_tests::flowt())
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
for n in 1 to 8000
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
/// The clock goes forward on 8 March 2026 there, and back on 1 November.
#[test]
fn dates_know_about_summer_time() {
    let folder = folder("summer-time");
    let source = r#"use time

to show written: Text
    time = time_from written otherwise now
    print "{date of time} {clock of time} {seconds_at time}"

show "2026-12-24T18:30:05Z"
show "2026-07-01T12:00:00+02:00"
show "2026-07-01 23:59:59.5-0330"
show "2026-03-08 02:30"
show "2026-11-01 01:30"

to hour_after written: Text
    time = in_seconds 3600 from (time_from written otherwise now)
    print clock of time

hour_after "2026-03-08 01:30"
hour_after "2026-11-01 01:30"
hour_after "2026-11-01 00:30"
print clock of (in_days 1 from (time_from "2026-03-07 12:00" otherwise now))

# In the night when clocks go back, this comes twice, an hour apart.
start = time_from "2026-11-01T05:30:00Z" otherwise fail
later = time_from "2026-11-01T06:30:00Z" otherwise fail
print "{clock of start} {clock of later} {start is later} {later.is_repeated}"
print "{world_time of start} {world_time of later} {seconds_from start to later}"
print "{seconds_at later} {world_time of (in_days 1 from later)} {(in_days 1 from later).is_repeated}"
wrong = 0
for i in 0 to 20000
    seconds = i * 86399 // 4 + 1600000000
    if seconds_at (time_at seconds) is not seconds, wrong = wrong + 1
print wrong
"#;
    fs::write(folder.join("summer.flowt"), source).unwrap();
    let output = Command::new(flowt_tests::flowt())
        .args(["run", "summer.flowt"])
        .env("TZ", "America/Toronto")
        .current_dir(&folder)
        .output()
        .unwrap();
    assert_eq!(text(&output.stderr), "");
    let expected = "\
2026-12-24 13:30:05 1798137005
2026-07-01 06:00:00 1782900000
2026-07-01 23:29:59 1782962999
2026-03-08 02:30:00 1772955000
2026-11-01 01:30:00 1793511000
03:30:00
01:30:00
01:30:00
12:00:00
01:30:00 01:30:00 false true
2026-11-01T05:30:00Z 2026-11-01T06:30:00Z 3600
1793514600 2026-11-02T06:30:00Z false
0
";
    assert_eq!(text(&output.stdout), expected);
}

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
    let output = Command::new(flowt_tests::flowt())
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

/// Fixes a file, and gives what it says, its errors and the new text.
fn fixed(name: &str, before: &str) -> (Output, String) {
    let folder = folder(&format!("fix-{name}"));
    let path = folder.join("a.flowt");
    fs::write(&path, before).unwrap();
    let output = flowt(&["fix", "a.flowt"], &folder);
    (output, fs::read_to_string(&path).unwrap())
}

/// Mistakes with an exact fix, one for each kind.
#[test]
fn fix_writes_what_the_errors_say() {
    let cases = [
        // A copy where the name is still needed, and a handover where it isn't.
        (
            "names = [\"a\"]\nname = \"b\"\nadd name to changing names\nprint name\nprint names\n",
            "names = [\"a\"]\nname = \"b\"\nadd copy of name to changing names\nprint name\nprint names\n",
        ),
        (
            "names = [\"a\"]\nname = \"b\"\nadd name to changing names\nprint names\n",
            "names = [\"a\"]\nname = \"b\"\nadd give name to changing names\nprint names\n",
        ),
        (
            "words = [\"a\", \"b\"]\nfirst = words[0]\nprint first\nprint words\n",
            "words = [\"a\", \"b\"]\nfirst = copy of words[0]\nprint first\nprint words\n",
        ),
        (
            "to first of list: List of Text returns Text\n    return list[0]\n\nprint first of [\"a\"]\n",
            "to first of list: List of Text returns Text\n    return copy of list[0]\n\nprint first of [\"a\"]\n",
        ),
        // Given away too early.
        (
            "name = \"b\"\nnames = [give name]\nprint name\nprint names\n",
            "name = \"b\"\nnames = [copy of name]\nprint name\nprint names\n",
        ),
        // Two parts of the library, below the first comment.
        (
            "# Sorts words.\nlist = words of \"b a\"\nsort changing list\nprint list\n",
            "# Sorts words.\nuse lists\nuse text\n\nlist = words of \"b a\"\nsort changing list\nprint list\n",
        ),
        // Calls inside calls.
        (
            "# What it is.\nto shout word: Text\n    print uppercase of word\n",
            "use text\n\n# What it is.\nto shout word: Text\n    print uppercase of word\n",
        ),
        (
            "# About all of it.\n\n# What it is.\npublic to shout word: Text\n    print uppercase of word\n",
            "# About all of it.\n\nuse text\n\n# What it is.\npublic to shout word: Text\n    print uppercase of word\n",
        ),
        (
            "use text\n\nprint count of words of \"a b\"\n",
            "use text\n\nprint count of (words of \"a b\")\n",
        ),
        (
            "use text\n\nprint length of joined from [\"a\", \"b\"] with \", \"\n",
            "use text\n\nprint length of (joined from [\"a\", \"b\"] with \", \")\n",
        ),
        // Braces in a text.
        (
            "mark = \"{\"\nprint mark is \"}\"\n",
            "mark = \"{{\"\nprint mark is \"}}\"\n",
        ),
        // A name with a capital letter, everywhere, unless the other one is taken.
        (
            "H = 3\nw = H + 1\nprint \"{H} {w} H\"\n",
            "h = 3\nw = h + 1\nprint \"{h} {w} H\"\n",
        ),
        // Math at the end of a call belongs to its last value.
        (
            "use text\n\nn = 3\nprint part of \"hello\" from 0 to n - 1\n",
            "use text\n\nn = 3\nprint part of \"hello\" from 0 to (n - 1)\n",
        ),
        (
            "use text\n\nn = 3\nprint part of \"hello\" from 0 to n + 1\n",
            "use text\n\nn = 3\nprint part of \"hello\" from 0 to (n + 1)\n",
        ),
        // What a call leaves out.
        (
            "list = [1]\nadd 5 to list\nprint list\n",
            "list = [1]\nadd 5 to changing list\nprint list\n",
        ),
        // One mistake behind the other.
        (
            "bits = [\"a\", \"b\"]\nprint joined from reversed of bits with \"\"\n",
            "use lists\nuse text\n\nbits = [\"a\", \"b\"]\nprint joined from (reversed of bits) with \"\"\n",
        ),
        (
            "parts = parts of \"a,b\" by \",\"\nprint parts\n",
            "use text\n\nparts = parts of \"a,b\" by \",\"\nprint parts\n",
        ),
        (
            "x = 2.5\nprint \"{x with 1 decimals}\"\n",
            "x = 2.5\nprint \"{x with 1 decimal}\"\n",
        ),
        // What other languages write.
        ("x = Int(3.5)\nprint x\n", "x = Int of (3.5)\nprint x\n"),
        (
            "x = 5\nx += 2 * 3\nprint x\n",
            "x = 5\nx = x + 2 * 3\nprint x\n",
        ),
        // All of what comes after it is taken away.
        (
            "x = 50\nx -= 2 + 3 # five\nprint x\n",
            "x = 50\nx = x - (2 + 3)  # five\nprint x\n",
        ),
        ("print 5 + \"a\"\n", "print \"{5}a\"\n"),
        // A constant never changes, so a copy is all that can be meant.
        (
            "constant straw = \"straw\"\nconstant days = [\"Mon\"]\n\nthing Hen\n    nest: Text = straw\n    days: List of Text = days\n\nprint Hen()\n",
            "constant straw = \"straw\"\nconstant days = [\"Mon\"]\n\nthing Hen\n    nest: Text = copy of straw\n    days: List of Text = copy of days\n\nprint Hen()\n",
        ),
        // A page that was written for the web, with braces that hold no value.
        (
            "title = \"Hens\"\nprint \"\"\"\n    body {\n        margin: 0;\n    }\n    p { color: red; }\n    <h1>{title}</h1>\n    let hens = {\"Bella\": 5};\n\"\"\"\n",
            "title = \"Hens\"\nprint \"\"\"\n    body {{\n        margin: 0;\n    }}\n    p {{ color: red; }}\n    <h1>{title}</h1>\n    let hens = {{\"Bella\": 5}};\n\"\"\"\n",
        ),
        (
            "x = 5\nif x > 3:\n    print x\n",
            "x = 5\nif x > 3, print x\n",
        ),
    ];
    for (at, (before, after)) in cases.iter().enumerate() {
        let (output, new) = fixed(&format!("each{at}"), before);
        assert_eq!(text(&output.stderr), "", "{before}");
        assert_eq!(output.status.code(), Some(0), "{before}");
        assert_eq!(new, *after);
        assert!(text(&output.stdout).starts_with("Line "), "{before}");
        // Then there is nothing left to do.
        let (again, same) = fixed(&format!("again{at}"), after);
        assert_eq!(text(&again.stdout), "Nothing to fix.\n");
        assert_eq!(same, *after);
    }
}

/// Some errors can mean that whoever wrote the program is wrong about what it
/// does. Those stay, even if it is clear what to write.
#[test]
fn fix_leaves_decisions_to_you() {
    let cases = [
        // In many languages this changes the cow in the list too.
        (
            "E0302",
            "thing Cow\n    name: Text\n    age: Int\n\ncows = [Cow(name: \"Bella\", age: 3)]\ncow = cows[0]\ncow.age = 4\nprint cows[0].age\n",
        ),
        (
            "E0302",
            "grid = [[1, 2], [3, 4]]\nrow = grid[0]\nrow[1] = 5\nprint \"{row} {grid}\"\n",
        ),
        (
            "E0303",
            "to oldest of herds: List of List of Text returns List of Text\n    return herds[0]\n\nprint oldest of [[\"Bella\"]]\n",
        ),
        // Handing it over isn't right, and neither is copying it unasked.
        (
            "E0302",
            "row = [1]\nrows = [[2]]\nadd row to changing rows\nadd 5 to changing row\nprint \"{row} {rows}\"\n",
        ),
        // It uses up hay, which its name doesn't say.
        (
            "E0121",
            "thing Farm\n    hay: Int\n    cows: Int\n\nto days_left of changing farm: Farm returns Int\n    farm.hay = farm.hay - farm.cows\n    return farm.hay // farm.cows\n\nfarm = Farm(hay: 30, cows: 5)\ndays = days_left of farm\nprint days\n",
        ),
        // A type or a shape keeps its name everywhere, whatever is wrong with one line.
        (
            "E0135",
            "choice Payment\n    Cash(amount: Float)\n    Unpaid\n\nto worth of payment: Payment returns Float\n    match payment\n        Cash, return payment.amount\n        Unpaid, return 0.0\n\npay = Cash(amount: 2.0)\nprint worth of pay\n",
        ),
        (
            "E0135",
            "choice Payment\n    Cash amount: Float\n    Unpaid\n\nto worth of payment: Payment returns Float\n    match payment\n        Cash, return payment.amount\n        Unpaid, return 0.0\n\npay = Cash(amount: 2.0)\nprint worth of pay\n",
        ),
        (
            "E0135",
            "choice Payment = Cash or Unpaid\n\nto worth of payment: Payment returns Float\n    match payment\n        Cash, return payment.amount\n        Unpaid, return 0.0\n\npay = Cash(amount: 2.0)\nprint worth of pay\n",
        ),
        (
            "E0127",
            "thing Payment\n    Cash\n        amount: Float\n    Unpaid\n\nto worth of payment: Payment returns Float\n    match payment\n        Cash, return payment.amount\n        Unpaid, return 0.0\n\npay = Cash(amount: 2.0)\nprint worth of pay\n",
        ),
        (
            "E0110",
            "choice Tile\n    Wall\n    Floor\n\ntile = Wall\nWall = 3\nprint tile\n",
        ),
        (
            "E0110",
            "to total of list: List of Int returns Int\n    sum = 0\n    for n in list\n        sum = sum + n\n    return sum\n\nprice = 7.5\nprint total of [Int price, 3]\n",
        ),
        (
            "E0110",
            "thing Trip\n    From: Text\n\ntrip = Trip(From: \"a\")\nprint trip.From\n",
        ),
        (
            "E0110",
            "choice Payment\n    Cash\n    Unpaid\n\npay = Cash\nif pay is Gold, print pay\n",
        ),
        // Each of these means something else in another language.
        ("E0101", "seen = {1, 2}\nprint seen\n"),
        (
            "E0121",
            "line = \"a b a\".replace(\"a\", \"c\")\nprint line\n",
        ),
        (
            "E0111",
            "hens = [\"a\"]\nfor (const x in hens)\n    print x\n",
        ),
        // These look mechanical, and would mean something else after that.
        ("E0101", "ages = {}\nprint ages\n"),
        ("E0101", "milk = \"m\"\nprices = {milk: 2}\nprint prices\n"),
        (
            "E0111",
            "x = 1\nif x > 0\n    let x = 2\n    print x\nprint x\n",
        ),
        (
            "E0218",
            "ages = [\"Ann\": 41]\nfor i, name in enumerate(ages)\n    print name\n",
        ),
        (
            "E0218",
            "names = [\"Ann\"]\nfor pair in enumerate(names)\n    print pair\n",
        ),
        (
            "E0121",
            "ages = [\"Ann\": 41]\nfor entry in ages.items()\n    print entry\n",
        ),
        (
            "E0111",
            "n = 6\nfor (let i = 0; i < n; i++)\n    n = n - 1\n    print i\n",
        ),
        (
            "E0111",
            "todo = [1]\nfor (let i = 0; i < todo.length; i++)\n    if i < 3, add i to changing todo\nprint todo\n",
        ),
        ("E0107", "n = 7\nprint \"{n:5}|\"\n"),
        ("E0107", "name = \"Bo\"\nprint \"Hello name}!\"\n"),
        (
            "E0246",
            "stock = [\"hay\": 0]\nleft = stock[\"hay\"]\nif left, print \"in stock\"\n",
        ),
        ("E0101", "name = \"Bo\"\nprint \"{name!r}\"\n"),
        ("E0121", "numbers = [1, 1, 2]\nprint numbers.count(1)\n"),
        (
            "E0121",
            "numbers = [1, 1, 2]\nnumbers.insert(0, 9)\nprint numbers\n",
        ),
        // What should happen without the file?
        (
            "E0249",
            "use files\n\npage = contents of \"page.txt\"\nprint page\n",
        ),
    ];
    for (at, (code, before)) in cases.iter().enumerate() {
        let (output, new) = fixed(&format!("decide{at}"), before);
        assert_eq!(output.status.code(), Some(1), "{new}");
        assert_eq!(new, *before);
        let errors = text(&output.stderr);
        assert!(errors.starts_with(code), "{errors}");
    }
}

/// Adding a part of the library can show what is wrong behind it.
#[test]
fn fix_goes_on_after_a_missing_part() {
    let before = "line = next_line\nprint length of line\n";
    let (output, new) = fixed("behind", before);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        new,
        "use input\nuse text\n\nline = next_line\nprint length of line\n"
    );
    let errors = text(&output.stderr);
    assert!(errors.contains("E0246 a.flowt line 5\n"), "{errors}");
}

/// It says which lines it changed, by their numbers in the new file.
#[test]
fn fix_says_what_it_did() {
    let (output, new) = fixed(
        "says",
        "names = [\"b\", \"a\"]\nsort changing names\nfirst = names[0]\nprint \"{first} {names}\"\n",
    );
    let said = "Line 1: use lists\nLine 5: first = copy of names[0]\n";
    assert_eq!(text(&output.stdout), said, "{new}");
}

/// What it can't fix stays, with its error, and the rest is still fixed.
#[test]
fn fix_leaves_the_rest_to_you() {
    let before = "names = [\"a\"]\nname = names[0]\nprint names + 5\nprint nmae\n";
    let (output, new) = fixed("rest", before);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(new, before, "a type error comes before the owners");
    assert!(
        text(&output.stderr).contains("E0206 a.flowt line 3"),
        "{}",
        text(&output.stderr)
    );
    assert!(text(&output.stderr).contains("did you mean name?"));

    let before = "print count of words of \"a b\"\nprint 5 + true\n";
    let (output, new) = fixed("part", before);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        new,
        "use text\n\nprint count of (words of \"a b\")\nprint 5 + true\n"
    );
    // The errors are about the new file.
    let errors = text(&output.stderr);
    assert!(errors.contains("a.flowt line 4\n"), "{errors}");

    // A line that does nothing is only seen when the one above it is written well.
    let function = "to doubled n: Int returns Int\n    return n * 2\n\nlist: List of Int = []\n";
    let before = format!("{function}add doubled 3 to changing list\ndoubled 4\nprint list\n");
    let (output, new) = fixed("uncovered", &before);
    assert_eq!(output.status.code(), Some(1));
    let after = format!("{function}add (doubled 3) to changing list\ndoubled 4\nprint list\n");
    assert_eq!(new, after);
    let errors = text(&output.stderr);
    assert!(errors.starts_with("E0114 a.flowt line 6\n"), "{errors}");
}

/// A program finds the files that belong to it, wherever it is started from.
#[test]
fn a_program_knows_its_own_folder() {
    let folder = folder("own folder é");
    fs::create_dir_all(folder.join("app/data")).unwrap();
    fs::write(folder.join("app/data/name.txt"), "Bella").unwrap();
    let source =
        "use files\n\nprint contents of \"{program_folder}/data/name.txt\" otherwise fail\n";
    fs::write(folder.join("app/a.flowt"), source).unwrap();
    for (from, path) in [
        ("", "app/a.flowt"),
        ("app", "a.flowt"),
        ("app/data", "../a.flowt"),
    ] {
        let ran = flowt(&["run", path], &folder.join(from));
        assert_eq!(text(&ran.stdout), "Bella\n", "{}", text(&ran.stderr));
    }
    let built = flowt(&["build", "a.flowt"], &folder.join("app"));
    assert!(built.status.success(), "{}", text(&built.stderr));
    let ran = Command::new(folder.join("app/a"))
        .current_dir(&folder)
        .output()
        .unwrap();
    assert_eq!(text(&ran.stdout), "Bella\n", "{}", text(&ran.stderr));
}

/// Two programs that talk to each other: each waits for what the other printed.
#[test]
fn what_was_printed_goes_out_before_waiting() {
    let folder = folder("talk");
    let source = "use input\n\nprint \"ready\"\nwhile true\n    line = next_line\n    if line is nothing, break\n    print \"you said {line}\"\n";
    fs::write(folder.join("a.flowt"), source).unwrap();
    let built = flowt(&["build", "a.flowt"], &folder);
    assert!(built.status.success(), "{}", text(&built.stderr));
    let mut child = Command::new(folder.join("a"))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let output = child.stdout.take().unwrap();
    let (send, receive) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in std::io::BufRead::lines(std::io::BufReader::new(output)) {
            send.send(line.unwrap()).unwrap();
        }
    });
    let next = || {
        receive
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("it answers")
    };
    assert_eq!(next(), "ready");
    for word in ["hello", "again"] {
        std::io::Write::write_all(&mut input, format!("{word}\n").as_bytes()).unwrap();
        assert_eq!(next(), format!("you said {word}"));
    }
    drop(input);
    assert!(child.wait().unwrap().success());
}

/// The skills are part of the program, and the same as in the repository.
#[test]
fn skills_go_where_agents_look() {
    let folder = folder("skills");
    let output = flowt(&["skills", "."], &folder);
    assert!(output.status.success(), "{}", text(&output.stderr));
    for agent in [".claude", ".agents"] {
        let skills = folder.join(agent).join("skills");
        for page in ["guide.md", "library.md"] {
            assert_eq!(
                fs::read_to_string(skills.join("flowt").join(page)).unwrap(),
                fs::read_to_string(root().join("docs").join(page)).unwrap()
            );
        }
        for name in ["flowt", "flowt-explain"] {
            let skill = fs::read_to_string(skills.join(name).join("SKILL.md")).unwrap();
            assert!(skill.starts_with(&format!("---\nname: {name}\ndescription: ")));
        }
    }
    // Again is fine, and something else with that name stays.
    assert!(flowt(&["skills", "."], &folder).status.success());
    fs::write(folder.join(".claude/skills/flowt/SKILL.md"), "mine").unwrap();
    let output = flowt(&["skills", "."], &folder);
    assert_eq!(output.status.code(), Some(1));
    let kept = fs::read_to_string(folder.join(".claude/skills/flowt/SKILL.md")).unwrap();
    assert_eq!(kept, "mine");
}

#[test]
fn a_program_reads_its_settings() {
    let folder = folder("settings");
    let source = r#"use input

print setting "FARM_NAME" otherwise "no name"
print setting "FARM_EMPTY" otherwise "nothing there"
for name in ["", "A=B", "FARM_BROKEN"]
    print setting name otherwise "nothing there"
"#;
    fs::write(folder.join("farm.flowt"), source).unwrap();
    let mut command = Command::new(flowt_tests::flowt());
    command.args(["run", "farm.flowt"]).current_dir(&folder);
    command.env("FARM_NAME", "Zoë's farm").env("FARM_EMPTY", "");
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        command.env("FARM_BROKEN", std::ffi::OsStr::from_bytes(b"a\xff"));
    }
    let output = command.output().unwrap();
    assert_eq!(text(&output.stderr), "");
    let expected = "Zoë's farm\n\nnothing there\nnothing there\na\u{FFFD}\n";
    assert_eq!(text(&output.stdout), expected);
}

/// Whoever reads a file while it is saved gets the old one or the new one, and
/// never a part.
#[cfg(unix)]
#[test]
fn saving_a_file_happens_all_at_once() {
    use std::os::unix::fs::PermissionsExt;
    let folder = folder("saving");
    let source = r#"use files
use text

a = repeated "a" by 300000
b = repeated "b" by 200000
for turn in 1 to 300
    save a to "link.txt" otherwise fail
    save b to "link.txt" otherwise fail
save "new" to "new.txt" otherwise fail
save "shown\n" to "/dev/stdout" otherwise fail
"#;
    fs::write(folder.join("saving.flowt"), source).unwrap();
    // It goes through links, and the file keeps its rights.
    fs::write(folder.join("real.txt"), "a").unwrap();
    fs::set_permissions(folder.join("real.txt"), fs::Permissions::from_mode(0o640)).unwrap();
    std::os::unix::fs::symlink("real.txt", folder.join("link.txt")).unwrap();
    let built = flowt(&["build", "saving.flowt"], &folder);
    assert_eq!(text(&built.stderr), "");
    let mut child = Command::new(folder.join("saving"))
        .current_dir(&folder)
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut seen = 0;
    while child.try_wait().unwrap().is_none() {
        let page = fs::read(folder.join("real.txt")).unwrap();
        let first = page[0];
        let length = if first == b'a' { 300_000 } else { 200_000 };
        assert!(
            page.len() == length || page == b"a",
            "{} letters",
            page.len()
        );
        assert!(page.iter().all(|letter| *letter == first));
        seen += 1;
    }
    assert!(seen > 10, "{seen}");
    let output = child.wait_with_output().unwrap();
    assert_eq!(text(&output.stdout), "shown\n");
    let is_link = fs::symlink_metadata(folder.join("link.txt")).unwrap();
    assert!(is_link.is_symlink());
    let mode = fs::metadata(folder.join("real.txt")).unwrap().permissions();
    assert_eq!(mode.mode() & 0o777, 0o640);
    // Nothing else is left behind.
    let mut names: Vec<String> = (fs::read_dir(&folder).unwrap())
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    let expected = ["link.txt", "new.txt", "real.txt", "saving", "saving.flowt"];
    assert_eq!(names, expected);
}

/// Links, files without rights and devices: nothing gets lost, and the reasons fit.
#[cfg(unix)]
#[test]
fn unusual_files_stay_what_they_are() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
    let folder = folder("unusual");
    let source = r#"use files

save "new" to "hard.txt" otherwise fail
save "new" to "to_missing.txt" otherwise fail
save "new" to "/dev/null" otherwise fail
save "new" to "closed.txt" otherwise
    print problem
save "new" to "loop" otherwise
    print problem
save "new" to "full/new.txt" otherwise
    print problem
append "more" to "full/old.txt" otherwise fail
save "all" to "full/old.txt" otherwise fail
print contents of "closed.txt" otherwise problem
print contents of "loop" otherwise problem
print contents of "/dev/null" otherwise problem
print files in "." otherwise [copy of problem]
print folders in "." otherwise [copy of problem]
print folders in "odd" otherwise [copy of problem]
print files in "odd" otherwise [copy of problem]
make_folder at "nowhere" otherwise
    print problem
make_folder at "loop" otherwise
    print problem
make_folder at "to_folder/deep/er" otherwise fail
copy_file from "script.sh" to "copy.sh" otherwise fail
move_file from "to_folder" to "moved" otherwise
    print problem
move_file from "nowhere" to "moved" otherwise fail
delete_file at "moved" otherwise fail
delete_file at "to_folder" otherwise
    print problem
"#;
    fs::write(folder.join("unusual.flowt"), source).unwrap();
    let mode = |name: &str, mode| {
        fs::set_permissions(folder.join(name), fs::Permissions::from_mode(mode)).unwrap();
    };
    for name in ["hard.txt", "closed.txt", "script.sh"] {
        fs::write(folder.join(name), "old").unwrap();
    }
    fs::hard_link(folder.join("hard.txt"), folder.join("hard2.txt")).unwrap();
    symlink("made.txt", folder.join("to_missing.txt")).unwrap();
    symlink("nothing", folder.join("nowhere")).unwrap();
    symlink("loop", folder.join("loop")).unwrap();
    fs::create_dir(folder.join("full")).unwrap();
    fs::write(folder.join("full/old.txt"), "old").unwrap();
    fs::create_dir(folder.join("free")).unwrap();
    symlink("free", folder.join("to_folder")).unwrap();
    fs::create_dir_all(folder.join("odd/fine")).unwrap();
    // A Mac takes no such names.
    let is_odd = cfg!(target_os = "linux");
    if is_odd {
        use std::os::unix::ffi::OsStrExt;
        let name = std::ffi::OsStr::from_bytes(b"odd\xff");
        fs::write(folder.join("odd").join(name), "").unwrap();
    }
    mode("closed.txt", 0o000);
    mode("script.sh", 0o755);
    mode("full", 0o555);
    let built = flowt(&["build", "unusual.flowt"], &folder);
    assert_eq!(text(&built.stderr), "");
    let output = Command::new(folder.join("unusual"))
        .current_dir(&folder)
        .output()
        .unwrap();
    mode("full", 0o755);
    mode("closed.txt", 0o644);
    assert_eq!(text(&output.stderr), "");
    let odd = match is_odd {
        true => r#"["A name in odd isn't UTF-8 text."]"#,
        false => "[]",
    };
    let expected = r#"This program isn't allowed to use closed.txt.
loop couldn't be written: Too many levels of symbolic links.
This program isn't allowed to use full/new.txt.
This program isn't allowed to use closed.txt.
loop couldn't be read: Too many levels of symbolic links.

["closed.txt", "hard.txt", "hard2.txt", "loop", "made.txt", "nowhere", "script.sh", "to_missing.txt", "unusual", "unusual.flowt"]
["free", "full", "odd", "to_folder"]
["fine"]
ODD
There is already a file at nowhere.
There is already a file at loop.
to_folder is a folder, not a file.
"#;
    assert_eq!(text(&output.stdout), expected.replace("ODD", odd));
    let read = |name: &str| fs::read_to_string(folder.join(name)).unwrap();
    // Both names are still the same file.
    assert_eq!(read("hard2.txt"), "new");
    assert_eq!(fs::metadata(folder.join("hard.txt")).unwrap().nlink(), 2);
    assert_eq!(read("made.txt"), "new");
    assert_eq!(read("closed.txt"), "old");
    assert_eq!(read("full/old.txt"), "all");
    let copy = fs::metadata(folder.join("copy.sh")).unwrap().permissions();
    assert_eq!(copy.mode() & 0o777, 0o755);
}

/// What is under every program is built once and kept. Nothing goes wrong if
/// that is damaged, or if there is no place for it.
#[test]
fn the_runtime_is_built_once() {
    let folder = folder("runtime_once");
    let kept = folder.join("kept");
    fs::write(folder.join("hello.flowt"), "print \"Hello\"\n").unwrap();
    let start = |cache: &Path| {
        Command::new(flowt_tests::flowt())
            .args(["run", "hello.flowt"])
            .env("FLOWT_CACHE", cache)
            .env_remove("FLOWT_BUILT_RUNTIMES")
            .current_dir(&folder)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
    };
    let finish = |child: std::process::Child| {
        let output = child.wait_with_output().unwrap();
        assert_eq!(text(&output.stderr), "");
        assert_eq!(text(&output.stdout), "Hello\n");
    };
    let files = || {
        let entries = fs::read_dir(&kept).unwrap();
        let mut paths: Vec<PathBuf> = entries.map(|entry| entry.unwrap().path()).collect();
        paths.sort();
        paths
    };
    // Three at the same moment, and nothing half done stays.
    for child in [start(&kept), start(&kept), start(&kept)] {
        finish(child);
    }
    // One part is in C, and one is in Flowt.
    let first = files();
    assert_eq!(first.len(), 2, "{first:?}");
    let times = || {
        let time = |path: &PathBuf| fs::metadata(path).unwrap().modified().unwrap();
        first.iter().map(time).collect::<Vec<_>>()
    };
    let written = times();
    finish(start(&kept));
    assert_eq!(files(), first);
    assert_eq!(times(), written, "it was built again");
    // What clang can't use goes, and the next program makes a new one.
    for path in &first {
        fs::write(path, "not a runtime").unwrap();
        finish(start(&kept));
        assert_eq!(files().len(), 0);
        finish(start(&kept));
        assert_eq!(files(), first);
    }
    // A file can't be a folder.
    finish(start(&folder.join("hello.flowt")));
}

/// Whoever ends `flowt run` ends the program, and nothing stays behind.
#[cfg(unix)]
#[test]
fn ending_flowt_run_ends_the_program() {
    let folder = folder("ending");
    let temporary = folder.join("temporary");
    fs::create_dir_all(&temporary).unwrap();
    let source = "use time\n\nprint \"ready\"\nwhile true\n    pause_seconds 0.05\n    save_mark\n\nto save_mark\n    print \"on\"\n";
    fs::write(folder.join("daemon.flowt"), source).unwrap();
    let mut child = Command::new(flowt_tests::flowt())
        .args(["run", "daemon.flowt"])
        .env("TMPDIR", &temporary)
        .current_dir(&folder)
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut shown = std::io::BufReader::new(child.stdout.take().unwrap());
    let mut line = String::new();
    std::io::BufRead::read_line(&mut shown, &mut line).unwrap();
    // The program has cleaned up already, while it runs.
    assert_eq!(fs::read_dir(&temporary).unwrap().count(), 0);
    child.kill().unwrap();
    child.wait().unwrap();
    // Its output ends, so nobody is there any more who could write.
    let mut rest = String::new();
    std::io::Read::read_to_string(&mut shown, &mut rest).unwrap();
}

/// It deletes nothing that isn't its own, whatever the environment says.
#[cfg(unix)]
#[test]
fn a_built_program_never_deletes_itself() {
    let folder = folder("staying").join("flowt-1");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("hello.flowt"), "print \"Hello\"\n").unwrap();
    let built = flowt(&["build", "hello.flowt"], &folder);
    assert_eq!(text(&built.stderr), "");
    let own = folder.display().to_string();
    for wrong in ["/", "", "/tmp", "flowt-1", &own] {
        let output = Command::new(folder.join("hello"))
            .env("FLOWT_RUN_FOLDER", wrong)
            .output()
            .unwrap();
        assert_eq!(text(&output.stdout), "Hello\n");
        assert!(folder.join("hello").exists(), "{wrong}");
    }
}

/// Some editors start a file with a mark that nobody sees. No command stumbles
/// over it, and the official format doesn't have it.
#[test]
fn a_byte_order_mark_is_fine_everywhere() {
    let folder = folder("mark");
    let path = folder.join("mark.flowt");
    for command in ["check", "outline", "fix", "fmt"] {
        fs::write(&path, "\u{feff}# About.\n\nx = 1\nprint x\n").unwrap();
        let output = flowt(&[command, path.to_str().unwrap()], &folder);
        let errors = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{command}: {errors}");
    }
    let page = fs::read_to_string(&path).unwrap();
    assert_eq!(page, "# About.\n\nx = 1\nprint x\n");
}

#[test]
fn a_file_that_is_no_text_is_named() {
    let folder = folder("no_text");
    let path = folder.join("picture.flowt");
    fs::write(&path, b"print \"\xff\"\n").unwrap();
    for command in ["outline", "fix", "fmt"] {
        let output = flowt(&[command, path.to_str().unwrap()], &folder);
        let errors = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success());
        assert_eq!(
            errors.trim(),
            format!("What is in {} isn't UTF-8 text.", path.display())
        );
    }
}

/// A pipe with a name is no file: whoever reads it waits for somebody to write.
#[cfg(unix)]
#[test]
fn a_named_pipe_is_no_file() {
    let folder = folder("pipe");
    let made = Command::new("mkfifo")
        .arg(folder.join("pipe"))
        .status()
        .unwrap();
    assert!(made.success());
    let source = "use files\n\nprint is_file at \"pipe\"\nprint is_folder at \"pipe\"\nprint is_file at \"a.flowt\"\n";
    fs::write(folder.join("a.flowt"), source).unwrap();
    let output = flowt(&["run", "a.flowt"], &folder);
    assert_eq!(text(&output.stdout), "false\nfalse\ntrue\n");
}

/// `flowt run` says where the code of a program is. A program that this one
/// starts has a folder of its own.
#[test]
fn a_program_that_another_one_starts_knows_its_own_folder() {
    let folder = folder("started");
    fs::create_dir_all(folder.join("other")).unwrap();
    let inner = "use files\n\nprint program_folder\n";
    fs::write(folder.join("other/inner.flowt"), inner).unwrap();
    let built = flowt(&["build", "inner.flowt"], &folder.join("other"));
    assert_eq!(text(&built.stderr), "");
    let outer = "use files\n\nforeign\n    to run_command of words: Text returns Int32 as system\n\nunsafe\n    status = run_command of \"other/inner\"\nprint program_folder\n";
    fs::write(folder.join("outer.flowt"), outer).unwrap();
    let output = flowt(&["run", "outer.flowt"], &folder);
    let folder = folder.canonicalize().unwrap();
    let expected = format!("{}/other\n{}\n", folder.display(), folder.display());
    assert_eq!(text(&output.stdout), expected);
}

/// The library and the runtime are beside the compiler. If somebody moves only
/// the program, it says what is missing.
#[test]
fn a_compiler_without_its_library_says_so() {
    let folder = folder("alone");
    // Another test may start a program at the same moment. With "cp" that one can't
    // keep the new file open, which would keep it from starting.
    let copied = Command::new("cp")
        .arg(flowt_tests::flowt())
        .arg(folder.join("flowt"))
        .status()
        .unwrap();
    assert!(copied.success());
    fs::write(folder.join("a.flowt"), "print 1\n").unwrap();
    let output = Command::new(folder.join("flowt"))
        .args(["check", "a.flowt"])
        .env_remove("FLOWT_LIBRARY")
        .current_dir(&folder)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let errors = text(&output.stderr);
    assert!(errors.starts_with("Flowt needs its folders"), "{errors}");
}
