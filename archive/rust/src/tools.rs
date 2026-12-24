//! The commands that don't build anything: `flowt fmt`, `flowt fix`, `flowt
//! outline` and `flowt skills`.

use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use flowt::diagnostic::Format;
use flowt::fix;
use flowt::format::{self, Failure};
use flowt::source::{FileId, SourceFile, Sources};

use crate::wrong;

/// Formats files, and every Flowt file in folders.
pub fn format(paths: &[String], only_checks: bool, how: Format) -> ExitCode {
    if paths == ["-"] {
        let mut text = String::new();
        if let Err(error) = io::stdin().read_to_string(&mut text) {
            return wrong(&format!("The input couldn't be read: {error}."));
        }
        return match work(format::format, "input", text, how) {
            Some(new) => print(&new),
            None => ExitCode::from(1),
        };
    }
    let mut files = Vec::new();
    for path in paths {
        if let Err(message) = find(Path::new(path), true, &mut files) {
            return wrong(&message);
        }
    }
    let mut code = ExitCode::SUCCESS;
    for path in files {
        let shown = path.display().to_string();
        let old = match read(&shown) {
            Ok(old) => old,
            Err(wrong) => {
                code = wrong;
                continue;
            }
        };
        let Some(new) = work(format::format, &shown, without_mark(&old).into(), how) else {
            code = ExitCode::from(1);
            continue;
        };
        if new == old {
            continue;
        }
        if only_checks {
            code = wrong(&format!("{shown} isn't in the official format."));
        } else if let Err(error) = fs::write(&path, new) {
            code = wrong(&format!("{shown} couldn't be written: {error}."));
        }
    }
    code
}

fn read(path: &str) -> Result<String, ExitCode> {
    fs::read_to_string(path).map_err(|error| {
        wrong(&match error.kind() {
            io::ErrorKind::NotFound => format!("There is no file called {path}."),
            io::ErrorKind::InvalidData => format!("What is in {path} isn't UTF-8 text."),
            _ => format!("{path} couldn't be read: {error}."),
        })
    })
}

/// Some editors start a file with a mark that nobody sees.
fn without_mark(text: &str) -> &str {
    text.strip_prefix('\u{feff}').unwrap_or(text)
}

/// Writes what the errors say exactly, and shows the lines that changed and
/// what is left.
pub fn fix(path: &str, how: Format) -> ExitCode {
    let text = match read(path) {
        Ok(text) => text,
        Err(code) => return code,
    };
    let fixed = fix::fix(path, without_mark(&text));
    if fixed.text != text
        && let Err(error) = fs::write(path, &fixed.text)
    {
        return wrong(&format!("{path} couldn't be written: {error}."));
    }
    let lines: Vec<&str> = fixed.text.lines().collect();
    let mut shown = String::new();
    for line in &fixed.lines {
        shown += &format!("Line {line}: {}\n", lines[line - 1].trim());
    }
    if shown.is_empty() && fixed.left.is_empty() {
        shown = match fixed.text == text {
            true => "Nothing to fix.\n".into(),
            false => "Formatted. There was nothing else to fix.\n".into(),
        };
    }
    let _ = print(&shown);
    for mistake in &fixed.left {
        eprint!("{}", how.render(mistake, &fixed.sources));
    }
    ExitCode::from(u8::from(!fixed.left.is_empty()))
}

/// The skills for agents, each with its files. They are part of the compiler, so
/// they always fit the version that is installed.
const SKILLS: [(&str, &[(&str, &str)]); 2] = [
    (
        "flowt",
        &[
            ("SKILL.md", include_str!("../../../skills/flowt/SKILL.md")),
            ("guide.md", include_str!("../../../skills/flowt/guide.md")),
            ("library.md", include_str!("../../../skills/flowt/library.md")),
        ],
    ),
    (
        "flowt-explain",
        &[("SKILL.md", include_str!("../../../skills/flowt-explain/SKILL.md"))],
    ),
];

/// Puts the skills where agents look for them: Claude Code in `.claude/skills`,
/// and Codex, Cursor and others in `.agents/skills`. That is in the home folder,
/// for all projects, or in the folder of one project.
pub fn skills(folder: Option<&str>) -> ExitCode {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let Some(base) = folder.map(PathBuf::from).or(home) else {
        return wrong("There is no home folder. Say where: flowt skills <folder>.");
    };
    if !base.is_dir() {
        return wrong(&format!("There is no folder called {}.", base.display()));
    }
    for agent in [".claude", ".agents"] {
        for (name, files) in SKILLS {
            let place = base.join(agent).join("skills").join(name);
            // Someone else's skill can have the same name.
            let old = fs::read_to_string(place.join("SKILL.md")).unwrap_or_default();
            if !old.is_empty() && !old.contains("Flowt") {
                return wrong(&format!(
                    "{} is something else, so it stays as it is.",
                    place.display()
                ));
            }
            let write = || -> io::Result<()> {
                fs::create_dir_all(&place)?;
                files
                    .iter()
                    .try_for_each(|(file, text)| fs::write(place.join(file), text))
            };
            if let Err(error) = write() {
                return wrong(&format!(
                    "{} couldn't be written: {error}.",
                    place.display()
                ));
            }
            println!("{}", place.display());
        }
    }
    println!(
        "Your agents can write Flowt now. Start a new session, and ask for a program in Flowt."
    );
    ExitCode::SUCCESS
}

pub fn outline(path: &str, how: Format) -> ExitCode {
    let text = match read(path) {
        Ok(text) => text,
        Err(code) => return code,
    };
    match work(format::outline, path, without_mark(&text).into(), how) {
        Some(outline) => print(&outline),
        None => ExitCode::from(1),
    }
}

/// Writes to the output, where nobody may be reading any more.
fn print(text: &str) -> ExitCode {
    let _ = io::stdout().write_all(text.as_bytes());
    ExitCode::SUCCESS
}

/// Every Flowt file in a folder and in the ones inside it, in order.
pub fn find(path: &Path, is_named: bool, files: &mut Vec<PathBuf>) -> Result<(), String> {
    let shown = path.display();
    if path.is_dir() {
        let entries = fs::read_dir(path)
            .and_then(|entries| entries.collect::<io::Result<Vec<_>>>())
            .map_err(|error| format!("{shown} couldn't be read: {error}."))?;
        let mut paths: Vec<PathBuf> = entries.iter().map(fs::DirEntry::path).collect();
        paths.sort();
        for path in paths {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            // Version control and the like, and links that could go in circles.
            if !name.starts_with('.') && !path.is_symlink() {
                find(&path, false, files)?;
            }
        }
        return Ok(());
    }
    if path.extension().is_some_and(|end| end == "flowt") {
        if !path.exists() {
            return Err(format!("There is no file called {shown}."));
        }
        files.push(path.to_path_buf());
    } else if is_named {
        return Err(match path.exists() {
            true => format!("{shown} doesn't end in .flowt."),
            false => format!("There is no file or folder called {shown}."),
        });
    }
    Ok(())
}

/// Does something with the text of a file, and shows the mistakes if that
/// isn't possible.
fn work(
    what: fn(FileId, &SourceFile) -> Result<String, Failure>,
    path: &str,
    text: String,
    how: Format,
) -> Option<String> {
    let mut sources = Sources::default();
    let file = sources.add(SourceFile::new(path.into(), text));
    match what(file, sources.file(file)) {
        Ok(new) => Some(new),
        Err(Failure::Mistakes(mistakes)) => {
            for mistake in &mistakes {
                eprint!("{}", how.render(mistake, &sources));
            }
            None
        }
        Err(Failure::Changed) => {
            let _ = wrong(&format!(
                "{path} can't be formatted without changing what it means. That is a bug in Flowt, not in your code. The file stays as it was."
            ));
            None
        }
    }
}
