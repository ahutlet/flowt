//! JSON that comes from anywhere: right, cut off, and damaged. The program that
//! reads it runs with checked memory.

mod common;

use std::fs;
use std::path::Path;
use std::process::Command;

struct Random(u64);

impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % limit as u64) as usize
    }

    fn pick<'a>(&mut self, from: &[&'a str]) -> &'a str {
        from[self.below(from.len())]
    }
}

/// Any right JSON value, some of which fit what the program expects.
fn value(random: &mut Random, depth: usize) -> String {
    match random.below(if depth < 4 { 8 } else { 5 }) {
        0 => random
            .pick(&["0", "-0", "7", "255", "256", "-1", "99999999999999999999"])
            .into(),
        1 => random.pick(&["1.5", "-2e3", "0.1E-2", "1e+2"]).into(),
        2 => random.pick(&["true", "false", "null"]).into(),
        3 | 4 => random
            .pick(&[
                r#""""#,
                r#""é🐔""#,
                r#""a\"\\\/\b\f\n\r\t""#,
                r#""\u00e9\ud83d\udc14\ud83d""#,
                r#""Free""#,
            ])
            .into(),
        5 => {
            let items: Vec<String> = (0..random.below(4))
                .map(|_| value(random, depth + 1))
                .collect();
            format!("[{}]", items.join(random.pick(&[",", " , "])))
        }
        _ => {
            const NAMES: [&str; 11] = [
                "name", "count", "inner", "kinds", "many", "pay", "Cash", "amount", "a", "B", "",
            ];
            let fields: Vec<String> = (0..random.below(6))
                .map(|_| format!("\"{}\": {}", random.pick(&NAMES), value(random, depth + 1)))
                .collect();
            format!("{{{}}}", fields.join(","))
        }
    }
}

fn damaged(text: &str, random: &mut Random) -> String {
    const PIECES: [&str; 20] = [
        "\"", "{", "}", "[", "]", ",", ":", "\\", "\\u12", "\\ud83d", "0", "-", ".", "e", "null",
        "t", " ", "\u{1}", "🐔", "//",
    ];
    let mut letters: Vec<char> = text.chars().collect();
    for _ in 0..=random.below(3) {
        let at = random.below(letters.len() + 1);
        if random.below(2) == 0 && at < letters.len() {
            letters.remove(at);
        } else {
            letters.splice(at..at, random.pick(&PIECES).chars());
        }
    }
    letters.into_iter().collect()
}

#[test]
fn json_from_anywhere_is_read_or_refused() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("json");
    fs::create_dir_all(&folder).unwrap();
    let mut random = Random(0x9E37_79B9_7F4A_7C15);
    let mut lines = Vec::new();
    let mut expected = Vec::new();
    for _ in 0..4000 {
        let right = value(&mut random, 0);
        // A list that ends early is never right, wherever that is.
        let list = format!("[{right}]");
        let ends: Vec<usize> = list.char_indices().map(|(at, _)| at).skip(1).collect();
        let cut = list[..ends[random.below(ends.len())]].to_string();
        lines.extend([damaged(&right, &mut random), cut, right]);
        expected.extend([None, Some("false"), Some("true")]);
    }
    let page = folder.join("lines.txt");
    fs::write(&page, lines.join("\n") + "\n").unwrap();
    let built = Command::new(common::flowt())
        .arg("build")
        .arg(root.join("tests/json/check.flowt"))
        .env("FLOWT_SANITIZE", "1")
        .current_dir(&folder)
        .output()
        .unwrap();
    let errors = String::from_utf8_lossy(&built.stderr);
    assert!(built.status.success(), "{errors}");
    let output = Command::new(folder.join("check"))
        .arg(&page)
        .output()
        .unwrap();
    let errors = String::from_utf8_lossy(&output.stderr);
    let shown = String::from_utf8_lossy(&output.stdout);
    let shown: Vec<&str> = shown.lines().collect();
    assert_eq!(
        errors,
        "",
        "after {}",
        lines[shown.len().min(lines.len() - 1)]
    );
    assert_eq!(shown.len(), lines.len());
    for ((line, shown), expected) in lines.iter().zip(shown).zip(expected) {
        assert!(
            expected.is_none_or(|expected| expected == shown),
            "{shown}: {line}"
        );
    }
}
