//! Feeds damaged programs to the compiler. Whatever it is given, it must
//! answer with a program or with errors that can be shown, and never crash.

use std::fs;
use std::path::Path;
use std::process::Command;

use flowt_tests::root;

struct Random(u64);

impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % limit.max(1) as u64) as usize
    }
}

const PARTS: &[&str] = &[
    "if ",
    "else",
    "else if ",
    "for ",
    "in ",
    "while ",
    "print ",
    "break",
    "continue",
    "is ",
    "is not ",
    "not ",
    "and ",
    "or ",
    "copy of ",
    "count of ",
    "add ",
    "give ",
    "thing ",
    "to ",
    "public ",
    "return ",
    "returns Int",
    "changing ",
    "of ",
    "by ",
    "with ",
    "with 2 decimals",
    "area of ",
    "true",
    "False",
    "x",
    "n",
    "label",
    "Text",
    "List of ",
    ": List of Int",
    "Int8",
    "UInt64 of ",
    "Float32 of ",
    "Reading(",
    "temp: ",
    ".temp",
    "[0]",
    "[]",
    "[-1]",
    "sum of ",
    "largest of ",
    "root of ",
    " to changing ",
    ": Int",
    ": Float",
    " = ",
    "==",
    "(",
    ")",
    "[",
    "]",
    "{",
    "}",
    "{{",
    "\"",
    "\\",
    "\\n",
    "#",
    ",",
    ".",
    ";",
    "\n",
    "\n    ",
    "\n        ",
    "    ",
    " ",
    "\t",
    "\r\n",
    "\r",
    "-",
    "+",
    "*",
    "/",
    "//",
    "%",
    "<",
    ">=",
    "0",
    "1",
    "007",
    "9223372036854775808",
    "1.5e999",
    "1e",
    "é",
    "日",
    "🐄",
    "\u{0}",
    "\u{feff}",
    "_",
];

fn programs() -> Vec<String> {
    let tests = root().join("tests");
    let mut programs = Vec::new();
    for folder in ["run", "reject", "stop", "spec"] {
        for entry in fs::read_dir(tests.join(folder)).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|end| end == "flowt")
                && let Ok(text) = fs::read_to_string(&path)
            {
                programs.push(text);
            }
        }
    }
    programs.sort();
    programs
}

fn position(text: &str, random: &mut Random) -> usize {
    let mut at = random.below(text.len() + 1);
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

fn damage(text: &mut String, other: &str, random: &mut Random) {
    let at = position(text, random);
    match random.below(4) {
        0 => text.insert_str(at, PARTS[random.below(PARTS.len())]),
        1 => {
            let length = text[at..]
                .chars()
                .take(random.below(12))
                .map(char::len_utf8)
                .sum::<usize>();
            text.replace_range(at..at + length, "");
        }
        2 => {
            let lines: Vec<&str> = other.lines().collect();
            let line = lines[random.below(lines.len())];
            text.insert_str(at, line);
        }
        _ => text.truncate(at),
    }
}

/// `FLOWT_MANGLED` sets how many programs it tries.
#[test]
fn damaged_programs_never_stop_the_compiler() {
    let tries: usize = std::env::var("FLOWT_MANGLED").map_or(12_000, |n| n.parse().unwrap());
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("mangled");
    fs::create_dir_all(&folder).unwrap();
    let programs = programs();
    let mut random = Random(0x2545_f491_4f6c_dd1d);
    let mut damaged = Vec::new();
    for _ in 0..tries {
        let mut text = programs[random.below(programs.len())].clone();
        for _ in 0..=random.below(4) {
            let other = &programs[random.below(programs.len())];
            damage(&mut text, other, &mut random);
        }
        damaged.push(text);
    }
    flowt_tests::each(&damaged, |at, text| {
        let path = folder.join(format!("{at}.flowt"));
        fs::write(&path, text).unwrap();
        // Half of them are shown as JSON.
        let is_json = at % 2 == 0;
        let mut command = Command::new(flowt_tests::flowt());
        command.arg("check").arg(&path);
        if is_json {
            command.arg("--json");
        }
        let output = command.output().unwrap();
        let errors = String::from_utf8_lossy(&output.stderr);
        let is_fine = match output.status.code() {
            Some(0) => errors.is_empty(),
            Some(1) => errors.starts_with(if is_json { "{\"code\":\"E" } else { "E" }),
            _ => false,
        };
        assert!(is_fine, "the compiler stopped with\n{errors}\non:\n{text}");
        let _ = fs::remove_file(path);
    });
}
