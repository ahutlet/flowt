//! Turns source code into tokens, including the ones that mark blocks.

use crate::diagnostic::{Code, Diagnostic, Edit};
use crate::source::{FileId, SourceFile, Span};
use crate::token::{Piece, Symbol, Token, TokenKind, Word};

pub struct Lexed {
    pub tokens: Vec<Token>,
    pub errors: Vec<Diagnostic>,
    /// The indentation is wrong, so the blocks can't be trusted and parsing
    /// would only add confusing errors.
    pub broken_layout: bool,
}

pub fn lex(id: FileId, file: &SourceFile) -> Lexed {
    let mut lexer = Lexer {
        file: id,
        source: &file.text,
        at: 0,
        tokens: Vec::new(),
        errors: Vec::new(),
        level: 0,
        line_first: 0,
        line_width: 0,
        brackets: Vec::new(),
        inserts: 0,
        broken_layout: false,
    };
    while lexer.at < lexer.source.len() && !lexer.broken_layout {
        lexer.line();
    }
    lexer.set_level(0);
    lexer.push(TokenKind::End, lexer.at);
    Lexed {
        tokens: lexer.tokens,
        errors: lexer.errors,
        broken_layout: lexer.broken_layout,
    }
}

/// Symbols from other languages, and what to write instead.
const FOREIGN_SYMBOLS: &[(&str, &str)] = &[
    ("&&", "write \"and\"."),
    ("||", "write \"or\"."),
    ("!", "write \"not\"."),
    (";", "leave it out. Each line holds one statement."),
    ("'", "put text between double quotes: \"like this\"."),
    ("`", "put text between double quotes: \"like this\"."),
    ("\u{201c}", "use straight quotes: \"like this\"."),
    ("\u{201d}", "use straight quotes: \"like this\"."),
    (
        "{",
        "leave it out. A block is the lines indented under its first line.",
    ),
    (
        "}",
        "leave it out. A block is the lines indented under its first line.",
    ),
];

/// What a text of several lines starts and ends with.
const QUOTES: &str = "\"\"\"";

/// The parts of a text that were read so far.
#[derive(Default)]
struct Text {
    pieces: Vec<Piece>,
    letters: String,
}

impl Text {
    fn end_letters(&mut self) {
        if !self.letters.is_empty() {
            let letters = std::mem::take(&mut self.letters);
            self.pieces.push(Piece::Letters(letters));
        }
    }

    fn finish(mut self) -> Vec<Piece> {
        self.end_letters();
        self.pieces
    }
}

/// The error is already reported.
struct Reported;

type Result<T> = std::result::Result<T, Reported>;

/// A `(` or `[` that isn't closed yet.
struct Bracket {
    span: Span,
    /// How many spaces its line starts with.
    width: usize,
}

struct Lexer<'a> {
    file: FileId,
    source: &'a str,
    at: usize,
    tokens: Vec<Token>,
    errors: Vec<Diagnostic>,
    level: usize,
    /// The first token of this line, and of the lines it goes on from.
    line_first: usize,
    /// How many spaces this line starts with.
    line_width: usize,
    brackets: Vec<Bracket>,
    /// How many `{` are open around the current position.
    inserts: usize,
    broken_layout: bool,
}

impl<'a> Lexer<'a> {
    fn rest(&self) -> &'a str {
        &self.source[self.at..]
    }

    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn at_line_end(&self) -> bool {
        let rest = self.rest();
        rest.is_empty() || rest.starts_with('\n') || rest.starts_with("\r\n")
    }

    fn span(&self, start: usize) -> Span {
        Span {
            file: self.file,
            start: start as u32,
            end: self.at as u32,
        }
    }

    fn push(&mut self, kind: TokenKind, start: usize) {
        let span = self.span(start);
        self.tokens.push(Token { kind, span });
    }

    fn error<T>(&mut self, error: Diagnostic) -> Result<T> {
        self.errors.push(error);
        Err(Reported)
    }

    fn skip_line(&mut self) {
        self.at += self.rest().find('\n').unwrap_or(self.rest().len());
    }

    fn line(&mut self) {
        let start = self.at;
        while matches!(self.peek(), Some(' ' | '\t')) {
            self.at += 1;
        }
        if !self.at_line_end() && self.peek() != Some('#') {
            if self.indentation(start).is_err() {
                self.broken_layout = true;
                return;
            }
            self.line_width = self.at - start;
            self.line_first = self.tokens.len();
            self.brackets.clear();
            if self.statement().is_err() {
                let error_at = self.at;
                self.skip_line();
                self.push(TokenKind::Rejected, error_at);
                self.skip_brackets();
            }
            self.push(TokenKind::NewLine, self.at);
        }
        self.skip_line();
        self.at = (self.at + 1).min(self.source.len());
    }

    fn indentation(&mut self, start: usize) -> Result<()> {
        let space = self.span(start);
        let indentation = &self.source[start..self.at];
        if indentation.contains('\t') {
            return self.error(tab_indentation(space));
        }
        let width = indentation.len();
        if !width.is_multiple_of(4) {
            let s = if width == 1 { "" } else { "s" };
            return self.error(
                Diagnostic::new(
                    Code::E0103,
                    space,
                    format!(
                        "This line is indented by {width} space{s}, but each level is exactly 4."
                    ),
                )
                .fix(format!(
                    "use {} or {} spaces.",
                    width / 4 * 4,
                    width / 4 * 4 + 4
                )),
            );
        }
        if width / 4 > self.level + 1 {
            return self.error(
                Diagnostic::new(
                    Code::E0103,
                    space,
                    "This line is indented more than one level deeper than the line above it.",
                )
                .fix(format!("use {} spaces.", self.level * 4 + 4)),
            );
        }
        self.set_level(width / 4);
        Ok(())
    }

    fn set_level(&mut self, level: usize) {
        while self.level < level {
            self.level += 1;
            self.push(TokenKind::Indent, self.at);
        }
        while self.level > level {
            self.level -= 1;
            self.push(TokenKind::Outdent, self.at);
        }
    }

    /// The rest of a line, and the lines below that belong to it.
    fn statement(&mut self) -> Result<()> {
        loop {
            if self.at_line_end() {
                match self.goes_on()? {
                    true => continue,
                    false => return Ok(()),
                }
            }
            match self.peek() {
                Some(' ') => self.at += 1,
                Some('#') => self.skip_line(),
                _ => {
                    if self.tokens.len() == self.line_first && self.rest().starts_with("//") {
                        let start = self.at;
                        self.at += 2;
                        return self.error(
                            Diagnostic::new(
                                Code::E0101,
                                self.span(start),
                                "A line can't start with //, which divides whole numbers.",
                            )
                            .fix("start a comment with #."),
                        );
                    }
                    self.token()?;
                }
            }
        }
    }

    /// Where the next line that has something on it starts, and where its
    /// first letter is.
    fn next_line(&self) -> Option<(usize, usize)> {
        let mut start = self.at;
        loop {
            start += self.source[start..].find('\n')? + 1;
            let line = self.source[start..].lines().next().unwrap_or("");
            let text = line.trim_start_matches([' ', '\t']);
            if !text.is_empty() && !text.starts_with('#') {
                return Some((start, start + line.len() - text.len()));
            }
        }
    }

    fn closes(&self, at: usize) -> bool {
        self.source[at..].starts_with([')', ']'])
    }

    /// At the end of a line: whether an open bracket goes on in the next one.
    /// Moves there if it does.
    fn goes_on(&mut self) -> Result<bool> {
        let Some(bracket) = self.brackets.last() else {
            return Ok(false);
        };
        let (open, width) = (bracket.span, bracket.width);
        let Some((start, text)) = self.next_line() else {
            return Ok(false);
        };
        let closes = self.closes(text);
        let last = self.tokens.last().expect("a bracket is open");
        let can_end_here = matches!(
            last.kind,
            TokenKind::Symbol(Symbol::Comma | Symbol::Open | Symbol::OpenList)
        );
        if !can_end_here && !closes {
            if text - start <= width {
                // The parser explains that the bracket is never closed.
                return Ok(false);
            }
            let error = Diagnostic::new(
                Code::E0111,
                last.span,
                "Between brackets, a line can only end after a comma or an opening bracket.",
            );
            return self
                .error(error.fix("end the line after a comma, or join it with the next one."));
        }

        let deeper = if closes { 0 } else { 4 };
        if text - start < width + deeper.min(1) {
            self.broken_layout = true;
            let bracket = &self.source[open.range()];
            let close = if bracket == "(" { ")" } else { "]" };
            let error = Diagnostic::new(
                Code::E0111,
                open,
                format!("This {bracket} is never closed."),
            );
            return self.error(error.fix(format!(
                "add {close} where it should end. Lines that belong inside are indented by 4 more spaces."
            )));
        }
        let space = Span {
            start: start as u32,
            end: text as u32,
            ..open
        };
        if self.source[start..text].contains('\t') {
            self.broken_layout = true;
            return self.error(tab_indentation(space));
        }
        // The columns of a table of numbers line up on the right, so its lines can
        // start farther in.
        let is_table = &self.source[open.range()] == "["
            && self.starts_number(text)
            && text - start > width + deeper;
        if text - start != width + deeper && !is_table {
            self.broken_layout = true;
            let rule = match closes {
                true => "A closing bracket at the start of a line lines up with",
                false => "A line inside brackets is indented 4 spaces deeper than",
            };
            let error = Diagnostic::new(
                Code::E0103,
                space,
                format!("{rule} the line that opened the bracket."),
            );
            return self.error(match width + deeper {
                0 => error.fix("remove the spaces before it."),
                spaces => error.fix(format!("use {spaces} spaces.")),
            });
        }
        self.at = text;
        self.line_width = width + deeper;
        Ok(true)
    }

    fn starts_number(&self, at: usize) -> bool {
        let rest = &self.source[at..];
        let digits = rest.strip_prefix('-').unwrap_or(rest);
        digits.starts_with(|c: char| c.is_ascii_digit())
    }

    /// Skips the lines below a mistake that are still inside its brackets.
    fn skip_brackets(&mut self) {
        let Some(outermost) = self.brackets.first() else {
            return;
        };
        let width = outermost.width;
        while let Some((start, text)) = self.next_line() {
            let ends = text - start == width && self.closes(text);
            if text - start <= width && !ends {
                break;
            }
            self.at = text;
            self.skip_line();
            if ends {
                break;
            }
        }
    }

    fn token(&mut self) -> Result<()> {
        let start = self.at;
        let Some(c) = self.peek() else { return Ok(()) };
        let next_is_digit = || self.rest()[1..].starts_with(|c: char| c.is_ascii_digit());
        if c.is_ascii_digit() || (c == '.' && next_is_digit()) {
            return self.number();
        }
        if c.is_alphabetic() || c == '_' {
            return self.name();
        }
        if c == '"' {
            let pieces = self.text()?;
            self.push(TokenKind::Text(pieces), start);
            return Ok(());
        }
        if let Some(update) = ["++", "+=", "-=", "*=", "/="]
            .into_iter()
            .find(|update| self.rest().starts_with(update))
        {
            return self.update_symbol(update);
        }
        if c == '\t' {
            self.at += 1;
            return self.error(
                Diagnostic::new(
                    Code::E0102,
                    self.span(start),
                    "There is a tab in this line.",
                )
                .fix("use a space."),
            );
        }
        let foreign = FOREIGN_SYMBOLS
            .iter()
            .find(|(symbol, _)| self.rest().starts_with(symbol) && !self.rest().starts_with("!="));
        if let Some((symbol, fix)) = foreign {
            self.at += symbol.len();
            return self.error(
                Diagnostic::new(
                    Code::E0101,
                    self.span(start),
                    format!("Flowt doesn't use {symbol} here."),
                )
                .fix(*fix),
            );
        }
        for length in [2, 1] {
            if let Some(symbol) = self.rest().get(..length).and_then(Symbol::parse) {
                self.at += length;
                self.push(TokenKind::Symbol(symbol), start);
                match symbol {
                    Symbol::Open | Symbol::OpenList => self.brackets.push(Bracket {
                        span: self.span(start),
                        width: self.line_width,
                    }),
                    Symbol::Close | Symbol::CloseList => {
                        self.brackets.pop();
                    }
                    _ => {}
                }
                return Ok(());
            }
        }
        self.at += c.len_utf8();
        let error = Diagnostic::new(
            Code::E0101,
            self.span(start),
            format!("Flowt doesn't use the symbol {}.", c.escape_debug()),
        );
        self.error(match c {
            '?' if self.rest().starts_with('?') => {
                error.fix("write \"otherwise\" before the value to use instead.")
            }
            '?' => error.fix("write \"or nothing\" after the type of a value that may be missing."),
            _ => error,
        })
    }

    /// `total += 5` and the like, which Flowt writes out in full.
    fn update_symbol(&mut self, symbol: &str) -> Result<()> {
        let start = self.at;
        self.at += symbol.len();
        let error = Diagnostic::new(
            Code::E0101,
            self.span(start),
            format!("Flowt doesn't use {symbol} here."),
        );
        let line = self.rest().lines().next().unwrap_or("");
        let written = line.split('#').next().unwrap_or("").trim_end();
        let amount = match symbol {
            "++" => "1",
            _ => written.trim_start(),
        };
        let Some(name) = self.stored_into(start).filter(|_| !amount.is_empty()) else {
            return self.error(error);
        };
        let math = &symbol[..1];
        // All of the amount goes, not only the first part of it.
        let new = match math != "+" && amount.contains(' ') {
            true => format!("= {name} {math} ({amount})"),
            false => format!("= {name} {math} {amount}"),
        };
        let end = match symbol {
            "++" => self.at,
            _ => self.at + written.len(),
        };
        let span = Span {
            end: end as u32,
            ..error.span
        };
        let error = error.fix(format!("write \"{name} {new}\"."));
        self.error(error.edit(Edit::Write(span, new)))
    }

    /// What this line would store into, if `=` came at `end`.
    fn stored_into(&self, end: usize) -> Option<&'a str> {
        let first = self.tokens.get(self.line_first)?;
        let last = self.tokens.last()?;
        let looks_right = self.inserts == 0
            && matches!(first.kind, TokenKind::Name(_))
            && matches!(
                last.kind,
                TokenKind::Name(_) | TokenKind::Symbol(Symbol::CloseList)
            );
        let written = self.source[first.span.range().start..end].trim_end();
        let one_value = !written.contains(' ') || written.ends_with(']');
        (looks_right && one_value).then_some(written)
    }

    fn name(&mut self) -> Result<()> {
        let start = self.at;
        let ends = |c: char| !(c.is_alphabetic() || c.is_ascii_digit() || c == '_');
        self.at += self.rest().find(ends).unwrap_or(self.rest().len());
        let name = &self.source[start..self.at];
        if !name.is_ascii() {
            return self.error(
                Diagnostic::new(
                    Code::E0110,
                    self.span(start),
                    format!("{name} has letters that names can't use."),
                )
                .fix("use only the letters a to z, digits and _."),
            );
        }
        if name.starts_with('_') {
            return self.error(
                Diagnostic::new(
                    Code::E0110,
                    self.span(start),
                    format!("The name {name} starts with _, but names start with a letter."),
                )
                .fix("start it with a lowercase letter."),
            );
        }
        let kind = match Word::parse(name) {
            Some(word) => TokenKind::Word(word),
            None if name.starts_with(|c: char| c.is_ascii_uppercase()) => {
                TokenKind::TypeName(name.to_string())
            }
            None => TokenKind::Name(name.to_string()),
        };
        self.push(kind, start);
        Ok(())
    }

    fn number(&mut self) -> Result<()> {
        let start = self.at;
        // Take everything that looks like it was meant as one number, so that
        // the error can be about all of it.
        while let Some(c) = self.peek() {
            let after_exponent = self.source[start..self.at].ends_with(['e', 'E'])
                && !self.source[start..self.at].starts_with("0x");
            if c.is_ascii_alphanumeric()
                || matches!(c, '_' | '.')
                || (after_exponent && matches!(c, '+' | '-'))
            {
                self.at += 1;
            } else {
                break;
            }
        }
        let written = &self.source[start..self.at];
        if let Some(kind) = parse_number(written) {
            self.push(kind, start);
            return Ok(());
        }
        let error = Diagnostic::new(
            Code::E0105,
            self.span(start),
            format!("{written} isn't a number Flowt can read."),
        );
        let error = match number_fix(written) {
            Some(fix) => error.fix(fix),
            None => error,
        };
        self.error(error)
    }

    /// A text, starting at its opening quote.
    fn text(&mut self) -> Result<Vec<Piece>> {
        if self.inserts == 0 && self.rest().starts_with(QUOTES) {
            return self.long_text();
        }
        let open = self.at;
        self.at += 1;
        let mut text = Text::default();
        loop {
            if self.at_line_end() {
                self.at = open + 1;
                return self.error(
                    Diagnostic::new(
                        Code::E0104,
                        self.span(open),
                        "This text has no closing quote on the same line.",
                    )
                    .fix("add \" where the text ends. Write \\n for a line break inside it."),
                );
            }
            if self.rest().starts_with('"') {
                self.at += 1;
                return Ok(text.finish());
            }
            if self.inserts > 0 && self.rest().starts_with('}') && !self.rest().starts_with("}}") {
                self.at = open + 1;
                return self.error(
                    Diagnostic::new(
                        Code::E0104,
                        self.span(open),
                        "This text has no closing quote before the }.",
                    )
                    .fix("add \" before the }, or write }} to show a brace."),
                );
            }
            self.letter(&mut text)?;
        }
    }

    /// The next letter of a text, or the next value in it.
    fn letter(&mut self, text: &mut Text) -> Result<()> {
        let start = self.at;
        let Some(c) = self.peek() else { return Ok(()) };
        self.at += c.len_utf8();
        match c {
            '\\' => text.letters.push(self.escape(start)?),
            '{' if self.peek() == Some('{') => {
                self.at += 1;
                text.letters.push('{');
            }
            '}' if self.peek() == Some('}') => {
                self.at += 1;
                text.letters.push('}');
            }
            '{' => {
                text.end_letters();
                text.pieces.push(Piece::Insert(self.insert(start)?));
            }
            '}' => {
                let span = self.span(start);
                return self.error(
                    Diagnostic::new(Code::E0107, span, "This } has no { before it.")
                        .fix("write }} to show a brace in text.")
                        .insert(span, "}"),
                );
            }
            c => text.letters.push(c),
        }
        Ok(())
    }

    /// A text of several lines, starting at the `"""` that opens it. Its lines
    /// are 4 spaces deeper than the one it starts on, and the closing `"""` lines
    /// up with that one.
    fn long_text(&mut self) -> Result<Vec<Piece>> {
        let open = self.at;
        self.at += QUOTES.len();
        let opening = self.span(open);
        // Until its end is found, a mistake leaves unclear what belongs to it.
        self.broken_layout = true;
        let rest = self.rest().trim_start_matches([' ', '\t']);
        if !(rest.is_empty() || rest.starts_with('\n') || rest.starts_with("\r\n")) {
            return self.error(
                Diagnostic::new(
                    Code::E0104,
                    opening,
                    "After an opening \"\"\", the text starts on the next line.",
                )
                .fix("move it to a line of its own, 4 spaces deeper than this one, or use one \" for a text on one line."),
            );
        }
        let width = self.line_width;
        let mut text = Text::default();
        let mut is_first = true;
        let mut works = true;
        loop {
            self.skip_line();
            if self.rest().is_empty() {
                return self.never_closed(opening, width);
            }
            self.at += 1;
            let start = self.at;
            while matches!(self.peek(), Some(' ' | '\t')) {
                self.at += 1;
            }
            if self.rest().is_empty() {
                return self.never_closed(opening, width);
            }
            let closes = self.rest().starts_with(QUOTES);
            let deep = if closes { width } else { width + 4 };
            let spaces = self.at - start;
            if !self.at_line_end() {
                let first = &self.source[start..start + spaces.min(deep)];
                if first.contains('\t') {
                    return self.error(tab_indentation(self.span(start)));
                }
                if spaces < deep && self.is_never_closed() {
                    return self.never_closed(opening, width);
                }
                if spaces < deep || (closes && spaces > deep) {
                    let message = match closes {
                        true => {
                            "The closing \"\"\" lines up with the line that its text starts on."
                        }
                        false => {
                            "The lines of a long text are 4 spaces deeper than the line it starts on."
                        }
                    };
                    let error = Diagnostic::new(Code::E0103, self.span(start), message);
                    return self.error(match deep {
                        0 => error.fix("remove the spaces before it."),
                        _ => error.fix(format!("use {deep} spaces.")),
                    });
                }
            }
            if closes {
                self.at += QUOTES.len();
                break;
            }
            if !std::mem::take(&mut is_first) {
                text.letters.push('\n');
            }
            if !self.at_line_end() {
                self.at = start + deep;
                // The lines below can have mistakes of their own to show.
                works &= self.long_line(&mut text).is_ok();
            }
            if self.rest().starts_with(QUOTES) {
                let start = self.at;
                self.at += QUOTES.len();
                return self.error(
                    Diagnostic::new(
                        Code::E0104,
                        self.span(start),
                        "The closing \"\"\" goes on a line of its own.",
                    )
                    .fix("move it to the next line. To show three quotes, write \\\"\"\"."),
                );
            }
        }
        self.broken_layout = false;
        match works {
            true => Ok(text.finish()),
            false => Err(Reported),
        }
    }

    /// One line of a long text, up to its end or to a `"""`.
    fn long_line(&mut self, text: &mut Text) -> Result<()> {
        while !self.at_line_end() && !self.rest().starts_with(QUOTES) {
            // Pages have braces in them that hold no value, such as
            // `p { color: red; }`.
            let start = self.at;
            if let Some(inside) = self.braces_without_value() {
                let braces = format!("{{{{{inside}}}}}");
                self.at += inside.len() + 2;
                let span = self.span(start);
                return self.error(
                    Diagnostic::new(Code::E0107, span, "There is no value between these braces.")
                        .fix("write {{ and }} to show braces in text.")
                        .edit(Edit::Write(span, braces)),
                );
            }
            self.letter(text)?;
        }
        Ok(())
    }

    /// What is between the braces that start here, if it has something in it
    /// that no value has outside of its own brackets and texts.
    fn braces_without_value(&self) -> Option<&'a str> {
        let inside = self.rest().strip_prefix('{')?;
        if inside.starts_with('{') {
            return None;
        }
        let mut depth = 0;
        let mut in_text = false;
        let mut has_mark = false;
        let line = inside.lines().next().unwrap_or("");
        for (at, c) in line.char_indices() {
            match c {
                '"' => in_text = !in_text,
                _ if in_text => {}
                '(' | '[' => depth += 1,
                ')' | ']' => depth -= 1,
                ';' => has_mark = true,
                // `{price:.2f}` has an error of its own.
                ':' => has_mark |= depth == 0 && !line[at + 1..].starts_with('.'),
                '{' => return None,
                '}' => return has_mark.then(|| &line[..at]),
                _ => {}
            }
        }
        None
    }

    /// In a long text, at a line that isn't deep enough: whether the text ends
    /// nowhere, so that this line isn't meant to be part of it.
    fn is_never_closed(&self) -> bool {
        for line in self.rest().lines() {
            let line = line.trim_matches([' ', '\t', '\r']);
            if line.starts_with(QUOTES) {
                return false;
            }
            if line.ends_with(QUOTES) {
                return true;
            }
        }
        true
    }

    fn never_closed<T>(&mut self, open: Span, width: usize) -> Result<T> {
        let place = match width {
            0 => "without spaces before it".to_string(),
            _ => format!("after {width} spaces"),
        };
        self.error(
            Diagnostic::new(Code::E0104, open, "This text has no closing \"\"\".").fix(format!(
                "write \"\"\" on a line of its own below the text, {place}."
            )),
        )
    }

    fn escape(&mut self, start: usize) -> Result<char> {
        let escaped = self.peek();
        self.at += escaped.map_or(0, char::len_utf8);
        match escaped {
            Some('n') => Ok('\n'),
            Some('t') => Ok('\t'),
            Some('r') => Ok('\r'),
            Some('"') => Ok('"'),
            Some('\\') => Ok('\\'),
            Some('{') => self.error(
                Diagnostic::new(Code::E0106, self.span(start), "\\{ has no meaning in text.")
                    .fix("write {{ to show a brace."),
            ),
            _ => self.error(
                Diagnostic::new(
                    Code::E0106,
                    self.span(start),
                    "This \\ is followed by something that has no meaning. Text can use \\n for a new line, \\t for a tab, \\r for a carriage return, \\\" for a quote and \\\\ for a backslash.",
                )
                .fix("write \\\\ to show a backslash."),
            ),
        }
    }

    /// The tokens of an insert, starting after its `{`.
    fn insert(&mut self, open: usize) -> Result<Vec<Token>> {
        let outer = std::mem::take(&mut self.tokens);
        let brackets = std::mem::take(&mut self.brackets);
        self.inserts += 1;
        let result = self.insert_tokens(open);
        self.inserts -= 1;
        self.brackets = brackets;
        let tokens = std::mem::replace(&mut self.tokens, outer);
        result.map(|()| tokens)
    }

    fn insert_tokens(&mut self, open: usize) -> Result<()> {
        loop {
            let start = self.at;
            // A quote right after a value can't start another text, so it ends
            // the outer one and the brace was never closed. After a name it can,
            // if the name is a function, and then the brace is closed later.
            let last = self.tokens.last().map(|token| &token.kind);
            let rest = self.rest().lines().next().unwrap_or_default();
            let after_name = matches!(last, Some(TokenKind::Name(_))) && !rest.contains('}');
            let after_value = after_name
                || matches!(
                    last,
                    Some(
                        TokenKind::TypeName(_)
                            | TokenKind::Whole(_)
                            | TokenKind::Decimal(_)
                            | TokenKind::Text(_)
                            | TokenKind::Word(Word::True | Word::False)
                            | TokenKind::Symbol(Symbol::Close | Symbol::CloseList)
                    )
                );
            // "{" was meant to show a brace.
            let is_lone_brace = self.tokens.is_empty() && !rest.contains('}');
            match self.peek() {
                Some('}') if self.tokens.is_empty() => {
                    self.at += 1;
                    return self.error(
                        Diagnostic::new(
                            Code::E0107,
                            self.span(open),
                            "There is nothing between these braces.",
                        )
                        .fix("put a value between them, or write {{}} to show braces."),
                    );
                }
                Some('}') => {
                    self.push(TokenKind::End, start);
                    self.at += 1;
                    return Ok(());
                }
                _ if self.at_line_end()
                    || (self.peek() == Some('"') && (after_value || is_lone_brace)) =>
                {
                    self.at = open + 1;
                    let span = self.span(open);
                    let error = Diagnostic::new(Code::E0107, span, "This { is never closed.")
                        .fix("add } after the value, or write {{ to show a brace.");
                    return self.error(match is_lone_brace {
                        true => error.insert(span, "{"),
                        false => error,
                    });
                }
                Some(' ') => self.at += 1,
                _ => self.token()?,
            }
        }
    }
}

fn tab_indentation(space: Span) -> Diagnostic {
    Diagnostic::new(
        Code::E0102,
        space,
        "This line is indented with a tab. Flowt indents with spaces.",
    )
    .fix("use 4 spaces for each level.")
}

/// `12`, `2.5`, `1.5e9` or `1.5e-9`.
fn parse_number(written: &str) -> Option<TokenKind> {
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    let no_extra_zero = |text: &str| text == "0" || !text.starts_with('0');
    let Some((whole, rest)) = written.split_once('.') else {
        let valid = digits(written) && no_extra_zero(written);
        return valid.then(|| TokenKind::Whole(written.parse().unwrap_or(i128::MAX)));
    };
    let (fraction, exponent) = match rest.split_once('e') {
        Some((fraction, exponent)) => (fraction, exponent.strip_prefix('-').unwrap_or(exponent)),
        None => (rest, "0"),
    };
    let valid = digits(whole) && no_extra_zero(whole) && digits(fraction) && digits(exponent);
    valid.then(|| TokenKind::Decimal(written.parse().unwrap_or(f64::INFINITY)))
}

/// How to write a rejected number, if it is clear what was meant.
fn number_fix(written: &str) -> Option<String> {
    if let Some(digits) = written.strip_prefix("0x")
        && let Ok(value) = u64::from_str_radix(digits, 16)
    {
        return Some(format!("write it as an ordinary number: {value}."));
    }
    // `{price:.2f}` in other languages.
    if let Some(Ok(places)) = written
        .strip_prefix('.')
        .and_then(|rest| rest.strip_suffix('f'))
        .map(str::parse::<u8>)
    {
        let unit = if places == 1 { "decimal" } else { "decimals" };
        return Some(format!(
            "to show {places} {unit}, write \"with {places} {unit}\" instead of \":{written}\"."
        ));
    }
    let letters = written.trim_start_matches(|c: char| c.is_ascii_digit());
    if letters.starts_with(|c: char| c.is_ascii_alphabetic())
        && !letters.contains(|c: char| !c.is_ascii_alphabetic())
    {
        let digits = &written[..written.len() - letters.len()];
        return Some(format!(
            "write \"{digits} * {letters}\" to multiply. A name can't start with a digit."
        ));
    }
    let plain = written.replace(['_', '+'], "").replace('E', "e");
    let (number, exponent) = match plain.split_once('e') {
        Some((number, exponent)) => (number, format!("e{exponent}")),
        None => (&plain[..], String::new()),
    };
    let (whole, fraction) = match number.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (number, None),
    };
    let or_zero = |digits: &str| {
        if digits.is_empty() {
            "0".to_string()
        } else {
            digits.to_string()
        }
    };
    let whole = or_zero(whole.trim_start_matches('0'));
    let fixed = match fraction {
        Some(fraction) => format!("{whole}.{}{exponent}", or_zero(fraction)),
        None if exponent.is_empty() => whole,
        None => format!("{whole}.0{exponent}"),
    };
    parse_number(&fixed).map(|_| format!("write {fixed}."))
}
