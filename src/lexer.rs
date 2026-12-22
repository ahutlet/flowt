//! Turns source code into tokens, including the ones that mark blocks.

use crate::diagnostic::{Code, Diagnostic};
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

/// The error is already reported.
struct Reported;

type Result<T> = std::result::Result<T, Reported>;

struct Lexer<'a> {
    file: FileId,
    source: &'a str,
    at: usize,
    tokens: Vec<Token>,
    errors: Vec<Diagnostic>,
    level: usize,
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
            let first = self.tokens.len();
            if self.statement(first).is_err() {
                let error_at = self.at;
                self.skip_line();
                self.push(TokenKind::Rejected, error_at);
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
            return self.error(
                Diagnostic::new(
                    Code::E0102,
                    space,
                    "This line is indented with a tab. Flowt indents with spaces.",
                )
                .fix("use 4 spaces for each level."),
            );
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

    /// The rest of a line. `first` is where its tokens start.
    fn statement(&mut self, first: usize) -> Result<()> {
        while !self.at_line_end() {
            match self.peek() {
                Some(' ') => self.at += 1,
                Some('#') => self.skip_line(),
                _ => {
                    if self.tokens.len() == first && self.rest().starts_with("//") {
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
        Ok(())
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
                return Ok(());
            }
        }
        self.at += c.len_utf8();
        self.error(Diagnostic::new(
            Code::E0101,
            self.span(start),
            format!("Flowt doesn't use the symbol {}.", c.escape_debug()),
        ))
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
        let amount = match symbol {
            "++" => "1",
            _ => line.split('#').next().unwrap_or("").trim(),
        };
        let name = match self.tokens.last().map(|token| &token.kind) {
            Some(TokenKind::Name(name)) if !amount.is_empty() => name,
            _ => return self.error(error),
        };
        let fix = format!("write \"{name} = {name} {} {amount}\".", &symbol[..1]);
        self.error(error.fix(fix))
    }

    fn name(&mut self) -> Result<()> {
        let start = self.at;
        let ends = |c: char| !(c.is_alphanumeric() || c == '_');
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
        let open = self.at;
        self.at += 1;
        let mut pieces = Vec::new();
        let mut letters = String::new();
        loop {
            let start = self.at;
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
            let Some(c) = self.peek() else { continue };
            self.at += c.len_utf8();
            match c {
                '"' => break,
                '\\' => letters.push(self.escape(start)?),
                '{' if self.peek() == Some('{') => {
                    self.at += 1;
                    letters.push('{');
                }
                '}' if self.peek() == Some('}') => {
                    self.at += 1;
                    letters.push('}');
                }
                '{' => {
                    if !letters.is_empty() {
                        pieces.push(Piece::Letters(std::mem::take(&mut letters)));
                    }
                    pieces.push(Piece::Insert(self.insert(start)?));
                }
                '}' if self.inserts > 0 => {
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
                '}' => {
                    return self.error(
                        Diagnostic::new(
                            Code::E0107,
                            self.span(start),
                            "This } has no { before it.",
                        )
                        .fix("write }} to show a brace in text."),
                    );
                }
                c => letters.push(c),
            }
        }
        if !letters.is_empty() {
            pieces.push(Piece::Letters(letters));
        }
        Ok(pieces)
    }

    fn escape(&mut self, start: usize) -> Result<char> {
        let escaped = self.peek();
        self.at += escaped.map_or(0, char::len_utf8);
        match escaped {
            Some('n') => Ok('\n'),
            Some('t') => Ok('\t'),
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
                    "This \\ is followed by something that has no meaning. Text can use \\n for a new line, \\t for a tab, \\\" for a quote and \\\\ for a backslash.",
                )
                .fix("write \\\\ to show a backslash."),
            ),
        }
    }

    /// The tokens of an insert, starting after its `{`.
    fn insert(&mut self, open: usize) -> Result<Vec<Token>> {
        let outer = std::mem::take(&mut self.tokens);
        self.inserts += 1;
        let result = self.insert_tokens(open);
        self.inserts -= 1;
        let tokens = std::mem::replace(&mut self.tokens, outer);
        result.map(|()| tokens)
    }

    fn insert_tokens(&mut self, open: usize) -> Result<()> {
        loop {
            let start = self.at;
            // A quote right after a value can't start another text, so it ends
            // the outer one and the brace was never closed.
            let after_value = matches!(
                self.tokens.last().map(|token| &token.kind),
                Some(
                    TokenKind::Name(_)
                        | TokenKind::TypeName(_)
                        | TokenKind::Whole(_)
                        | TokenKind::Decimal(_)
                        | TokenKind::Text(_)
                        | TokenKind::Word(Word::True | Word::False)
                        | TokenKind::Symbol(Symbol::Close | Symbol::CloseList)
                )
            );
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
                _ if self.at_line_end() || (after_value && self.peek() == Some('"')) => {
                    self.at = open + 1;
                    return self.error(
                        Diagnostic::new(Code::E0107, self.span(open), "This { is never closed.")
                            .fix("add } after the value, or write {{ to show a brace."),
                    );
                }
                Some(' ') => self.at += 1,
                _ => self.token()?,
            }
        }
    }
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
