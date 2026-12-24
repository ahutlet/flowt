//! `flowt fix`: writes what the errors of a program say to write, for those
//! that say it exactly.
//!
//! Each change is tried on its own. It only stays if its error is gone after
//! it, and if everything that is wrong then is something new to find out, or
//! has an exact fix too.

use crate::diagnostic::{Code, Diagnostic, Edit, Format};
use crate::driver::Compiler;
use crate::format;
use crate::lexer;
use crate::source::{FileId, SourceFile, Sources, Span};
use crate::token::{Piece, Token, TokenKind};

/// A program with more to fix than this needs more than fixes.
const MOST_CHANGES: usize = 500;

pub struct Fixed {
    pub text: String,
    /// The lines that are new or different, by their numbers in the new text.
    pub lines: Vec<usize>,
    /// What is still wrong, and the sources that this is about.
    pub left: Vec<Diagnostic>,
    pub sources: Sources,
}

/// What is wrong with a program.
struct State {
    file: FileId,
    left: Vec<Diagnostic>,
    sources: Sources,
}

impl State {
    fn new(path: &str, text: &str) -> State {
        let mut compiler = Compiler::new(Format::Person);
        let file = SourceFile::new(path.into(), text.into());
        let file = compiler.sources.add(file);
        let left = compiler.check_file(file).err().unwrap_or_default();
        State {
            file,
            left,
            sources: compiler.sources,
        }
    }

    fn count(&self, other: &Diagnostic) -> usize {
        let same = |error: &&Diagnostic| error.code == other.code && error.message == other.message;
        self.left.iter().filter(same).count()
    }

    /// Whether this is what comes of a good change for one of the errors.
    fn follows(&self, before: &State, error: &Diagnostic, edit: &Edit) -> bool {
        // These can uncover other mistakes, but not make new ones.
        let is_harmless = matches!(edit, Edit::Use(_) | Edit::Rename(..));
        // Of several calls inside each other the innermost gets its parentheses
        // first, and then the same error is about the one around it.
        let is_inner = error.code == Code::E0124 && self.count(error) == before.count(error);
        (is_inner || self.count(error) < before.count(error))
            && (is_harmless
                || self.left.iter().all(|new| {
                    self.count(new) <= before.count(new)
                        || !new.edits.is_empty()
                        || stage(new.code) > stage(error.code)
                }))
    }
}

/// The compiler reads a program, works out its types, and then looks at who
/// owns what. Each of these waits until the one before it finds nothing wrong.
fn stage(code: Code) -> u8 {
    let number = code.to_string();
    number.as_bytes()[2]
}

pub fn fix(path: &str, text: &str) -> Fixed {
    let mut new = text.to_string();
    let mut state = State::new(path, &new);
    for _ in 0..MOST_CHANGES {
        let next = state.left.iter().find_map(|error| {
            error.edits.iter().find_map(|edit| {
                let text = changed(&new, edit, state.file)?;
                let next = State::new(path, &text);
                next.follows(&state, error, edit).then_some((text, next))
            })
        });
        let Some(next) = next else { break };
        (new, state) = next;
    }
    if let Ok(formatted) = format::format(state.file, state.sources.file(state.file)) {
        state = State::new(path, &formatted);
        new = formatted;
    }
    Fixed {
        lines: different_lines(text, &new),
        text: new,
        left: state.left,
        sources: state.sources,
    }
}

/// The text after a change, if that is in this file.
pub(crate) fn changed(text: &str, edit: &Edit, file: FileId) -> Option<String> {
    match edit {
        Edit::Write(span, new) => {
            let mut text = text.to_string();
            (span.file == file).then(|| text.replace_range(span.range(), new))?;
            Some(text)
        }
        Edit::Rename(span, new) => (span.file == file).then(|| renamed(text, *span, new))?,
        Edit::Use(part) => Some(with_use(text, part)),
    }
}

/// The text with another name for what is called this. Nothing if something
/// has the new name already.
fn renamed(text: &str, span: Span, new: &str) -> Option<String> {
    fn find(tokens: &[Token], old: &str, new: &str, places: &mut Vec<Span>) -> bool {
        tokens.iter().all(|token| match &token.kind {
            TokenKind::Name(name) if name == new => false,
            TokenKind::TypeName(name) if name == old => {
                places.push(token.span);
                true
            }
            TokenKind::Text(pieces) => pieces.iter().all(|piece| match piece {
                Piece::Insert(tokens) => find(tokens, old, new, places),
                Piece::Letters(_) => true,
            }),
            _ => true,
        })
    }
    let lexed = lexer::lex(span.file, &SourceFile::new(String::new(), text.into()));
    let mut places = Vec::new();
    let is_free = find(&lexed.tokens, &text[span.range()], new, &mut places);
    let mut text = text.to_string();
    for place in places.iter().rev() {
        text.replace_range(place.range(), new);
    }
    is_free.then_some(text)
}

/// Adds a `use` line where it belongs: among the others in order, or above the
/// first line of code.
fn with_use(text: &str, part: &str) -> String {
    let line = format!("use {part}");
    let is_use = |line: &str| line.starts_with("use ");
    let is_code = |line: &str| !line.trim().is_empty() && !line.starts_with('#');
    let has_uses = text.lines().any(is_use);
    let comes_after = |other: &str| match has_uses {
        true => is_use(other) && other > line.as_str(),
        false => is_code(other),
    };
    let mut lines: Vec<&str> = text.lines().collect();
    let last_use = lines.iter().rposition(|line| is_use(line));
    let place = lines.iter().position(|line| comes_after(line));
    let mut place = place.or(last_use.map(|at| at + 1)).unwrap_or(lines.len());
    // A comment right above a definition belongs to it.
    let defines = [
        "to ",
        "thing ",
        "choice ",
        "constant ",
        "public ",
        "test \"",
    ];
    let is_definition = |line: &&str| defines.iter().any(|start| line.starts_with(start));
    if !has_uses && lines.get(place).is_some_and(is_definition) {
        let above = lines[..place].iter().rev();
        place -= above.take_while(|line| line.starts_with('#')).count();
    }
    lines.insert(place, &line);
    if !has_uses {
        lines.insert(place + 1, "");
    }
    lines.join("\n") + "\n"
}

/// The lines of the new text that the old one doesn't have there. Spaces make
/// no difference.
fn different_lines(old: &str, new: &str) -> Vec<usize> {
    let words = |text: &str| -> Vec<String> {
        let lines = text.lines();
        let lines = lines.map(|line| line.split_whitespace().collect());
        lines.collect()
    };
    let (old, new) = (words(old), words(new));
    let start = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    let (old, rest) = (&old[start..], &new[start..]);
    let ends = old.iter().rev().zip(rest.iter().rev());
    let end = ends.take_while(|(a, b)| a == b).count();
    let (old, rest) = (&old[..old.len() - end], &rest[..rest.len() - end]);
    // How many lines the two have in common from here on, in the same order.
    let width = rest.len() + 1;
    let mut common = vec![0u32; (old.len() + 1) * width];
    for a in (0..old.len()).rev() {
        for b in (0..rest.len()).rev() {
            common[a * width + b] = match old[a] == rest[b] {
                true => common[(a + 1) * width + b + 1] + 1,
                false => common[(a + 1) * width + b].max(common[a * width + b + 1]),
            };
        }
    }
    let mut lines = Vec::new();
    let (mut a, mut b) = (0, 0);
    while b < rest.len() {
        if a < old.len() && old[a] == rest[b] {
            (a, b) = (a + 1, b + 1);
        } else if a < old.len() && common[(a + 1) * width + b] >= common[a * width + b + 1] {
            a += 1;
        } else {
            if !rest[b].is_empty() {
                lines.push(start + b + 1);
            }
            b += 1;
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::{different_lines, with_use};

    #[test]
    fn use_lines_go_where_they_belong() {
        assert_eq!(with_use("print 1\n", "text"), "use text\n\nprint 1\n");
        let text = "# About.\n\nuse input\nuse text\n\nx = 1\n";
        let new = "# About.\n\nuse input\nuse lists\nuse text\n\nx = 1\n";
        assert_eq!(with_use(text, "lists"), new);
        assert_eq!(with_use("use text\n", "time"), "use text\nuse time\n");
    }

    #[test]
    fn only_new_lines_are_different() {
        assert_eq!(different_lines("a\nb\nc\n", "a\nx\nb  \n\nc y\n"), [2, 5]);
        assert_eq!(different_lines("a\n", "a\n"), []);
        assert_eq!(different_lines("", "a\n"), [1]);
        assert_eq!(different_lines("a\nb\nc\nd\n", "a\nd\n"), []);
    }
}
