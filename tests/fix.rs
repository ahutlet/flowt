//! `flowt fix` on every program that runs: without its `copy of`, `give` and
//! `use`, it gets back what it needs and prints the same. Only copies of what
//! isn't a text are left to whoever wrote it.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

/// The program without what an agent forgets most often.
fn damaged(text: &str) -> String {
    let mut new = String::new();
    for line in text.lines() {
        let part = line.strip_prefix("use ");
        let is_library = part.is_some_and(|part| part.chars().all(char::is_alphabetic));
        if !is_library {
            new += &line.replace("copy of ", "").replace("give ", "");
            new.push('\n');
        }
    }
    new
}

/// Whether it works again, or why it doesn't. It may not work if all that is
/// missing are copies that aren't texts.
fn repair(path: &Path, text: &str, folder: &Path) -> Result<bool, String> {
    let name = path.file_name().unwrap();
    let copy = folder.join(name);
    fs::write(&copy, text).unwrap();
    let flowt = |command: &str| {
        Command::new(env!("CARGO_BIN_EXE_flowt"))
            .arg(command)
            .arg(name)
            .env("FLOWT_BUILT_RUNTIMES", folder)
            .env("FLOWT_RANDOM_SEED", "1")
            .current_dir(folder)
            .output()
            .unwrap()
    };
    let fixed = flowt("fix");
    if !fixed.status.success() {
        let errors = String::from_utf8_lossy(&fixed.stderr).into_owned();
        let mut codes = errors.lines().filter(|line| line.contains(".flowt line "));
        let is_copy =
            |line: &str| ["E0301", "E0302", "E0303", "E0304", "E0305"].contains(&&line[..5]);
        return match codes.all(is_copy) && !errors.contains("doesn't copy text") {
            true => Ok(false),
            false => Err(errors),
        };
    }
    let expected = fs::read(path.with_extension("out")).unwrap();
    let output = flowt("run");
    if output.stdout != expected {
        let new = fs::read_to_string(&copy).unwrap();
        let errors = String::from_utf8_lossy(&output.stderr);
        return Err(format!("it prints something else\n{errors}\n{new}"));
    }
    Ok(true)
}

#[test]
fn fix_repairs_what_agents_forget() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("repaired");
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).unwrap();
    let mut programs: Vec<(PathBuf, String)> = Vec::new();
    for entry in fs::read_dir(root().join("tests/run")).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|end| end != "flowt") {
            continue;
        }
        let text = fs::read_to_string(&path).unwrap();
        // Those that need something beside them, and one that takes long.
        let is_alone = ![
            "foreign \"",
            "use \"",
            "files",
            "input",
            "deep_chain",
            "barn",
        ]
        .iter()
        .any(|word| text.contains(word));
        let new = damaged(&text);
        if is_alone && new != text {
            programs.push((path, new));
        }
    }
    assert!(programs.len() > 40, "only {} programs", programs.len());
    let next = AtomicUsize::new(0);
    let wrong = Mutex::new(String::new());
    let repaired = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..std::thread::available_parallelism().map_or(4, usize::from) {
            scope.spawn(|| {
                while let Some((path, text)) = programs.get(next.fetch_add(1, Ordering::Relaxed)) {
                    match repair(path, text, &folder) {
                        Ok(works) => {
                            repaired.fetch_add(usize::from(works), Ordering::Relaxed);
                        }
                        Err(why) => {
                            *wrong.lock().unwrap() += &format!("{}: {why}\n", path.display());
                        }
                    }
                }
            });
        }
    });
    let wrong = wrong.into_inner().unwrap();
    assert!(wrong.is_empty(), "\n{wrong}");
    let repaired = repaired.into_inner();
    eprintln!("{repaired} of {} work again", programs.len());
    assert!(repaired > programs.len() / 2, "only {repaired} work again");
}

/// Programs in `tests/fix`, each with what `flowt fix` makes of it.
#[test]
fn fix_writes_what_is_meant() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("written");
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).unwrap();
    let mut wrong = String::new();
    for entry in fs::read_dir(root().join("tests/fix")).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|end| end != "flowt") {
            continue;
        }
        let name = path.file_name().unwrap();
        let copy = folder.join(name);
        fs::copy(&path, &copy).unwrap();
        let fixed = Command::new(env!("CARGO_BIN_EXE_flowt"))
            .arg("fix")
            .arg(name)
            .current_dir(&folder)
            .output()
            .unwrap();
        let new = fs::read_to_string(&copy).unwrap();
        let expected = fs::read_to_string(path.with_extension("fixed")).unwrap();
        if new != expected || !fixed.status.success() {
            let errors = String::from_utf8_lossy(&fixed.stderr);
            wrong += &format!("== {}\n{new}\n{errors}\n", path.display());
        }
    }
    assert!(wrong.is_empty(), "{wrong}");
}
