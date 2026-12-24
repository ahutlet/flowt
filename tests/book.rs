//! The book: every example in it has no mistakes and is formatted, and prints
//! what the page says. The skills have the same guide as the repository.

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

fn find(folder: &Path, found: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            find(&path, found);
        } else if path.extension().is_some_and(|end| end == "md") {
            found.push(path);
        }
    }
}

/// Each example with what it has to print, if the page says so. That comes in
/// the next block, unless there is a heading or another example before it.
fn examples(page: &str) -> Vec<(String, Option<String>)> {
    let mut found: Vec<(String, Option<String>)> = Vec::new();
    let mut lines = page.lines();
    let mut waits = false;
    while let Some(line) = lines.next() {
        if line.starts_with('#') {
            waits = false;
        }
        let Some(kind) = line.strip_prefix("```") else {
            continue;
        };
        let block = lines.by_ref().take_while(|line| *line != "```");
        let block: String = block.map(|line| format!("{line}\n")).collect();
        match kind {
            "flowt" => found.push((block, None)),
            "text" if waits => found.last_mut().unwrap().1 = Some(block),
            _ => {}
        }
        waits = kind == "flowt";
    }
    found
}

#[test]
fn every_example_in_the_book_works() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("book");
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).unwrap();
    let mut pages = Vec::new();
    find(&root().join("book/src"), &mut pages);
    pages.push(root().join("docs/start.md"));
    pages.sort();
    let (mut count, mut printed) = (0, 0);
    let mut wrong = String::new();
    for page in pages {
        let text = fs::read_to_string(&page).unwrap();
        for (source, expected) in examples(&text) {
            count += 1;
            let name = format!("example{count}.flowt");
            fs::write(folder.join(&name), &source).unwrap();
            let flowt = |arguments: &[&str]| {
                Command::new(common::flowt())
                    .args(arguments)
                    .arg(&name)
                    .env("FLOWT_BUILT_RUNTIMES", &folder)
                    .current_dir(&folder)
                    .output()
                    .unwrap()
            };
            let mut outputs = vec![flowt(&["check"]), flowt(&["fmt", "--check"])];
            if let Some(expected) = expected {
                printed += 1;
                let output = flowt(&["run"]);
                let shown = String::from_utf8_lossy(&output.stdout).into_owned();
                if shown != expected {
                    wrong += &format!("{}:\n{source}prints\n{shown}\n", page.display());
                }
                outputs.push(output);
            }
            for output in outputs {
                let errors = String::from_utf8_lossy(&output.stderr);
                // A part of a program, such as one line of a larger file.
                let is_part = source.lines().count() < 3 && errors.contains("There is no");
                if !output.status.success() && !is_part {
                    wrong += &format!("{}:\n{errors}\n", page.display());
                }
            }
        }
    }
    assert!(wrong.is_empty(), "\n{wrong}");
    assert!(
        count > 30 && printed > 20,
        "{count} examples, {printed} print"
    );
}

#[test]
fn the_skill_has_the_same_guide() {
    let read = |path: &str| fs::read_to_string(root().join(path)).unwrap();
    for page in ["guide.md", "library.md"] {
        assert_eq!(
            read(&format!("skills/flowt/{page}")),
            read(&format!("docs/{page}")),
            "run: cp docs/{page} skills/flowt/{page}"
        );
    }
}
