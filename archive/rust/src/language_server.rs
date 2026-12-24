//! `flowt lsp`: what editors ask while somebody reads or writes a program. It
//! speaks the Language Server Protocol, which most editors know.
//!
//! It shows what is wrong and can write what the errors say to write, formats,
//! lists what is in a file, and explains the word that somebody points at.

use std::collections::{BTreeMap, HashMap};
use std::io::{self, BufRead, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;

use crate::diagnostic::{Diagnostic, Format};
use crate::driver::{Compiler, Failure};
use crate::fix;
use crate::format;
use crate::json::{Json, thing};
use crate::lexer;
use crate::library::Part;
use crate::source::{FileId, SourceFile, Span};
use crate::token::{Piece, Token, TokenKind, Word};

/// Somebody who is still typing doesn't need to know what is wrong yet.
const PAUSE: Duration = Duration::from_millis(150);

/// The book has a part about each error.
const ERRORS: &str = "https://ahutlet.github.io/flowt/reference/errors#";

/// Talks with the editor until it says goodbye.
pub fn serve(input: impl BufRead + Send + 'static, output: impl Write) -> io::Result<()> {
    let (send, messages) = mpsc::channel();
    std::thread::spawn(move || {
        let mut input = input;
        while let Ok(Some(message)) = read(&mut input) {
            if send.send(message).is_err() {
                break;
            }
        }
    });
    let mut server = Server {
        output,
        files: BTreeMap::new(),
        counts_bytes: false,
        needs_check: false,
        shown: BTreeMap::new(),
    };
    loop {
        let message = match server.needs_check {
            true => match messages.recv_timeout(PAUSE) {
                Ok(message) => message,
                Err(RecvTimeoutError::Timeout) => {
                    server.check()?;
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => return Ok(()),
            },
            false => match messages.recv() {
                Ok(message) => message,
                Err(_) => return Ok(()),
            },
        };
        if message.get("method").text() == Some("exit") {
            return Ok(());
        }
        server.answer(&message)?;
    }
}

/// One message, or nothing at the end.
fn read(input: &mut impl BufRead) -> io::Result<Option<Json>> {
    loop {
        let mut length = None;
        loop {
            let mut line = String::new();
            if input.read_line(&mut line)? == 0 {
                return Ok(None);
            }
            let line = line.trim_end();
            if line.is_empty() {
                break;
            }
            if let Some((name, value)) = line.split_once(':')
                && name.eq_ignore_ascii_case("content-length")
            {
                length = value.trim().parse::<usize>().ok();
            }
        }
        let Some(length) = length else { continue };
        let mut body = vec![0; length];
        input.read_exact(&mut body)?;
        let text = String::from_utf8_lossy(&body);
        if let Some(message) = Json::parse(&text) {
            return Ok(Some(message));
        }
    }
}

/// A file that is open in the editor, with changes that may not be saved.
struct Open {
    uri: String,
    text: String,
}

/// A mistake that the editor shows, with the text that it is about.
struct Shown {
    mistake: Diagnostic,
    path: PathBuf,
    text: String,
}

struct Server<W> {
    output: W,
    files: BTreeMap<PathBuf, Open>,
    /// How the editor counts letters in a line: bytes, or the parts of UTF-16.
    counts_bytes: bool,
    needs_check: bool,
    /// By the address of the file that they are in.
    shown: BTreeMap<String, Vec<Shown>>,
}

impl<W: Write> Server<W> {
    fn send(&mut self, message: &Json) -> io::Result<()> {
        let body = message.write();
        write!(self.output, "Content-Length: {}\r\n\r\n{body}", body.len())?;
        self.output.flush()
    }

    fn answer(&mut self, message: &Json) -> io::Result<()> {
        let parameters = message.get("params");
        let result = match message.get("method").text().unwrap_or_default() {
            "initialize" => Some(self.start(parameters)),
            "shutdown" => Some(Json::Null),
            "textDocument/didOpen" => {
                let document = parameters.get("textDocument");
                self.change(document, document.get("text"));
                None
            }
            "textDocument/didChange" => {
                let changes = parameters.get("contentChanges").list();
                if let Some(change) = changes.last() {
                    self.change(parameters.get("textDocument"), change.get("text"));
                }
                None
            }
            "textDocument/didSave" => {
                self.needs_check = true;
                None
            }
            "textDocument/didClose" => {
                if let Some(path) = path_of(parameters.get("textDocument")) {
                    self.files.remove(&path);
                }
                self.needs_check = true;
                None
            }
            "textDocument/formatting" => Some(self.formatted(parameters)),
            "textDocument/documentSymbol" => Some(self.outline(parameters)),
            "textDocument/hover" => Some(self.explained(parameters)),
            "textDocument/definition" => Some(self.defined(parameters)),
            "textDocument/codeAction" => Some(self.fixes(parameters)),
            _ if *message.get("id") != Json::Null && *message.get("method") != Json::Null => {
                let error = thing([
                    ("code", Json::Number(-32601.0)),
                    ("message", "Flowt doesn't know this question.".into()),
                ]);
                return self.send(&thing([
                    ("jsonrpc", "2.0".into()),
                    ("id", message.get("id").clone()),
                    ("error", error),
                ]));
            }
            _ => None,
        };
        match (result, message.get("id")) {
            (Some(result), id) if *id != Json::Null => self.send(&thing([
                ("jsonrpc", "2.0".into()),
                ("id", id.clone()),
                ("result", result),
            ])),
            _ => Ok(()),
        }
    }

    fn start(&mut self, parameters: &Json) -> Json {
        let general = parameters.get("capabilities").get("general");
        let encodings = general.get("positionEncodings").list();
        self.counts_bytes = encodings.iter().any(|name| name.text() == Some("utf-8"));
        let encoding = if self.counts_bytes { "utf-8" } else { "utf-16" };
        let sync = thing([
            ("openClose", true.into()),
            ("change", 1usize.into()),
            ("save", true.into()),
        ]);
        let kinds = vec!["quickfix".into(), "source.fixAll".into()];
        thing([
            (
                "capabilities",
                thing([
                    ("positionEncoding", encoding.into()),
                    ("textDocumentSync", sync),
                    ("documentFormattingProvider", true.into()),
                    ("documentSymbolProvider", true.into()),
                    ("hoverProvider", true.into()),
                    ("definitionProvider", true.into()),
                    (
                        "codeActionProvider",
                        thing([("codeActionKinds", kinds.into())]),
                    ),
                ]),
            ),
            (
                "serverInfo",
                thing([
                    ("name", "flowt".into()),
                    ("version", env!("CARGO_PKG_VERSION").into()),
                ]),
            ),
        ])
    }

    fn change(&mut self, document: &Json, text: &Json) {
        if let (Some(path), Some(uri), Some(text)) =
            (path_of(document), document.get("uri").text(), text.text())
        {
            let open = Open {
                uri: uri.into(),
                text: text.into(),
            };
            self.files.insert(path, open);
            self.needs_check = true;
        }
    }

    /// Looks for mistakes in every open file. One can be about another file,
    /// also one that isn't open.
    fn check(&mut self) -> io::Result<()> {
        self.needs_check = false;
        let unsaved: HashMap<PathBuf, String> = (self.files.iter())
            .map(|(path, open)| (path.clone(), open.text.clone()))
            .collect();
        let mut shown: BTreeMap<String, Vec<Shown>> = BTreeMap::new();
        for open in self.files.values() {
            shown.insert(open.uri.clone(), Vec::new());
        }
        let mut lists: BTreeMap<String, Vec<Json>> = BTreeMap::new();
        for path in self.files.keys() {
            let mut compiler = Compiler::new(Format::Person);
            compiler.unsaved = unsaved.clone();
            let name = path.display().to_string();
            // A mistake in the compiler shouldn't end the editor's help.
            let result = catch_unwind(AssertUnwindSafe(|| compiler.check(&name).err()));
            let Ok(Some(Failure::Mistakes(mistakes))) = result else {
                continue;
            };
            for mistake in mistakes {
                let file = compiler.sources.file(mistake.span.file);
                let path = PathBuf::from(&file.path);
                let path = path.canonicalize().unwrap_or(path);
                let uri = match self.files.get(&path) {
                    Some(open) => open.uri.clone(),
                    None => uri_of(&path),
                };
                let list = shown.entry(uri.clone()).or_default();
                // Two files that use a third one find the same in it.
                let is_known = |other: &Shown| {
                    other.mistake.code == mistake.code
                        && other.mistake.span.range() == mistake.span.range()
                };
                if list.iter().any(is_known) {
                    continue;
                }
                let described = self.described(&mistake, &file.text);
                lists.entry(uri).or_default().push(described);
                list.push(Shown {
                    path,
                    text: file.text.clone(),
                    mistake,
                });
            }
        }
        // What isn't wrong any more has to go too.
        let old = std::mem::replace(&mut self.shown, shown);
        let mut uris: Vec<String> = self.shown.keys().chain(old.keys()).cloned().collect();
        uris.sort();
        uris.dedup();
        for uri in uris {
            let list = lists.remove(&uri).unwrap_or_default();
            self.send(&thing([
                ("jsonrpc", "2.0".into()),
                ("method", "textDocument/publishDiagnostics".into()),
                (
                    "params",
                    thing([("uri", uri.into()), ("diagnostics", list.into())]),
                ),
            ]))?;
        }
        Ok(())
    }

    fn described(&self, mistake: &Diagnostic, text: &str) -> Json {
        let code = mistake.code.to_string();
        let page = format!("{ERRORS}{}", code.to_lowercase());
        let message = match &mistake.fix {
            Some(fix) => format!("{}\nFix: {fix}", mistake.message),
            None => mistake.message.clone(),
        };
        thing([
            ("range", self.range(text, mistake.span)),
            ("severity", 1usize.into()),
            ("code", code.into()),
            ("codeDescription", thing([("href", page.into())])),
            ("source", "flowt".into()),
            ("message", message.into()),
        ])
    }

    fn position(&self, text: &str, at: usize) -> Json {
        let before = &text[..at];
        let start = before.rfind('\n').map_or(0, |end| end + 1);
        let line = &before[start..];
        let letter = match self.counts_bytes {
            true => line.len(),
            false => line.encode_utf16().count(),
        };
        thing([
            ("line", before.matches('\n').count().into()),
            ("character", letter.into()),
        ])
    }

    fn range(&self, text: &str, span: Span) -> Json {
        let range = span.range();
        // One at the end of the file has no letters.
        let end = range.end.min(text.len());
        let start = range.start.min(end);
        thing([
            ("start", self.position(text, start)),
            ("end", self.position(text, end)),
        ])
    }

    /// Where a position is in the text.
    fn place(&self, text: &str, position: &Json) -> usize {
        let line = position.get("line").number().unwrap_or(0);
        let letters = position.get("character").number().unwrap_or(0);
        let mut start = 0;
        for _ in 0..line {
            match text[start..].find('\n') {
                Some(end) => start += end + 1,
                None => return text.len(),
            }
        }
        let mut left = letters;
        let end = text[start..]
            .find('\n')
            .map_or(text.len(), |end| start + end);
        for (at, letter) in text[start..end].char_indices() {
            if left == 0 {
                return start + at;
            }
            let size = match self.counts_bytes {
                true => letter.len_utf8(),
                false => letter.len_utf16(),
            };
            left = left.saturating_sub(size);
        }
        end
    }

    fn asked_about(&self, parameters: &Json) -> Option<(&PathBuf, &Open)> {
        self.files
            .get_key_value(&path_of(parameters.get("textDocument"))?)
    }

    /// The change that makes the first text into the second one. It leaves out
    /// what is the same at both ends, so that the editor stays where it is.
    fn edit(&self, old: &str, new: &str) -> Json {
        let is_start = |at: &usize| *at == 0 || old.as_bytes()[at - 1] == b'\n';
        let same = old.bytes().zip(new.bytes()).take_while(|(a, b)| a == b);
        let mut start = same.count();
        while !is_start(&start) {
            start -= 1;
        }
        let most = old.len().min(new.len()) - start;
        let same = old.bytes().rev().zip(new.bytes().rev());
        let mut end = same.take(most).take_while(|(a, b)| a == b).count();
        while end > 0 && !is_start(&(old.len() - end)) {
            end -= 1;
        }
        let range = thing([
            ("start", self.position(old, start)),
            ("end", self.position(old, old.len() - end)),
        ]);
        thing([
            ("range", range),
            ("newText", new[start..new.len() - end].into()),
        ])
    }

    fn formatted(&self, parameters: &Json) -> Json {
        let Some((path, open)) = self.asked_about(parameters) else {
            return Json::Null;
        };
        let file = SourceFile::new(path.display().to_string(), open.text.clone());
        let new = catch_unwind(|| format::format(FileId(0), &file));
        match new {
            Ok(Ok(new)) if new != open.text => vec![self.edit(&open.text, &new)].into(),
            // The mistakes are shown already.
            _ => Vec::new().into(),
        }
    }

    /// What can be written for the mistakes in a part of the file.
    fn fixes(&self, parameters: &Json) -> Json {
        let Some((path, open)) = self.asked_about(parameters) else {
            return Json::Null;
        };
        let range = parameters.get("range");
        let first = self.place(&open.text, range.get("start"));
        let last = self.place(&open.text, range.get("end"));
        let mut actions = Vec::new();
        let mut action = |title: String, kind: &str, new: &str| {
            let changes = Json::Thing(vec![(
                open.uri.clone(),
                vec![self.edit(&open.text, new)].into(),
            )]);
            actions.push(thing([
                ("title", title.into()),
                ("kind", kind.into()),
                ("isPreferred", (kind == "quickfix").into()),
                ("edit", thing([("changes", changes)])),
            ]));
        };
        let shown = self.shown.get(&open.uri).map_or(&[][..], Vec::as_slice);
        // What was found in an older text can't be fixed in this one.
        let shown: Vec<&Shown> = (shown.iter())
            .filter(|shown| shown.path == *path && shown.text == open.text)
            .collect();
        for shown in &shown {
            let place = shown.mistake.span.range();
            if place.start > last || place.end < first {
                continue;
            }
            let file = shown.mistake.span.file;
            let edits = shown.mistake.edits.iter();
            let new = edits.filter_map(|edit| fix::changed(&open.text, edit, file));
            if let (Some(new), Some(fix)) = (new.into_iter().next(), &shown.mistake.fix) {
                let mut title = fix.trim_end_matches('.').to_string();
                title[..1].make_ascii_uppercase();
                action(title, "quickfix", &new);
            }
        }
        if shown.iter().any(|shown| !shown.mistake.edits.is_empty()) {
            let name = path.display().to_string();
            let fixed = catch_unwind(|| fix::fix(&name, &open.text).text);
            if let Ok(new) = fixed
                && new != open.text
            {
                let title = "Write everything that is only forgotten (flowt fix)";
                action(title.into(), "source.fixAll", &new);
            }
        }
        actions.into()
    }

    fn outline(&self, parameters: &Json) -> Json {
        let Some((_, open)) = self.asked_about(parameters) else {
            return Json::Null;
        };
        let text = &open.text;
        let mut symbols: Vec<Json> = Vec::new();
        for definition in definitions(text) {
            let span = |start: usize, end: usize| Span {
                file: FileId(0),
                start: start as u32,
                end: end as u32,
            };
            let kind: usize = match definition.word {
                "thing" => 23,
                "choice" => 10,
                "constant" => 14,
                "test" => 6,
                _ => 12,
            };
            let name = match definition.word {
                "test" => format!("test {}", definition.name),
                _ => definition.name.to_string(),
            };
            let place = definition.place;
            symbols.push(thing([
                ("name", name.into()),
                ("kind", kind.into()),
                (
                    "range",
                    self.range(text, span(definition.start, definition.end)),
                ),
                (
                    "selectionRange",
                    self.range(text, span(place, place + definition.name.len())),
                ),
            ]));
        }
        symbols.into()
    }

    /// The word at a position, if it isn't in a comment or a text.
    fn word_at(&self, open: &Open, position: &Json) -> Option<Token> {
        let at = self.place(&open.text, position);
        let file = SourceFile::new(String::new(), open.text.clone());
        let lexed = catch_unwind(|| lexer::lex(FileId(0), &file)).ok()?;
        find_token(&lexed.tokens, at)
    }

    fn explained(&self, parameters: &Json) -> Json {
        let Some((path, open)) = self.asked_about(parameters) else {
            return Json::Null;
        };
        let Some(token) = self.word_at(open, parameters.get("position")) else {
            return Json::Null;
        };
        let words = match &token.kind {
            TokenKind::Word(word) => explain_word(*word).map(str::to_string),
            TokenKind::Name(name) | TokenKind::TypeName(name) => {
                let found = self.find(path, &open.text, name);
                found
                    .map(|found| found.explained())
                    .or_else(|| explain_name(name).map(str::to_string))
            }
            _ => None,
        };
        let Some(words) = words else {
            return Json::Null;
        };
        let contents = thing([("kind", "markdown".into()), ("value", words.into())]);
        thing([
            ("contents", contents),
            ("range", self.range(&open.text, token.span)),
        ])
    }

    fn defined(&self, parameters: &Json) -> Json {
        let Some((path, open)) = self.asked_about(parameters) else {
            return Json::Null;
        };
        let token = self.word_at(open, parameters.get("position"));
        let Some(TokenKind::Name(name) | TokenKind::TypeName(name)) =
            token.as_ref().map(|token| &token.kind)
        else {
            return Json::Null;
        };
        let found = self.find(path, &open.text, name);
        // The library is a part of Flowt, and in no file that can be opened.
        let Some((found, Origin::File(file))) = found.map(|found| (found.clone(), found.origin))
        else {
            return Json::Null;
        };
        let uri = match self.files.get(&file) {
            Some(open) => open.uri.clone(),
            None => uri_of(&file),
        };
        let span = Span {
            file: FileId(0),
            start: found.place as u32,
            end: (found.place + name.len()) as u32,
        };
        thing([
            ("uri", uri.into()),
            ("range", self.range(&found.text, span)),
        ])
    }

    /// Where a function, a thing or a constant is: in this file, in one that it
    /// uses, or in the library.
    fn find(&self, path: &Path, text: &str, name: &str) -> Option<Found> {
        if let Some(found) = find_in(text, name, false, Origin::File(path.into())) {
            return Some(found);
        }
        for line in text.lines() {
            let used = line
                .strip_prefix("use \"")
                .and_then(|rest| rest.split('"').next());
            let Some(used) = used else { continue };
            let other = path.parent().unwrap_or(Path::new("")).join(used);
            let other = other.canonicalize().unwrap_or(other);
            let text = match self.files.get(&other) {
                Some(open) => open.text.clone(),
                None => std::fs::read_to_string(&other).unwrap_or_default(),
            };
            if let Some(found) = find_in(&text, name, true, Origin::File(other)) {
                return Some(found);
            }
        }
        let part = Part::with(name)?;
        find_in(part.source, name, true, Origin::Library(part.name))
    }
}

#[derive(Clone)]
enum Origin {
    File(PathBuf),
    Library(&'static str),
}

#[derive(Clone)]
struct Found {
    origin: Origin,
    text: String,
    /// Where its name is in the text.
    place: usize,
    /// Its first line, or all of it for a thing.
    shown: String,
    /// What the comment above it says.
    about: String,
}

impl Found {
    fn explained(&self) -> String {
        let mut words = format!("```flowt\n{}\n```", self.shown);
        if !self.about.is_empty() {
            words += &format!("\n\n{}", self.about);
        }
        if let Origin::Library(part) = self.origin {
            words += &format!("\n\nFrom the library, with `use {part}`.");
        }
        words
    }
}

fn find_in(text: &str, name: &str, only_public: bool, origin: Origin) -> Option<Found> {
    let mut all = definitions(text).into_iter();
    let found = all.find(|definition| {
        definition.name == name
            && definition.word != "test"
            && (definition.is_public || !only_public)
    })?;
    let whole = text[found.start..found.end].trim_end();
    let first = whole.lines().next().unwrap_or(whole);
    let shown = match found.word {
        "thing" | "choice" => whole,
        _ => first,
    };
    let above = text[..found.start].lines().rev();
    let mut about: Vec<&str> = above
        .map_while(|line| line.strip_prefix('#'))
        .map(str::trim)
        .collect();
    about.reverse();
    Some(Found {
        shown: shown.into(),
        about: about.join("\n"),
        place: found.place,
        text: text.into(),
        origin,
    })
}

/// Something with a name at the start of a line.
struct Definition<'a> {
    word: &'a str,
    name: &'a str,
    is_public: bool,
    /// Where its name is, and where all of it starts and ends.
    place: usize,
    start: usize,
    end: usize,
}

/// What a text defines. It only looks at how lines start, so it also works while
/// somebody is still writing.
fn definitions(text: &str) -> Vec<Definition<'_>> {
    let mut found: Vec<Definition> = Vec::new();
    let mut at = 0;
    let mut is_open = false;
    for line in text.split_inclusive('\n') {
        let start = at;
        at += line.len();
        let line = line.trim_end();
        if line.starts_with(' ') || line.is_empty() {
            if let Some(last) = found.last_mut()
                && is_open
                && !line.is_empty()
            {
                last.end = start + line.len();
            }
            continue;
        }
        is_open = false;
        let rest = line.strip_prefix("public ");
        let is_public = rest.is_some();
        let rest = rest.unwrap_or(line);
        let Some((word, rest)) = rest.split_once(' ') else {
            continue;
        };
        let name = match word {
            "test" if rest.starts_with('"') => rest,
            "to" | "thing" | "choice" | "constant" => {
                let is_name = |c: char| c.is_ascii_alphanumeric() || c == '_';
                let end = rest.find(|c| !is_name(c)).unwrap_or(rest.len());
                &rest[..end]
            }
            _ => continue,
        };
        if name.is_empty() || rest[name.len()..].starts_with(" =") && word == "to" {
            continue;
        }
        is_open = true;
        found.push(Definition {
            word,
            name,
            is_public,
            place: start + line.len() - rest.len(),
            start,
            end: start + line.len(),
        });
    }
    found
}

fn find_token(tokens: &[Token], at: usize) -> Option<Token> {
    for token in tokens {
        let range = token.span.range();
        if at < range.start || at > range.end || range.is_empty() {
            continue;
        }
        if let TokenKind::Text(pieces) = &token.kind {
            for piece in pieces {
                if let Piece::Insert(tokens) = piece
                    && let Some(found) = find_token(tokens, at)
                {
                    return Some(found);
                }
            }
            continue;
        }
        let is_word = matches!(
            token.kind,
            TokenKind::Word(_) | TokenKind::Name(_) | TokenKind::TypeName(_)
        );
        if is_word {
            return Some(token.clone());
        }
    }
    None
}

/// What a word means, for somebody who doesn't program.
fn explain_word(word: Word) -> Option<&'static str> {
    Some(match word {
        Word::If => "Does the lines under it only if this is true.",
        Word::Else => "Does the lines under it if what the `if` asks isn't true.",
        Word::For => {
            "Does the lines under it once for each item, or for each number from one to another."
        }
        Word::While => "Does the lines under it again and again, for as long as this is true.",
        Word::Break => "Leaves the loop.",
        Word::Continue => "Skips the rest of this round, and goes on with the next one.",
        Word::Return => "Gives this back to whoever called the function, and leaves the function.",
        Word::Print => "Shows a line.",
        Word::And => "True if both sides are true.",
        Word::Or => {
            "True if at least one side is true. In a type, `or nothing` means that there may be no value, and `or fails` that the function can fail."
        }
        Word::Not => "Turns true into false, and false into true.",
        Word::Is => {
            "Asks whether both sides are the same. `is in` asks whether something is in a list or a text."
        }
        Word::Thing => "Says what belongs together, such as the name and the age of an animal.",
        Word::Choice => "Says that a value is one of several kinds.",
        Word::Match => "Does something else for each kind that a value can be.",
        Word::Constant => "A name for a value that never changes. All functions can see it.",
        Word::Public => "Other files that use this one can use it too.",
        Word::Returns => "Says what kind of value the function gives back.",
        Word::Changing => "The function changes this value. After this line it may be different.",
        Word::Take => "The function keeps this value, and whoever calls it gives it away.",
        Word::Give => "Hands the value over. Its name can't be used after that.",
        Word::Nothing => "There is no value.",
        Word::Fail => {
            "Stops here with this reason. In a function, whoever called it decides what happens then. Otherwise the program ends."
        }
        Word::Fails => "The function can fail, and gives a reason then. In a `check`, it has to.",
        Word::Otherwise => {
            "What happens if there is no value, or if this failed. After it comes a value to use instead, or something to do. `problem` is the reason of the failure."
        }
        Word::Problem => "The reason why the last thing failed.",
        Word::Use => "Brings in a part of Flowt's library, or another file.",
        Word::Parallel => {
            "Does the rounds of the loop at the same time, on several cores of the computer."
        }
        Word::Unsafe => "The lines under it use code in C, which Flowt can't check.",
        Word::Foreign => "Describes functions that are written in C.",
        Word::Needs => "Says what a type has to be able to do, such as being compared.",
        Word::To => {
            "At the start of a line, this begins a function: what follows says how to do it. In other places it connects two parts, as in `1 to 10`."
        }
        _ => return None,
    })
}

/// The same for what is built in, and has no definition to show.
fn explain_name(name: &str) -> Option<&'static str> {
    Some(match name {
        "count" => "`count of list`: how many items are in it.",
        "sum" => "`sum of list`: all its numbers together.",
        "average" => "`average of list`: the average of its numbers.",
        "smallest" => "`smallest of list`: the smallest item.",
        "largest" => "`largest of list`: the largest item.",
        "root" => "`root of number`: its square root.",
        "copy" => "`copy of value`: another one of the same. Both can change on their own.",
        "add" => "`add item to changing list`: puts it at the end.",
        "remove" => {
            "`remove at position from changing list`: takes an item out, and gives it back."
        }
        "test" => "Says with examples what has to be true. `flowt test` checks it.",
        "check" => "This has to be true, or the test fails.",
        "decimals" | "decimal" => "How many digits are shown after the point.",
        "Int" => "A whole number, such as 12.",
        "Float" => "A number with a point, such as 2.5.",
        "Text" => "Letters, words or a whole page, between quotes.",
        "Bool" => "Either `true` or `false`.",
        "List" => "Several values of the same kind, in order. The first one has the position 0.",
        "Map" => "Finds a value by its key, such as a price by its name.",
        "Set" => "Values without any order, each of them once.",
        _ => return None,
    })
}

/// The path in `file:///home/me/farm.flowt`. Files that aren't on this computer
/// have none.
fn path_of(document: &Json) -> Option<PathBuf> {
    let rest = document.get("uri").text()?.strip_prefix("file://")?;
    let mut bytes = Vec::new();
    let mut letters = rest.bytes();
    while let Some(letter) = letters.next() {
        bytes.push(match letter {
            b'%' => {
                let digits = [letters.next()?, letters.next()?];
                u8::from_str_radix(std::str::from_utf8(&digits).ok()?, 16).ok()?
            }
            letter => letter,
        });
    }
    let path = PathBuf::from(String::from_utf8(bytes).ok()?);
    Some(path.canonicalize().unwrap_or(path))
}

fn uri_of(path: &Path) -> String {
    let mut uri = String::from("file://");
    for letter in path.display().to_string().bytes() {
        match letter {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'/' | b'-' | b'.' | b'_' | b'~' => {
                uri.push(letter as char);
            }
            _ => uri += &format!("%{letter:02X}"),
        }
    }
    uri
}
