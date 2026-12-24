//! `flowt fmt` and `flowt outline`.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use flowt_tests::root;

/// Every Flowt file in this folder and the ones inside it.
fn find(folder: &Path, found: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            find(&path, found);
        } else if path.extension().is_some_and(|end| end == "flowt") {
            found.push(path);
        }
    }
}

/// The formatted text, or nothing if the lexer finds mistakes in it.
fn formatted(name: &str, text: &str) -> Option<String> {
    let mut child = Command::new(flowt_tests::flowt())
        .args(["fmt", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(text.as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    let errors = String::from_utf8_lossy(&output.stderr);
    match output.status.code() {
        Some(0) => Some(String::from_utf8(output.stdout).unwrap()),
        Some(1) if errors.starts_with('E') => None,
        _ => panic!("{name}: {errors}\n{text}"),
    }
}

fn check(before: &str, after: &str) {
    let new = formatted("test.flowt", before).expect("it has no mistakes");
    assert!(new == after, "expected:\n{after}\nactual:\n{new}");
    let again = formatted("test.flowt", &new).unwrap();
    assert!(again == new, "first:\n{new}\nsecond:\n{again}");
}

#[test]
fn spaces_are_even() {
    check(
        "a=1+2*3\nb = [ 1,2 , 3 ]\nc=b [ 0 ]\nprint( a )\nd   =  -a - -1\nm = [\"a\" :1]\nprint m[ \"a\" ]otherwise 0\n",
        "a = 1 + 2 * 3\nb = [1, 2, 3]\nc = b [0]\nprint (a)\nd = -a - -1\nm = [\"a\": 1]\nprint m[\"a\"] otherwise 0\n",
    );
    check(
        "thing Hen\n    name:Text\n    eggs :List of ( Int or nothing )\nx=Hen( name:\"a\",eggs:[] )\nprint x . name\n",
        "thing Hen\n    name: Text\n    eggs: List of (Int or nothing)\n\nx = Hen(name: \"a\", eggs: [])\nprint x.name\n",
    );
}

/// The columns of a table line up on the right. Other lists stay as they are.
#[test]
fn tables_line_up() {
    check(
        "places = [\n    0, 5, -10,\n  \n    # Far.\n    -20, 1000, 3, # x\n        7, 8\n]\n",
        "places = [\n      0,    5, -10,\n    # Far.\n    -20, 1000,   3,  # x\n      7,    8\n]\n",
    );
    check(
        "if a\n    b = f([\n        1.5, 2,\n            10.25, 3,\n    ])\n",
        "if a\n    b = f([\n          1.5, 2,\n        10.25, 3,\n    ])\n",
    );
    for same in [
        "a = [\n    1, 2, 3,\n    4,\n    5, 6,\n]\n",
        "a = [\n    1,\n    200,\n]\n",
        "a = [\n    1, b,\n    200, 3,\n]\n",
        "a = [1, 2,\n    300, 4,\n]\n",
        "a = [\n    1, 2, 3,\n]\n",
    ] {
        check(same, same);
    }
    // One line that starts too far in.
    check("a = [\n          1, 2,\n]\n", "a = [\n    1, 2,\n]\n");
}

/// It isn't right either way, but it may not turn into another mistake.
#[test]
fn a_dot_before_a_number_stays_apart() {
    for line in [
        "a = b(c:. 2.0)\n",
        "a = b(c:. 2)\n",
        "a = 1.0 ./ 3\n",
        "a = 1 ./ 3\n",
    ] {
        check(line, line);
    }
}

/// `keep -3` calls a function with a number, and only its header says so.
#[test]
fn a_minus_keeps_its_meaning() {
    check(
        "print keep -3\nprint a-3\nprint a - 3\nprint [-1,-2]\nprint area of -3 by -4\nprint (a)-1\n",
        "print keep -3\nprint a - 3\nprint a - 3\nprint [-1, -2]\nprint area of -3 by -4\nprint (a) - 1\n",
    );
    // Together, "-" and "=" would be a sign of another language.
    check("- = 27\na = (- = 3)\n", "- = 27\na = (- = 3)\n");
}

#[test]
fn symbols_from_other_languages_become_words() {
    check(
        "if a==1 and b!=2\n    print a\n    print b\n",
        "if a is 1 and b is not 2\n    print a\n    print b\n",
    );
}

#[test]
fn comments_stay_where_they_are() {
    check(
        "#one\n\n\n\n#  two\na = 1#three\nb = 2           # four\nif a > b\n    print a\n    # five\nprint b\n  # six\n#!seven\n",
        "# one\n\n#  two\na = 1  # three\nb = 2           # four\nif a > b\n    print a\n    # five\nprint b\n# six\n#!seven\n",
    );
    check(
        "list = [  # what is in it\n    1,#one\n\n    # and\n    2,\n]\n",
        "list = [  # what is in it\n    1,  # one\n    # and\n    2,\n]\n",
    );
}

#[test]
fn a_short_if_goes_on_one_line() {
    check(
        "if a > b\n    print a\nprint b\n",
        "if a > b, print a\nprint b\n",
    );
    // Not with an "else", a comment, more actions, a block or an "otherwise".
    for text in [
        "if a > b\n    print a\nelse\n    print b\n",
        "if a > b\n    print a\n\n# why\nelse\n    print b\n",
        "if a > b\n    # why\n    print a\nprint b\n",
        "if a > b\n    print a  # why\nprint b\n",
        "if a > b\n    print a\n    print b\nprint b\n",
        "if a > b\n    for i in 1 to 3\n        print i\nprint b\n",
        "if a > b\n    x = Int from line otherwise 0\nprint b\n",
        "for i in 1 to 3\n    print i\nprint b\n",
    ] {
        check(text, text);
    }
}

#[test]
fn a_mistake_with_a_comma_stays_where_it_is() {
    let text = "if day is 1\n    , print day\n";
    assert_eq!(formatted("comma.flowt", text).as_deref(), Some(text));
}

#[test]
fn a_long_if_gets_a_block() {
    let long = "the_first_name is the_second_name and the_third_name is the_fourth_name";
    check(
        &format!("if {long}, print [1, 2]  # why\nprint b\n"),
        &format!("if {long}  # why\n    print [1, 2]\nprint b\n"),
    );
    // The commas of the list aren't the one that ends the condition.
    check(
        "if word is in [\"the first word\", \"the second word\"], print \"it is one of the two words\"\n",
        "if word is in [\"the first word\", \"the second word\"]\n    print \"it is one of the two words\"\n",
    );
}

#[test]
fn definitions_have_empty_lines_around_them() {
    check(
        "\n\nuse text\nx = 1\n# about a\nto a of n\n\n    return n\n\n\n    # last\n# about b\nto b of n\n    return n\nprint length of \"a\"\n\n\n",
        "use text\nx = 1\n\n# about a\nto a of n\n    return n\n\n    # last\n\n# about b\nto b of n\n    return n\n\nprint length of \"a\"\n",
    );
}

#[test]
fn a_part_that_nothing_needs_goes() {
    check(
        "use files\nuse text\nuse barns\nuse \"a.flowt\"\nuse time  # later\nprint \"{length of \"a\"}\"\n",
        "use text\nuse barns\nuse \"a.flowt\"\nuse time  # later\nprint \"{length of \"a\"}\"\n",
    );
}

#[test]
fn our_own_code_is_formatted() {
    let mut paths = Vec::new();
    for folder in ["examples", "library", "compiler"] {
        find(&root().join(folder), &mut paths);
    }
    assert!(paths.len() > 15, "found only {} files", paths.len());
    for path in paths {
        let name = path.display().to_string();
        let text = fs::read_to_string(&path).unwrap();
        let new = formatted(&name, &text).unwrap();
        assert!(new == text, "{name} needs \"flowt fmt\"");
    }
}

/// Formats a copy of every test program. Formatting it again changes nothing,
/// and the ones that run print the same as before.
#[test]
fn formatting_changes_no_program() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("formatted");
    let _ = fs::remove_dir_all(&folder);
    let mut paths = Vec::new();
    find(&root().join("tests"), &mut paths);
    // One of them uses a file from here.
    find(&root().join("library"), &mut paths);
    paths.sort();
    // Some of them call these.
    fs::create_dir_all(folder.join("tests/run/parts")).unwrap();
    for name in ["helper.c", "threads.c"] {
        let helper = Path::new("tests/run/parts").join(name);
        fs::copy(root().join(&helper), folder.join(&helper)).unwrap();
    }
    let mut programs = Vec::new();
    for path in &paths {
        let Ok(text) = String::from_utf8(fs::read(path).unwrap()) else {
            continue;
        };
        let name = path.strip_prefix(root()).unwrap();
        let shown = name.display().to_string();
        let Some(new) = formatted(&shown, &text) else {
            continue;
        };
        let again = formatted(&shown, &new).expect("it still has no mistakes");
        assert!(again == new, "{shown}\nfirst:\n{new}\nsecond:\n{again}");
        let copy = folder.join(name);
        fs::create_dir_all(copy.parent().unwrap()).unwrap();
        fs::write(&copy, &new).unwrap();
        let runs = name.parent().is_some_and(|parent| {
            parent == Path::new("tests/run") || parent == Path::new("tests/spec")
        });
        // Those with these lines need more than their file.
        let is_plain = !text.contains("# arguments:")
            && !text.contains("# input:")
            && !text.contains("# folder:")
            && !text.contains("# error:")
            && !text.contains("# ends:");
        if runs && is_plain {
            programs.push((copy, path.with_extension("out")));
        }
    }
    assert!(programs.len() > 100, "found only {}", programs.len());

    let runtimes = folder.join("runtimes");
    fs::create_dir_all(&runtimes).unwrap();
    let next = AtomicUsize::new(0);
    let failures = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..std::thread::available_parallelism().map_or(4, usize::from) {
            scope.spawn(|| {
                while let Some((path, out)) = programs.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let result = Command::new(flowt_tests::flowt())
                        .arg("run")
                        .arg(path)
                        .env("FLOWT_BUILT_RUNTIMES", &runtimes)
                        .output()
                        .unwrap();
                    let expected = fs::read(out).unwrap();
                    if result.stdout != expected || !result.status.success() {
                        let errors = String::from_utf8_lossy(&result.stderr);
                        let failure = format!("{}\n{errors}", path.display());
                        failures.lock().unwrap().push(failure);
                    }
                }
            });
        }
    });
    let failures = failures.into_inner().unwrap();
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

/// Damaged programs can't be changed into something else either.
#[test]
fn damaged_programs_keep_their_meaning() {
    const PIECES: [&str; 20] = [
        " ", "    ", "\n", "\n\n", "\n    ", "#", " # a\n", ",", "(", ")", "[", "]", ":", "-", ".",
        "if ", "else\n", "to ", "==", "a",
    ];
    let mut paths = Vec::new();
    find(&root().join("tests/run"), &mut paths);
    find(&root().join("examples"), &mut paths);
    paths.sort();
    let mut state: u64 = 0x2545_F491_4F6C_DD1D;
    let mut random = |below: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % below as u64) as usize
    };
    let mut damaged = Vec::new();
    for path in paths.iter().cycle().take(4000) {
        let text = fs::read_to_string(path).unwrap();
        let mut letters: Vec<char> = text.chars().collect();
        let start = random(letters.len().max(1));
        letters = letters.into_iter().skip(start).take(300).collect();
        for _ in 0..=random(3) {
            let at = random(letters.len() + 1);
            let piece: Vec<char> = PIECES[random(PIECES.len())].chars().collect();
            letters.splice(at..at, piece);
        }
        let text: String = letters.into_iter().collect();
        damaged.push((path.display().to_string(), text));
    }
    let worked = AtomicUsize::new(0);
    flowt_tests::each(&damaged, |_, (name, text)| {
        if let Some(new) = formatted(name, text) {
            worked.fetch_add(1, Ordering::Relaxed);
            let again = formatted(name, &new).expect("it still has no mistakes");
            assert!(
                again == new,
                "{name}\nbefore:\n{text}\nfirst:\n{new}\nsecond:\n{again}"
            );
        }
    });
    let worked = worked.into_inner();
    assert!(worked > 500, "only {worked} had no mistakes");
}
