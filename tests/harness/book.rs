//! The book: every example in it has no mistakes and is formatted, and prints
//! what the page says. The skills have the same guide as the repository.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use flowt_tests::root;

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
                Command::new(flowt_tests::flowt())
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

/// Every text file of the project, but not what is built or somebody else's.
fn written(folder: &Path, found: &mut Vec<PathBuf>) {
    let kinds = ["md", "flowt", "c", "rs", "sh", "py", "toml", "yml", "json"];
    let left_out = [
        "build",
        "target",
        "private",
        "results",
        "node_modules",
        "sqlite3.c",
    ];
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_str().unwrap();
        if left_out.contains(&name) || (name.starts_with('.') && name != ".github") {
            continue;
        }
        if path.is_dir() {
            written(&path, found);
        } else if path
            .extension()
            .is_some_and(|end| kinds.iter().any(|kind| end == *kind))
        {
            found.push(path);
        }
    }
}

/// What a page or a comment says about a file is of no use once that is gone.
#[test]
fn every_file_that_is_named_exists() {
    let mut files = Vec::new();
    written(root(), &mut files);
    let names: Vec<&str> = (files.iter())
        .map(|file| file.file_name().unwrap().to_str().unwrap())
        .collect();
    let folders = [
        "agents",
        "benchmarks",
        "compiler",
        "docs",
        "editors",
        "examples",
        "library",
        "runtime",
        "skills",
        "src",
        "tests",
        "tools",
    ];
    let mut wrong = String::new();
    let mut count = 0;
    for file in &files {
        // The changelog tells what was, and this file has to name what is wrong.
        if file.ends_with("CHANGELOG.md") || file.ends_with("tests/harness/book.rs") {
            continue;
        }
        // Some programs for the tests have broken letters on purpose.
        let text = fs::read(file).unwrap();
        let text = String::from_utf8_lossy(&text);
        let is_page = file.extension().is_some_and(|end| end == "md");
        for (at, line) in text.lines().enumerate() {
            let line = line.replace("https://github.com/ahutlet/flowt/blob/main/", " ");
            let is_part = |letter: char| letter.is_alphanumeric() || "_-./".contains(letter);
            for word in line.split(|letter| !is_part(letter)) {
                let word = word.trim_end_matches(['.', '-']).trim_start_matches("../");
                // A place on the web.
                if word.starts_with("//") {
                    continue;
                }
                let name = word.rsplit('/').next().unwrap();
                let in_project = word
                    .split_once('/')
                    .is_some_and(|(top, _)| folders.contains(&top));
                let exists = if name.ends_with(".rs") && name.len() > 3 {
                    names.contains(&name)
                } else if is_page && in_project && name.contains('.') {
                    root().join(word).exists() || file.parent().unwrap().join(word).exists()
                } else {
                    continue;
                };
                count += 1;
                if !exists {
                    let file = file.strip_prefix(root()).unwrap().display();
                    wrong += &format!("{file} line {}: {word}\n", at + 1);
                }
            }
        }
    }
    println!("{count} names of files");
    assert!(count > 40, "this finds only {count} names");
    assert!(wrong.is_empty(), "these files don't exist:\n{wrong}");
}

/// These are pages of the book too, where a link such as "examples/chess" leads nowhere.
#[test]
fn what_the_book_takes_over_has_whole_links() {
    for file in ["CHANGELOG.md", "SPEC.md"] {
        let text = fs::read_to_string(root().join(file)).unwrap();
        let allowed = ["https://", "http://", "#", "examples/egg_catcher/"];
        for link in text.split("](").skip(1) {
            let link = link.split(')').next().unwrap();
            assert!(
                allowed.iter().any(|start| link.starts_with(start)),
                "{file} has a link to {link}, which isn't in the book"
            );
        }
    }
}
