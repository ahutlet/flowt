//! Compares the lexer that is written in Flowt with the one in Rust, on every
//! `.flowt` file here, its own code included (SPEC.md section 14, milestone 11).

use std::fmt::Write;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

use flowt::lexer;
use flowt::source::{FileId, SourceFile, Span};
use flowt::token::{Piece, Token, TokenKind};

fn root() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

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

/// Writes tokens the way `compiler/show_tokens.flowt` does.
struct Show<'a> {
    text: &'a str,
    /// The number of letters before each byte.
    letters: Vec<usize>,
    out: String,
}

impl Show<'_> {
    fn place(&self, span: Span) -> String {
        let range = span.range();
        format!("{} {}", self.letters[range.start], self.letters[range.end])
    }

    fn tokens(&mut self, tokens: &[Token], depth: usize) {
        let space = "  ".repeat(depth);
        for token in tokens {
            let written = &self.text[token.span.range()];
            let kind = match &token.kind {
                TokenKind::Word(word) => format!("word {}", word.text()),
                TokenKind::Symbol(symbol) => format!("symbol {}", symbol.text()),
                TokenKind::Name(name) => format!("name {name}"),
                TokenKind::TypeName(name) => format!("type {name}"),
                TokenKind::Whole(_) => format!("whole {written}"),
                TokenKind::Decimal(_) => format!("decimal {written}"),
                TokenKind::Text(_) => "text".into(),
                TokenKind::NewLine => "new line".into(),
                TokenKind::Indent => "indent".into(),
                TokenKind::Outdent => "outdent".into(),
                TokenKind::Rejected => "rejected".into(),
                TokenKind::End => "end".into(),
            };
            let place = self.place(token.span);
            writeln!(self.out, "{space}{place} {kind}").unwrap();
            let TokenKind::Text(pieces) = &token.kind else {
                continue;
            };
            for piece in pieces {
                match piece {
                    Piece::Letters(letters) => {
                        writeln!(self.out, "{space}  letters {letters}").unwrap();
                    }
                    Piece::Insert(tokens) => {
                        writeln!(self.out, "{space}  insert").unwrap();
                        self.tokens(tokens, depth + 2);
                    }
                }
            }
        }
    }
}

fn shown_by_rust(path: &str, text: &str) -> String {
    let file = SourceFile::new(path.into(), text.into());
    let lexed = lexer::lex(FileId(0), &file);
    let mut letters = Vec::new();
    for (at, letter) in text.chars().enumerate() {
        letters.extend(vec![at; letter.len_utf8()]);
    }
    letters.push(text.chars().count());
    let mut show = Show {
        text,
        letters,
        out: format!("== {path}\n"),
    };
    show.tokens(&lexed.tokens, 0);
    for mistake in &lexed.errors {
        let place = show.place(mistake.span);
        writeln!(show.out, "{} {place}", mistake.code).unwrap();
    }
    if lexed.broken_layout {
        show.out += "broken\n";
    }
    show.out
}

/// Every Flowt file here that is text, with its name.
fn files() -> Vec<(String, String)> {
    let mut paths = Vec::new();
    for folder in ["tests", "examples", "library", "compiler", "benchmarks"] {
        find(&root().join(folder), &mut paths);
    }
    paths.sort();
    let mut files = Vec::new();
    for path in &paths {
        // The library function that reads a file refuses what isn't text.
        if let Ok(text) = String::from_utf8(fs::read(path).unwrap()) {
            // Both compilers leave out this mark before they look at a file.
            let text = text.trim_start_matches('\u{feff}').to_string();
            let name = path.strip_prefix(root()).unwrap().to_str().unwrap();
            files.push((name.to_string(), text));
        }
    }
    assert!(files.len() > 300, "found only {} files", files.len());
    files
}

/// The lexer in Flowt, built once.
fn show_tokens() -> &'static Path {
    static PROGRAM: OnceLock<PathBuf> = OnceLock::new();
    PROGRAM.get_or_init(|| {
        let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("lexer");
        fs::create_dir_all(&folder).unwrap();
        let build = Command::new(env!("CARGO_BIN_EXE_flowt"))
            .arg("build")
            .arg(root().join("compiler/show_tokens.flowt"))
            .current_dir(&folder)
            .output()
            .unwrap();
        let errors = String::from_utf8_lossy(&build.stderr);
        assert!(build.status.success(), "{errors}");
        folder.join("show_tokens")
    })
}

/// Runs the lexer in Flowt on these files, which are in `folder`.
fn compare(folder: &Path, files: &[(String, String)]) {
    let shown = Command::new(show_tokens())
        .args(files.iter().map(|(name, _)| name))
        .current_dir(folder)
        .output()
        .unwrap();
    let errors = String::from_utf8_lossy(&shown.stderr);
    assert!(shown.status.success(), "{errors}");
    let shown = String::from_utf8(shown.stdout).unwrap();
    let mut rest = &shown[..];
    for (name, text) in files {
        let expected = shown_by_rust(name, text);
        let Some(after) = rest.strip_prefix(&expected[..]) else {
            let same = rest.lines().zip(expected.lines());
            let line = same.take_while(|(flowt, rust)| flowt == rust).count();
            panic!(
                "{name}, line {line} of its tokens:\nRust:  {:?}\nFlowt: {:?}\n{text}",
                expected.lines().nth(line),
                rest.lines().nth(line)
            );
        };
        rest = after;
    }
    assert!(rest.is_empty(), "Flowt also shows:\n{rest}");
}

#[test]
fn both_lexers_agree() {
    compare(root(), &files());
}

/// The same for programs with a few letters added, taken out or doubled, which
/// have mistakes of every kind.
#[test]
fn both_lexers_agree_on_mistakes() {
    const COUNT: usize = 3000;
    const PIECES: [&str; 33] = [
        "\"",
        "{",
        "}",
        "{{",
        "}}",
        "(",
        ")",
        "[",
        "]",
        ",",
        "\n",
        " ",
        "    ",
        "\t",
        "\\",
        "#",
        "//",
        "+=",
        "!",
        "!=",
        "1e",
        ".5",
        "0x",
        "é",
        "_",
        "🐔",
        "\r\n",
        "“",
        "\"\"\"",
        "\"\"\"\n",
        "\n\"\"\"\n",
        "{a: 1;}",
        ";",
    ];
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("damaged");
    fs::create_dir_all(&folder).unwrap();
    let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut random = |below: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % below as u64) as usize
    };
    let mut damaged = Vec::new();
    let files = files();
    let long = files.iter().filter(|(_, text)| text.contains("\"\"\"\n"));
    let mut long = long.cycle();
    let mut all = files.iter().cycle();
    for number in 0..COUNT {
        // Few files have long texts, which have the most rules.
        let from = if number % 3 == 0 {
            &mut long as &mut dyn Iterator<Item = _>
        } else {
            &mut all
        };
        let (_, text) = from.next().expect("there are files");
        let mut letters: Vec<char> = text.chars().collect();
        // Most of the mistakes stop a line, so a short part has as many.
        let start = random(letters.len().max(1));
        letters = letters.into_iter().skip(start).take(400).collect();
        for _ in 0..=random(6) {
            let at = random(letters.len() + 1);
            let piece: Vec<char> = PIECES[random(PIECES.len())].chars().collect();
            match random(3) {
                0 if at < letters.len() => {
                    letters.remove(at);
                }
                _ => drop(letters.splice(at..at, piece)),
            }
        }
        let text: String = letters.into_iter().collect();
        let name = format!("{number}.flowt");
        fs::write(folder.join(&name), &text).unwrap();
        damaged.push((name, text));
    }
    compare(&folder, &damaged);
}
