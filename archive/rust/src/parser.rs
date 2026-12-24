//! Turns tokens into a syntax tree.
//!
//! After an error the parser drops the rest of the line and goes on, so one
//! run reports every mistake. Nothing after it runs when there were any.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use crate::ast::*;
use crate::diagnostic::{Code, Diagnostic, Edit};
use crate::headers::{self, Function, FunctionId, Header, Headers, Parameter};
use crate::library::Part;
use crate::source::{FileId, Sources, Span};
use crate::token::{Piece, Symbol, Token, TokenKind, Word};
use crate::types;

/// How deep blocks, parentheses and inserts can nest.
const DEEPEST: usize = 200;
/// How many operators can follow each other at one level.
const LONGEST: usize = 5000;
/// The most digits `with _ decimals` can show.
const MOST_DECIMALS: i128 = 20;

pub fn parse(tokens: &[Token], headers: &Headers, sources: &Sources) -> (Program, Vec<Diagnostic>) {
    let mut parser = Parser {
        tokens,
        at: 0,
        headers,
        sources,
        file: tokens[0].span.file,
        errors: Vec::new(),
        depth: 0,
        loops: 0,
        calls_c: None,
        parallel: None,
        functions: Vec::new(),
        constants: Vec::new(),
        usual: Vec::new(),
        in_function: false,
        after_comma: false,
        middle: None,
        function: None,
        block_word: None,
        values: HashMap::new(),
        stored: HashSet::new(),
        blocks: 0,
        checks: None,
        tests: Vec::new(),
    };
    // These were read before the headers.
    while parser.is_word(Word::Use) && !parser.next_is_store() {
        parser.skip_line();
    }
    let block = parser.statements();
    let program = Program {
        functions: parser.functions,
        constants: parser.constants,
        usual: parser.usual,
        block,
        tests: Block {
            statements: parser.tests,
        },
    };
    (program, parser.errors)
}

/// The error is already reported.
struct Reported;

type Result<T> = std::result::Result<T, Reported>;

struct Parser<'a> {
    tokens: &'a [Token],
    at: usize,
    headers: &'a Headers,
    sources: &'a Sources,
    file: FileId,
    errors: Vec<Diagnostic>,
    depth: usize,
    loops: usize,
    /// Under `unsafe`: whether something there calls a function in C.
    calls_c: Option<bool>,
    /// Inside a parallel loop: how many loops are around it.
    parallel: Option<usize>,
    functions: Vec<(FunctionId, Block)>,
    constants: Vec<Constant>,
    usual: Vec<(Span, Expression)>,
    in_function: bool,
    /// Whether this is the action after the comma of an `if`.
    after_comma: bool,
    /// The depth of a value that comes before another connector of its call. Math
    /// there belongs to the last value.
    middle: Option<usize>,
    /// The function whose lines these are.
    function: Option<FunctionId>,
    /// The last `otherwise` that a block ended for.
    block_word: Option<Span>,
    /// How the functions in names are called, for those whose type is written.
    values: HashMap<String, Rc<Header>>,
    /// The other names, to explain why they can't be called.
    stored: HashSet<String>,
    /// How many blocks are around this.
    blocks: usize,
    /// Under a `test`: how many checks there were so far.
    checks: Option<usize>,
    tests: Vec<Statement>,
}

impl<'a> Parser<'a> {
    fn token(&self) -> &'a Token {
        &self.tokens[self.at]
    }

    fn kind(&self) -> &'a TokenKind {
        &self.token().kind
    }

    fn next_kind(&self) -> &'a TokenKind {
        let last = self.tokens.len() - 1;
        &self.tokens[(self.at + 1).min(last)].kind
    }

    fn span(&self) -> Span {
        self.token().span
    }

    /// The span of the token before this one.
    fn before(&self) -> Span {
        self.tokens[self.at.saturating_sub(1)].span
    }

    fn advance(&mut self) -> Span {
        let span = self.span();
        if *self.kind() != TokenKind::End {
            self.at += 1;
        }
        span
    }

    fn is_word(&self, word: Word) -> bool {
        *self.kind() == TokenKind::Word(word)
    }

    fn is_symbol(&self, symbol: Symbol) -> bool {
        *self.kind() == TokenKind::Symbol(symbol)
    }

    fn eat_word(&mut self, word: Word) -> bool {
        let found = self.is_word(word);
        if found {
            self.advance();
        }
        found
    }

    fn eat_symbol(&mut self, symbol: Symbol) -> bool {
        let found = self.is_symbol(symbol);
        if found {
            self.advance();
        }
        found
    }

    fn error<T>(&mut self, error: Diagnostic) -> Result<T> {
        // The lexer already explained what is wrong with this line.
        if *self.kind() != TokenKind::Rejected {
            self.errors.push(error);
        }
        Err(Reported)
    }

    /// Runs `inner` one level deeper.
    fn nested<T>(&mut self, inner: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        if self.depth == DEEPEST {
            let span = self.span();
            return self.error(
                Diagnostic::new(Code::E0118, span, "This is nested too deeply to follow.")
                    .fix("store the inner part in a name first."),
            );
        }
        self.depth += 1;
        let result = inner(self);
        self.depth -= 1;
        result
    }

    // Statements

    fn statements(&mut self) -> Block {
        let mut statements: Vec<Statement> = Vec::new();
        while !matches!(self.kind(), TokenKind::End | TokenKind::Outdent) {
            let start = self.at;
            let errors = self.errors.len();
            let is_if = self.is_word(Word::If);
            if self.is_word(Word::Unsafe) && !self.next_is_store() {
                // What it creates lives on after it, so its lines belong here.
                match self.unsafe_block() {
                    Ok(block) => statements.extend(block.statements),
                    Err(Reported) => self.recover(start, false),
                }
                continue;
            }
            let after_comma_if = self.is_word(Word::Else) && self.follows_comma_if(start);
            match self.statement(after_comma_if) {
                Ok(Some(statement)) => statements.push(statement),
                Ok(None) => {}
                Err(Reported) => {
                    self.explain_slashes(start, errors);
                    self.recover(start, is_if);
                }
            }
        }
        Block { statements }
    }

    /// `unsafe`, and the lines under it that can call functions in C.
    fn unsafe_block(&mut self) -> Result<Block> {
        let start = self.advance();
        if *self.kind() != TokenKind::NewLine {
            let message = "\"unsafe\" goes on a line of its own.";
            return self.error(
                Diagnostic::new(Code::E0142, start, message)
                    .fix("indent what belongs to it on the lines below."),
            );
        }
        let outer = self.calls_c.replace(false);
        let errors = self.errors.len();
        let block = self.block(start);
        let calls_c = std::mem::replace(&mut self.calls_c, outer);
        let block = block?;
        if calls_c == Some(false) && self.errors.len() == errors {
            let message =
                "Nothing under this \"unsafe\" calls a function in C, so it isn't needed.";
            let error = Diagnostic::new(Code::E0142, start, message);
            self.errors.push(error.fix("leave it out."));
        }
        if let Some(outer) = &mut self.calls_c {
            *outer |= calls_c == Some(true);
        }
        Ok(block)
    }

    /// In a line like `x = 1 // the first one`, the mistake isn't in the words
    /// after the slashes.
    fn explain_slashes(&mut self, start: usize, errors: usize) {
        let mut line = self.tokens[start..]
            .split(|token| matches!(token.kind, TokenKind::NewLine | TokenKind::End));
        let line = line.next().unwrap_or_default();
        let is_slashes = |token: &Token| token.kind == TokenKind::Symbol(Symbol::SlashSlash);
        let Some(at) = line.iter().position(is_slashes) else {
            return;
        };
        let is_word = |token: &Token| {
            matches!(
                token.kind,
                TokenKind::Name(_) | TokenKind::TypeName(_) | TokenKind::Word(_)
            )
        };
        let is_comment = match &line[at + 1..] {
            [first, second, ..] => {
                let calls = match &first.kind {
                    TokenKind::Name(name) => self.headers.get(name, self.file).is_some(),
                    kind => *kind == TokenKind::Word(Word::Give),
                };
                !calls && is_word(first) && is_word(second)
            }
            _ => false,
        };
        let slashes = line[at].span;
        let after = |error: &Diagnostic| error.span.start > slashes.start;
        if is_comment && self.errors.get(errors).is_some_and(after) {
            self.errors.truncate(errors);
            self.errors.push(
                Diagnostic::new(
                    Code::E0111,
                    slashes,
                    "// divides whole numbers, and what follows isn't a number to divide by.",
                )
                .fix("start a comment with #."),
            );
        }
    }

    /// Whether the line before this one is `if condition, action`.
    fn follows_comma_if(&self, at: usize) -> bool {
        let line_before = self.tokens[..at.saturating_sub(1)]
            .rsplit(|token| token.kind == TokenKind::NewLine)
            .next()
            .unwrap_or_default();
        line_before
            .iter()
            .find(|token| !matches!(token.kind, TokenKind::Indent | TokenKind::Outdent))
            .is_some_and(|token| token.kind == TokenKind::Word(Word::If))
            && line_before
                .iter()
                .any(|token| token.kind == TokenKind::Symbol(Symbol::Comma))
    }

    /// Moves past a rejected statement that began at `start`. A block under it
    /// is still read, to find mistakes in it.
    fn recover(&mut self, start: usize, is_if: bool) {
        let at_line_start = self.at > start
            && matches!(
                self.tokens[self.at - 1].kind,
                TokenKind::NewLine | TokenKind::Outdent
            );
        if !at_line_start {
            self.skip_line();
        }
        if *self.kind() == TokenKind::Indent {
            self.advance();
            // Whether this was a loop is unknown, so don't judge `break`.
            self.loops += 1;
            self.statements();
            self.loops -= 1;
            if *self.kind() == TokenKind::Outdent {
                self.advance();
            }
        }
        if is_if && self.is_word(Word::Else) {
            self.recover(self.at, true);
        }
    }

    fn skip_line(&mut self) {
        while !matches!(self.kind(), TokenKind::NewLine | TokenKind::End) {
            self.advance();
        }
        self.advance();
    }

    /// Skips a line and the block under it without reading them.
    fn skip_definition(&mut self) {
        self.skip_line();
        if *self.kind() == TokenKind::Indent {
            self.skip_block();
        }
    }

    /// Reads the usual values in a thing or a choice, and skips the rest of it.
    fn usual_values(&mut self) {
        let start = self.at;
        self.skip_definition();
        let end = std::mem::replace(&mut self.at, start);
        self.skip_line();
        while self.at < end {
            if matches!(self.kind(), TokenKind::Indent | TokenKind::Outdent) {
                self.advance();
                continue;
            }
            let line = self.at;
            let field = self.span();
            let is_field = matches!(self.kind(), TokenKind::Name(_))
                && *self.next_kind() == TokenKind::Symbol(Symbol::Colon);
            while is_field && !matches!(self.kind(), TokenKind::NewLine | TokenKind::End) {
                if self.eat_symbol(Symbol::Equal) {
                    if let Ok(value) = self.usual_value() {
                        self.usual.push((field, value));
                    }
                    break;
                }
                self.advance();
            }
            // Reading a value to its end goes on to the next line.
            if self.at == line || self.tokens[self.at - 1].kind != TokenKind::NewLine {
                self.skip_line();
            }
        }
        self.at = end;
    }

    fn usual_value(&mut self) -> Result<Expression> {
        let value = self.expression()?;
        self.end_of_line()?;
        Ok(value)
    }

    /// Skips from an `Indent` to just after its `Outdent`.
    fn skip_block(&mut self) {
        let mut depth = 0;
        loop {
            match self.kind() {
                TokenKind::Indent => depth += 1,
                TokenKind::Outdent => depth -= 1,
                _ => {}
            }
            self.advance();
            if depth == 0 {
                break;
            }
        }
    }

    /// Returns nothing for a function, which is kept in `functions`.
    fn statement(&mut self, after_comma_if: bool) -> Result<Option<Statement>> {
        let start = self.span();
        let kind = match self.kind() {
            TokenKind::Word(Word::If) => self.if_statement()?,
            TokenKind::Word(Word::For) => self.for_statement(false)?,
            TokenKind::Word(Word::Parallel) if !self.next_is_store() => {
                if *self.next_kind() != TokenKind::Word(Word::For) {
                    let message = "Only a \"for\" loop can be \"parallel\".";
                    let error = Diagnostic::new(Code::E0111, start, message);
                    self.skip_definition();
                    return self.error(error.fix("write it like \"parallel for n in numbers\"."));
                }
                self.advance();
                self.for_statement(true)?
            }
            TokenKind::Word(Word::While) => self.while_statement()?,
            TokenKind::Word(Word::Else) if after_comma_if => {
                return self.error(
                    Diagnostic::new(
                        Code::E0116,
                        start,
                        "An \"if\" with a comma holds one action and can't have an \"else\".",
                    )
                    .fix("put the action on its own line under the \"if\", without the comma."),
                );
            }
            TokenKind::Word(Word::Else) => {
                return self.error(Diagnostic::new(
                    Code::E0117,
                    start,
                    "This \"else\" has no \"if\" directly above it at the same indentation.",
                ));
            }
            TokenKind::Indent => {
                let first = self.tokens[self.at + 1].span;
                self.skip_block();
                return self.error(
                    Diagnostic::new(
                        Code::E0103,
                        first,
                        "This line is indented, but the line above it doesn't start a block.",
                    )
                    .fix("line it up with the line above."),
                );
            }
            TokenKind::Word(Word::Public)
                if *self.next_kind() == TokenKind::Word(Word::Constant) =>
            {
                self.advance();
                self.constant(true)?;
                return Ok(None);
            }
            TokenKind::Word(Word::To | Word::Public)
                if !self.next_is_store() && !self.is_public_thing() =>
            {
                self.function()?;
                return Ok(None);
            }
            TokenKind::Name(name) if name == "test" && self.starts_test() => {
                self.test()?;
                return Ok(None);
            }
            TokenKind::Word(Word::Match) if !self.next_is_store() => self.match_statement()?,
            TokenKind::Word(Word::Constant) if !self.next_is_store() => {
                self.constant(false)?;
                return Ok(None);
            }
            TokenKind::Word(word @ (Word::Thing | Word::Choice | Word::Public))
                if !self.next_is_store() =>
            {
                let word = match word {
                    Word::Public if *self.next_kind() == TokenKind::Word(Word::Choice) => {
                        &Word::Choice
                    }
                    _ => word,
                };
                // The header pass has read it, and explained any mistakes.
                let result = match self.headers.is_thing_at(self.file, self.at) {
                    true => {
                        self.usual_values();
                        return Ok(None);
                    }
                    false => self.error(
                        Diagnostic::new(
                            Code::E0126,
                            start,
                            match word {
                                Word::Choice => "Choices can't be defined inside another block.",
                                _ => "Things can't be defined inside another block.",
                            },
                        )
                        .fix("move it out to the start of a line, above or below this block."),
                    ),
                };
                self.skip_definition();
                return result;
            }
            TokenKind::Word(Word::Try) if !self.next_is_store() => {
                let error = Diagnostic::new(Code::E0111, start, "Flowt has no \"try\".");
                let result = self.error(error.fix(
                    "write \"otherwise\" after the call that can fail, and then what to do instead.",
                ));
                self.skip_definition();
                return result;
            }
            TokenKind::Word(Word::Use) if !self.next_is_store() => {
                return self.error(
                    Diagnostic::new(
                        Code::E0132,
                        start,
                        "The \"use\" lines come first, so that the top of a program shows what it uses.",
                    )
                    .fix("move this line to the top of the file."),
                );
            }
            TokenKind::Word(Word::Foreign) if self.sources.file(start.file).is_library => {
                self.advance();
                let name = self.name("a C function")?;
                self.end_of_line()?;
                StatementKind::Foreign(name.text)
            }
            TokenKind::Word(Word::Otherwise) if !self.next_is_store() => {
                return self.error(
                    Diagnostic::new(
                        Code::E0130,
                        start,
                        "This \"otherwise\" has no value before it on the same line.",
                    )
                    .fix("put it after a value, or write \"else\" for the rest of an \"if\"."),
                );
            }
            TokenKind::Word(Word::Foreign) if !self.next_is_store() => {
                // The header pass has read it, and explained any mistakes.
                let result = match self.headers.is_foreign_at(self.file, self.at) {
                    true => Ok(None),
                    false => self.error(
                        Diagnostic::new(
                            Code::E0143,
                            start,
                            "Functions in C can't be described inside another block.",
                        )
                        .fix("move it out to the start of a line, above or below this block."),
                    ),
                };
                self.skip_definition();
                return result;
            }
            TokenKind::Word(word) if word.is_planned() && !self.next_is_store() => {
                let result = self.error(Diagnostic::new(
                    Code::E0199,
                    start,
                    format!(
                        "\"{}\" is planned for a later version of Flowt, but not built yet.",
                        word.text()
                    ),
                ));
                self.skip_definition();
                return result;
            }
            _ => {
                let kind = self.action()?;
                let span = start.to(self.end_of_action());
                self.end_of_line()?;
                return Ok(Some(Statement { kind, span }));
            }
        };
        Ok(Some(Statement {
            kind,
            span: start.to(self.before()),
        }))
    }

    /// Whether this is `public thing` or `public choice`.
    fn is_public_thing(&self) -> bool {
        self.is_word(Word::Public)
            && matches!(
                self.next_kind(),
                TokenKind::Word(Word::Thing | Word::Choice)
            )
    }

    fn function(&mut self) -> Result<()> {
        let start = self.span();
        let Some(definition) = self.headers.definition_at(self.file, self.at) else {
            let result = self.error(
                Diagnostic::new(
                    Code::E0123,
                    start,
                    "Functions can't be defined inside another block.",
                )
                .fix("move it out to the start of a line, above or below this block."),
            );
            self.skip_definition();
            return result;
        };
        let Some(id) = definition.function else {
            // The header pass explained what is wrong with it.
            self.skip_definition();
            return Err(Reported);
        };
        let opener = match self.is_word(Word::Public) {
            true => self.tokens[self.at + 1].span,
            false => start,
        };
        self.at = definition.end;
        self.in_function = true;
        let outer = (
            std::mem::take(&mut self.values),
            std::mem::take(&mut self.stored),
        );
        for parameter in &self.headers.defined(id).parameters {
            let name = Name {
                text: parameter.name.clone(),
                span: parameter.span.expect("it is written in a header"),
            };
            self.name_stored(&name, parameter.written_type.as_ref());
        }
        self.function = Some(id);
        let body = self.block(opener);
        self.function = None;
        (self.values, self.stored) = outer;
        self.in_function = false;
        self.functions.push((id, body?));
        Ok(())
    }

    /// Whether this is `test "name"`, and not a name of the program's own.
    fn starts_test(&self) -> bool {
        let after = |distance: usize| self.tokens.get(self.at + distance).map(|token| &token.kind);
        matches!(after(1), Some(TokenKind::Text(_)))
            && after(2) == Some(&TokenKind::NewLine)
            && (after(3) == Some(&TokenKind::Indent)
                || self.headers.get("test", self.file).is_none())
    }

    /// `test "name"` and the lines under it, which are kept in `tests`.
    fn test(&mut self) -> Result<()> {
        let start = self.span();
        if self.blocks > 0 {
            let error = Diagnostic::new(
                Code::E0144,
                start,
                "A test can't be inside of another block.",
            );
            self.skip_definition();
            return self.error(
                error.fix("move it out to the start of a line, above or below this block."),
            );
        }
        self.advance();
        let name = self.span();
        let written = self.sources.text(name);
        self.advance();
        let outer = (
            std::mem::take(&mut self.values),
            std::mem::take(&mut self.stored),
        );
        self.checks = Some(0);
        let errors = self.errors.len();
        let body = self.block(start);
        let checks = self.checks.take();
        (self.values, self.stored) = outer;
        let body = body?;
        if checks == Some(0) && self.errors.len() == errors {
            let error = Diagnostic::new(Code::E0144, start.to(name), "This test checks nothing.");
            self.errors.push(
                error.fix("add a line that says what has to be true, such as: check 1 + 1 is 2"),
            );
        }
        self.tests.push(Statement {
            kind: StatementKind::Test {
                number: 0,
                name: written.trim_matches('"').to_string(),
                body,
            },
            span: start.to(name),
        });
        Ok(())
    }

    /// Whether this is `check value`. Outside of a test that may be a function
    /// of the program's own.
    fn starts_check(&self) -> bool {
        if self.next_is_store() {
            return false;
        }
        let is_known =
            self.stored.contains("check") || self.headers.get("check", self.file).is_some();
        let is_value = matches!(
            self.next_kind(),
            TokenKind::Name(_)
                | TokenKind::TypeName(_)
                | TokenKind::Text(_)
                | TokenKind::Whole(_)
                | TokenKind::Decimal(_)
                | TokenKind::Word(Word::Not | Word::True | Word::False)
        );
        self.checks.is_some() || (!is_known && is_value)
    }

    /// `check value`, `check call fails` or `check call fails with "reason"`.
    fn check(&mut self) -> Result<StatementKind> {
        let start = self.advance();
        let Some(checks) = &mut self.checks else {
            let error = Diagnostic::new(Code::E0144, start, "\"check\" only works in a test.");
            return self.error(error.fix(
                "write a line like: test \"what it shows\" above this, and indent this line under it.",
            ));
        };
        *checks += 1;
        if *self.kind() == TokenKind::NewLine {
            let error = Diagnostic::new(Code::E0144, start, "This doesn't say what to check.");
            return self
                .error(error.fix("write what has to be true after it, such as: check 1 + 1 is 2"));
        }
        let value = self.expression()?;
        if !self.eat_word(Word::Fails) {
            return Ok(StatementKind::Check(value));
        }
        let mut reason = None;
        if self.is_word(Word::With) {
            let word = self.advance();
            if *self.kind() == TokenKind::NewLine {
                let error = Diagnostic::new(Code::E0144, word, "The reason is missing here.");
                return self.error(
                    error.fix("write it after \"with\", between quotes, or leave out \"with\"."),
                );
            }
            reason = Some(self.expression()?);
        }
        Ok(StatementKind::CheckFails {
            call: value,
            reason,
        })
    }

    /// A statement that fits after the comma of an `if`.
    fn action(&mut self) -> Result<StatementKind> {
        let start = self.span();
        match self.kind() {
            TokenKind::Word(Word::Print) => {
                self.advance();
                Ok(StatementKind::Print(self.line_value()?))
            }
            TokenKind::Word(word @ (Word::Break | Word::Continue)) => {
                self.advance();
                if self.loops == 0 {
                    return self.error(Diagnostic::new(
                        Code::E0115,
                        start,
                        format!("\"{}\" only works inside a loop.", word.text()),
                    ));
                }
                if *word == Word::Break {
                    self.check_stays(*word, start)?;
                }
                Ok(match word {
                    Word::Break => StatementKind::Break,
                    _ => StatementKind::Continue,
                })
            }
            TokenKind::Word(Word::Return) if !self.next_is_store() => self.return_value(),
            TokenKind::Word(Word::Fail) if !self.next_is_store() => {
                self.check_stays(Word::Fail, start)?;
                self.advance();
                Ok(StatementKind::Fail(match self.kind() {
                    TokenKind::NewLine => None,
                    _ => Some(self.expression()?),
                }))
            }
            TokenKind::Name(name) if name == "check" && self.starts_check() => self.check(),
            TokenKind::Name(name) => match self.next_kind() {
                TokenKind::Symbol(Symbol::Equal | Symbol::Colon) => self.store(),
                _ => self.other_name(name),
            },
            _ if self.next_is_store() => {
                self.name("a value")?;
                Err(Reported)
            }
            _ => self.unused_value(),
        }
    }

    fn return_value(&mut self) -> Result<StatementKind> {
        let start = self.advance();
        if !self.in_function {
            return self.error(Diagnostic::new(
                Code::E0120,
                start,
                "\"return\" only works inside a function.",
            ));
        }
        self.check_stays(Word::Return, start)?;
        Ok(StatementKind::Return(match self.kind() {
            TokenKind::NewLine => None,
            _ => Some(self.line_value()?),
        }))
    }

    fn next_is_store(&self) -> bool {
        matches!(
            self.next_kind(),
            TokenKind::Symbol(Symbol::Equal | Symbol::Colon)
        )
    }

    fn store(&mut self) -> Result<StatementKind> {
        let name = self.name("a value")?;
        let written_type = match self.eat_symbol(Symbol::Colon) {
            true => Some(self.type_name()?),
            false => None,
        };
        self.name_stored(&name, written_type.as_ref());
        let is_function = self.values.contains_key(&name.text);
        if is_function
            && written_type.is_some()
            && self.headers.get(&name.text, self.file).is_some()
        {
            return self.error(headers::name_taken(&name.text, name.span));
        }
        if !self.eat_symbol(Symbol::Equal) {
            let span = self.span();
            let error = Diagnostic::new(
                Code::E0111,
                span,
                format!("{} needs a first value after its type.", name.text),
            );
            return self.error(error.fix(format!("add one: \"{}: ... = value\".", name.text)));
        }
        Ok(StatementKind::Store {
            name,
            written_type,
            value: self.line_value()?,
        })
    }

    /// Remembers how the function in a name is called, if it can have one.
    fn name_stored(&mut self, name: &Name, written: Option<&TypeName>) {
        self.stored.insert(name.text.clone());
        if let Some(written) = written {
            match &written.kind {
                TypeNameKind::Function(function) => {
                    let header = Rc::new(Header::of_value(name, function));
                    self.values.insert(name.text.clone(), header);
                }
                _ => {
                    self.values.remove(&name.text);
                }
            }
        }
    }

    /// The error for a call to a function that doesn't exist.
    fn unknown_function(&self, name: &str, span: Span) -> Diagnostic {
        if self.stored.contains(name) && Part::with(name).is_none() {
            let message = format!("{name} is a value, and nothing here says how to call it.");
            return Diagnostic::new(Code::E0218, span, message).fix(format!(
                "if it has a function, write its type where it gets its value: \"{name}: (function of Int returns Int)\"."
            ));
        }
        self.headers.unknown(name, span, self.sources)
    }

    /// A line that starts with a name but doesn't store into it.
    fn other_name(&mut self, name: &str) -> Result<StatementKind> {
        let start = self.span();
        let is_position = *self.next_kind() == TokenKind::Word(Word::At);
        // "remove[0] = 1" is a list of the program's own.
        let is_value = match self.next_kind() {
            TokenKind::Symbol(Symbol::Open | Symbol::OpenList) => !self.stored.contains(name),
            TokenKind::Symbol(_) => false,
            _ => true,
        };
        if name == "remove" && !is_position && is_value {
            return self.remove_value();
        }
        if matches!(name, "elif" | "elseif" | "elsif") {
            return self.error(
                Diagnostic::new(Code::E0117, start, format!("Flowt has no \"{name}\"."))
                    .fix("write \"else if\"."),
            );
        }
        if matches!(name, "let" | "var" | "const" | "set")
            && matches!(self.next_kind(), TokenKind::Name(_))
        {
            return self.error(
                Diagnostic::new(
                    Code::E0111,
                    start,
                    format!("Storing a value doesn't need \"{name}\"."),
                )
                .fix("leave it out: \"x = 5\"."),
            );
        }
        if matches!(name, "raise" | "throw")
            && !matches!(
                self.next_kind(),
                TokenKind::NewLine | TokenKind::Symbol(_) | TokenKind::Word(_)
            )
        {
            return self.error(
                Diagnostic::new(Code::E0111, start, format!("Flowt has no \"{name}\"."))
                    .fix("write \"fail\" and then the reason, as text."),
            );
        }
        if matches!(name, "def" | "function" | "func" | "fn" | "fun" | "sub")
            && matches!(self.next_kind(), TokenKind::Name(_))
        {
            let result = self.error(
                Diagnostic::new(
                    Code::E0122,
                    start,
                    format!("Functions start with \"to\", not \"{name}\"."),
                )
                .fix("write it like \"to area of width by height\"."),
            );
            self.skip_definition();
            return result;
        }
        if matches!(name, "class" | "struct" | "record" | "type" | "interface")
            && let TokenKind::Name(what) | TokenKind::TypeName(what) = self.next_kind()
        {
            let result = self.error(
                Diagnostic::new(
                    Code::E0127,
                    start,
                    format!("Flowt has no \"{name}\". A group of values is a \"thing\"."),
                )
                .fix(format!(
                    "write \"thing {what}\", with fields such as \"temp: Float\" under it."
                )),
            );
            self.skip_definition();
            return result;
        }
        self.unused_value()
    }

    /// `remove "hen" from changing seen`
    fn remove_value(&mut self) -> Result<StatementKind> {
        const FORM: &str = "write \"remove at 0 from changing list\" for a list, or \"remove value from changing set\" for a set.";
        let start = self.advance();
        let value = self.argument()?;
        if !self.eat_word(Word::From) || !self.eat_word(Word::Changing) {
            let message =
                "\"remove\" says what to take out, and then \"from changing\" and the set.";
            let error = Diagnostic::new(Code::E0121, self.span(), message);
            return self.error(error.fix(FORM));
        }
        let set = self.argument()?;
        Ok(StatementKind::Call(Expression {
            span: start.to(self.before()),
            kind: ExpressionKind::Call {
                function: Function::RemoveValue,
                arguments: vec![value, set],
            },
        }))
    }

    /// A value at the start of a line. It is a call, or a place to store into.
    fn unused_value(&mut self) -> Result<StatementKind> {
        let errors = self.errors.len();
        let is_name = matches!(self.kind(), TokenKind::Name(_));
        let value = self.line_value()?;
        if let ExpressionKind::Give(given) = &value.kind {
            let given = self.sources.text(given.span);
            let error = Diagnostic::new(
                Code::E0111,
                value.span,
                format!("This gives {given} away, but nothing here takes it."),
            );
            return self.error(error.fix(format!(
                "name the function that takes it first, like \"archive give {given}\"."
            )));
        }
        let is_place = matches!(
            value.kind,
            ExpressionKind::Field(..) | ExpressionKind::Item(..)
        );
        if is_place && self.eat_symbol(Symbol::Equal) {
            return Ok(StatementKind::StoreInto {
                place: value,
                value: self.line_value()?,
            });
        }
        let called = match &value.kind {
            ExpressionKind::Otherwise(otherwise) => &otherwise.value,
            _ => &value,
        };
        let is_call = matches!(
            called.kind,
            ExpressionKind::Call {
                function: Function::Defined(_) | Function::Add | Function::Remove,
                ..
            } | ExpressionKind::CallValue { .. }
        );
        if is_name && is_call {
            return Ok(StatementKind::Call(value));
        }
        self.end_of_line()?;
        if self.errors.len() > errors {
            return Err(Reported);
        }
        if let ExpressionKind::Name(name) = &value.kind
            && !self.stored.contains(name)
            && let Some(header) = self.headers.get(name, self.file)
            && let Some(first) = header.parameters.first()
        {
            return self.error(header.unfinished(first, value.span));
        }
        if let ExpressionKind::Name(name) = &value.kind
            && !self.stored.contains(name)
            && matches!(
                &name[..],
                "exit" | "quit" | "stop" | "halt" | "die" | "abort" | "end"
            )
        {
            let error = Diagnostic::new(
                Code::E0218,
                value.span,
                format!("There is no function called {name}."),
            );
            return self.error(error.fix(
                "a program ends after its last line. To end it earlier, write \"fail\" and the reason, and \"return\" in a function.",
            ));
        }
        if let Some(last) = last_of_call(&value) {
            let math = self.sources.text(last.to(value.span));
            let error = does_nothing(value.span, self.in_function);
            return self.error(error.fix(format!("put ( ) around \"{math}\" if it is one value.")));
        }
        self.error(does_nothing(value.span, self.in_function))
    }

    fn if_statement(&mut self) -> Result<StatementKind> {
        let mut branches = Vec::new();
        let mut start = self.advance();
        loop {
            let condition = self.expression()?;
            if branches.is_empty() && self.eat_symbol(Symbol::Comma) {
                let body = self.comma_action()?;
                branches.push(Branch {
                    start,
                    condition,
                    body,
                });
                return Ok(StatementKind::If {
                    branches,
                    last_else: None,
                });
            }
            let body = self.block(start)?;
            branches.push(Branch {
                start,
                condition,
                body,
            });
            if !self.is_word(Word::Else) {
                return Ok(StatementKind::If {
                    branches,
                    last_else: None,
                });
            }
            start = self.advance();
            if !self.eat_word(Word::If) {
                break;
            }
        }
        let body = self.block(start)?;
        Ok(StatementKind::If {
            branches,
            last_else: Some(Else { start, body }),
        })
    }

    /// `match payment`, with a block for every shape under it.
    fn match_statement(&mut self) -> Result<StatementKind> {
        const FORM: &str = "write each shape on its own line under it, like \"Cash\", with what to do for it under that.";
        let start = self.advance();
        let value = self.expression();
        let value = value.and_then(|value| self.end_of_line().map(|()| value));
        let value = value.inspect_err(|_| {
            // Without it, the lines under it mean nothing.
            self.skip_definition();
        })?;
        if *self.kind() != TokenKind::Indent {
            let error = Diagnostic::new(
                Code::E0136,
                start,
                "This \"match\" has no shapes: nothing is indented under it.",
            );
            return self.error(error.fix(FORM));
        }
        self.advance();
        let mut arms = Vec::new();
        let mut last_else = None;
        let mut failed = false;
        while !matches!(self.kind(), TokenKind::Outdent | TokenKind::End) {
            let line = self.at;
            let arm = match self.is_word(Word::Else) {
                true => {
                    let start = self.advance();
                    let body = self.arm_body(start);
                    body.map(|body| last_else = Some(Else { start, body }))
                }
                false if last_else.is_some() => {
                    let error = Diagnostic::new(
                        Code::E0136,
                        self.span(),
                        "The \"else\" above stands for all other shapes, so nothing can come after it.",
                    );
                    self.error(error.fix("move this above the \"else\"."))
                }
                false => self.arm().map(|arm| arms.push(arm)),
            };
            if arm.is_err() {
                failed = true;
                self.recover(line, false);
            }
        }
        if *self.kind() == TokenKind::Outdent {
            self.advance();
        }
        match failed {
            true => Err(Reported),
            false => Ok(StatementKind::Match {
                value,
                arms,
                last_else,
            }),
        }
    }

    /// `Cash or Card` and what is under it.
    fn arm(&mut self) -> Result<Arm> {
        let start = self.span();
        let mut shapes = Vec::new();
        loop {
            let span = self.span();
            let text = match self.kind() {
                TokenKind::TypeName(name) => name.clone(),
                _ => {
                    let error = Diagnostic::new(
                        Code::E0136,
                        span,
                        "Each line under \"match\" is a shape of the choice, or \"else\".",
                    );
                    return self.error(error.fix(
                        "write the name of a shape here. To compare with a value, use \"if\".",
                    ));
                }
            };
            self.advance();
            shapes.push(Name { text, span });
            if self.is_symbol(Symbol::Open) {
                let error = Diagnostic::new(
                    Code::E0136,
                    self.span(),
                    "Only the name of the shape goes here.",
                );
                return self.error(error.fix(
                    "leave out the parentheses. The fields can be used in the lines under it.",
                ));
            }
            if !self.eat_word(Word::Or) {
                break;
            }
        }
        let start = start.to(self.before());
        let body = self.arm_body(start)?;
        Ok(Arm {
            start,
            shapes,
            body,
        })
    }

    /// One action after a comma, or a block.
    fn arm_body(&mut self, start: Span) -> Result<Block> {
        match self.eat_symbol(Symbol::Comma) {
            true => self.comma_action(),
            false => self.block(start),
        }
    }

    /// `constant tax = 0.13`
    fn constant(&mut self, is_public: bool) -> Result<()> {
        let start = self.advance();
        if self.depth > 0 || self.in_function {
            let error = Diagnostic::new(
                Code::E0137,
                start,
                "Constants can't be inside another block.",
            );
            return self.error(error.fix("move it out to the start of a line."));
        }
        let name = self.name("a constant")?;
        let written_type = match self.eat_symbol(Symbol::Colon) {
            true => Some(self.type_name()?),
            false => None,
        };
        if !self.eat_symbol(Symbol::Equal) {
            let error = Diagnostic::new(
                Code::E0137,
                self.span(),
                "A constant gets its value where it is defined.",
            );
            return self.error(error.fix("write it like \"constant tax = 0.13\"."));
        }
        let value = self.expression()?;
        self.end_of_line()?;
        self.constants.push(Constant {
            is_public,
            name,
            written_type,
            value,
        });
        Ok(())
    }

    fn comma_action(&mut self) -> Result<Block> {
        let start = self.span();
        match self.kind() {
            TokenKind::NewLine => {
                return self.error(
                    Diagnostic::new(
                        Code::E0116,
                        self.before(),
                        "Nothing follows this comma on the same line.",
                    )
                    .fix("remove the comma, or put the action after it."),
                );
            }
            TokenKind::Word(word @ (Word::If | Word::For | Word::While)) => {
                return self.error(
                    Diagnostic::new(
                        Code::E0116,
                        start,
                        format!(
                            "Only one simple action fits after the comma, and \"{}\" starts a block.",
                            word.text()
                        ),
                    )
                    .fix("remove the comma and indent the rest under this line."),
                );
            }
            _ => {}
        }
        self.after_comma = true;
        let kind = self.action();
        self.after_comma = false;
        let kind = kind?;
        let span = start.to(self.before());
        self.end_of_line()?;
        Ok(Block {
            statements: vec![Statement { kind, span }],
        })
    }

    fn for_statement(&mut self, is_parallel: bool) -> Result<StatementKind> {
        let start = self.advance();
        let mut name = self.name("the loop's value")?;
        let mut at = None;
        if self.eat_symbol(Symbol::Comma) {
            at = Some(name);
            name = self.name("the loop's value")?;
        }
        if at.is_some() && self.is_symbol(Symbol::Comma) {
            let span = self.span();
            let error = Diagnostic::new(Code::E0111, span, "A loop has one name or two.");
            return self.error(error.fix(
                "leave out the others. With two, the first is the position and the second what is there.",
            ));
        }
        if !self.eat_word(Word::In) {
            let span = self.span();
            return self.error(
                Diagnostic::new(
                    Code::E0111,
                    span,
                    "\"in\" is missing between the name and what the loop goes through.",
                )
                .fix(format!("write \"for {} in 1 to 10\".", name.text)),
            );
        }
        let from = self.expression()?;
        if !self.eat_word(Word::To) {
            return Ok(StatementKind::ForEach {
                at,
                name,
                list: from,
                body: self.loop_block(start, is_parallel)?,
                is_parallel,
            });
        }
        let to = self.expression()?;
        let body = self.loop_block(start, is_parallel);
        if let Some(at) = at {
            let message = "A range only gives one number at a time, so it needs one name.";
            let error = Diagnostic::new(Code::E0111, at.span, message);
            self.errors.push(error.fix("leave out the first name."));
            return Err(Reported);
        }
        Ok(StatementKind::For {
            name,
            from,
            to,
            body: body?,
            is_parallel,
        })
    }

    fn loop_block(&mut self, start: Span, is_parallel: bool) -> Result<Block> {
        let outer = self.parallel;
        if is_parallel {
            self.parallel = Some(self.loops);
        }
        self.loops += 1;
        let body = self.block(start);
        self.loops -= 1;
        self.parallel = outer;
        body
    }

    /// Reports a line that would leave a parallel loop. A `break` can still
    /// leave a loop inside of it.
    fn check_stays(&mut self, word: Word, span: Span) -> Result<()> {
        let leaves = match word {
            Word::Break => self.parallel.is_some_and(|loops| self.loops == loops + 1),
            _ => self.parallel.is_some(),
        };
        if !leaves {
            return Ok(());
        }
        let message = format!(
            "\"{}\" would leave this \"parallel\" loop, and its other rounds may be running already.",
            word.text()
        );
        self.error(
            Diagnostic::new(Code::E0141, span, message)
                .fix("use \"continue\" to end only this round, or leave out \"parallel\"."),
        )
    }

    fn while_statement(&mut self) -> Result<StatementKind> {
        let start = self.advance();
        let condition = self.expression()?;
        self.loops += 1;
        let body = self.block(start);
        self.loops -= 1;
        Ok(StatementKind::While {
            condition,
            body: body?,
        })
    }

    /// The block under a line that starts with `opener`.
    fn block(&mut self, opener: Span) -> Result<Block> {
        if self.is_symbol(Symbol::Comma) {
            let span = self.span();
            return self.error(
                Diagnostic::new(
                    Code::E0116,
                    span,
                    "Only a plain \"if\" can have its action on the same line.",
                )
                .fix("remove the comma and indent the action on the next line."),
            );
        }
        self.end_of_line()?;
        if *self.kind() != TokenKind::Indent {
            return self.error(
                Diagnostic::new(
                    Code::E0113,
                    opener,
                    format!(
                        "This \"{}\" has no block: nothing is indented under it.",
                        self.sources.text(opener)
                    ),
                )
                .fix("indent the lines that belong to it by 4 spaces."),
            );
        }
        self.advance();
        self.blocks += 1;
        let body = self.nested(|parser| Ok(parser.statements()));
        self.blocks -= 1;
        let body = body?;
        if *self.kind() == TokenKind::Outdent {
            self.advance();
        }
        Ok(body)
    }

    /// Whether the line ended with a block after `otherwise`.
    fn ended_with_block(&self) -> bool {
        self.at > 0 && self.tokens[self.at - 1].kind == TokenKind::Outdent
    }

    /// The last token of an action, without any block under it.
    fn end_of_action(&self) -> Span {
        match self.block_word {
            Some(word) if self.ended_with_block() => word,
            _ => self.before(),
        }
    }

    fn end_of_line(&mut self) -> Result<()> {
        if self.ended_with_block() {
            return Ok(());
        }
        if self.kind() == &TokenKind::NewLine {
            self.advance();
            return Ok(());
        }
        let error = self.left_over("the line");
        self.error(error)
    }

    /// The error for a token after something that was already complete.
    fn left_over(&self, complete: &str) -> Diagnostic {
        let span = self.span();
        match self.kind() {
            TokenKind::Word(word) if word.is_connector() => self.stray_connector(*word),
            TokenKind::Symbol(Symbol::Colon) => {
                Diagnostic::new(Code::E0111, span, "This colon doesn't belong here.")
                    .fix("leave it out. Indentation alone marks a block.")
                    .edit(Edit::Write(span, String::new()))
            }
            TokenKind::Symbol(Symbol::Equal) => Diagnostic::new(
                Code::E0111,
                span,
                "= only stores a value, so it can't be used to compare.",
            )
            .fix("write \"is\" to compare."),
            TokenKind::Word(Word::Else) => {
                Diagnostic::new(Code::E0130, span, "\"else\" only goes with \"if\".")
                    .fix("write \"otherwise\" for a value to use instead.")
            }
            TokenKind::Name(name) if name == "then" => {
                Diagnostic::new(Code::E0111, span, "Flowt has no \"then\".").fix("leave it out.")
            }
            _ if self.unknown_before().is_some() => self.unknown_before().expect("just checked"),
            _ => match self.function_before() {
                Some(header) => self.wrong_connector(header, header.first_connector()),
                None if self.calls_unknown() => {
                    let before = self.before();
                    self.unknown_function(self.sources.text(before), before)
                }
                None => Diagnostic::new(
                    Code::E0111,
                    span,
                    format!(
                        "{} doesn't belong here: {complete} was already complete before it.",
                        self.sources.text(span)
                    ),
                ),
            },
        }
    }

    /// Whether the bracket that this is in ends later on the same line.
    fn closes_later(&self) -> bool {
        let mut open = 0;
        for token in &self.tokens[self.at..] {
            match token.kind {
                TokenKind::Symbol(Symbol::Open) => open += 1,
                TokenKind::Symbol(Symbol::Close) if open == 0 => return true,
                TokenKind::Symbol(Symbol::Close) => open -= 1,
                TokenKind::NewLine | TokenKind::End => return false,
                _ => {}
            }
        }
        false
    }

    /// Whether this is a value after a name that nothing has, as in
    /// `page_file "index.html"`.
    fn calls_unknown(&self) -> bool {
        let is_value = matches!(
            self.kind(),
            TokenKind::Name(_)
                | TokenKind::TypeName(_)
                | TokenKind::Text(_)
                | TokenKind::Whole(_)
                | TokenKind::Decimal(_)
                | TokenKind::Word(Word::True | Word::False | Word::Changing | Word::Give)
        );
        let before = self.at.checked_sub(1).map(|at| &self.tokens[at].kind);
        let is_unknown =
            matches!(before, Some(TokenKind::Name(name)) if !self.stored.contains(name));
        is_value && is_unknown
    }

    /// The error for a library function without its `use`, if that is what the
    /// token before this one is.
    fn unknown_before(&self) -> Option<Diagnostic> {
        let before = &self.tokens[self.at.checked_sub(1)?];
        match &before.kind {
            TokenKind::Name(name) if self.headers.get(name, self.file).is_none() => {
                Part::with(name)?;
                Some(self.headers.unknown(name, before.span, self.sources))
            }
            _ => None,
        }
    }

    /// Whether the token before this one is a name that nothing has.
    fn is_unknown_before(&self) -> bool {
        let before = &self.tokens[self.at.saturating_sub(1)];
        matches!(&before.kind, TokenKind::Name(name)
            if self.headers.get(name, self.file).is_none() && !self.stored.contains(name))
    }

    /// The function whose name is the token before this one.
    fn function_before(&self) -> Option<&'a Header> {
        match &self.tokens[self.at.checked_sub(1)?].kind {
            TokenKind::Name(name) => self.headers.get(name, self.file),
            _ => None,
        }
    }

    /// A connector where a line should have ended.
    /// In `count of words of line`, "words" is a call too. This is the error if
    /// only the library knows it and the program doesn't use that part.
    fn library_call_before(&self) -> Option<Diagnostic> {
        let before = &self.tokens[self.at.saturating_sub(1)];
        let TokenKind::Name(name) = &before.kind else {
            return None;
        };
        let is_known = self.headers.get(name, self.file).is_some() || self.stored.contains(name);
        let is_call = matches!(self.kind(), TokenKind::Word(word) if word.is_connector());
        (is_call && !is_known && Part::with(name).is_some())
            .then(|| self.headers.unknown(name, before.span, self.sources))
    }

    fn stray_connector(&self, word: Word) -> Diagnostic {
        let span = self.span();
        let before = &self.tokens[self.at.saturating_sub(1)];
        if word == Word::With && self.chooses_decimals() {
            let end = self.tokens[self.at + 2].span;
            let value = self.sources.text(match &self.tokens[..self.at] {
                [.., word, minus, _]
                    if minus.kind == TokenKind::Symbol(Symbol::Minus)
                        && matches!(word.kind, TokenKind::Word(_) | TokenKind::NewLine) =>
                {
                    minus.span.to(before.span)
                }
                _ => before.span,
            });
            let choice = self.sources.text(span.to(end));
            let error = Diagnostic::new(
                Code::E0125,
                span.to(end),
                "Choosing the decimals only works inside {} in text.",
            );
            return error.fix(format!("write \"{{{value} {choice}}}\" with its quotes."));
        }
        if let Some(error) = self.library_call_before() {
            return error;
        }
        if word == Word::To {
            return Diagnostic::new(
                Code::E0111,
                span,
                "A range such as \"1 to 10\" only works in \"for\".",
            );
        }
        if word == Word::In {
            let error = Diagnostic::new(
                Code::E0111,
                span,
                "\"in\" needs an \"is\" before it to look for a value.",
            );
            return error.fix("write \"is in\", or \"is not in\".");
        }
        // In `double of x by 3`, x belongs to the call before it.
        let is_connector =
            |token: &Token| matches!(token.kind, TokenKind::Word(word) if word.is_connector());
        let is_argument = match &self.tokens[..self.at] {
            [.., first, _, _, _] if first.kind == TokenKind::Word(Word::For) => false,
            [.., word, _] => is_connector(word),
            _ => false,
        };
        if let TokenKind::Name(name) = &before.kind
            && !is_argument
        {
            return match self.headers.get(name, self.file) {
                Some(header) => self.wrong_connector(header, header.first_connector()),
                None => match self.values.get(name) {
                    Some(header) => self.wrong_connector(header, header.first_connector()),
                    None => self.unknown_function(name, before.span),
                },
            };
        }
        Diagnostic::new(
            Code::E0111,
            span,
            format!("\"{}\" doesn't belong here.", word.text()),
        )
    }

    /// Whether this is `with 2 decimals`, looking only at the tokens.
    fn chooses_decimals(&self) -> bool {
        let after = |distance: usize| self.tokens.get(self.at + distance).map(|token| &token.kind);
        matches!(after(1), Some(TokenKind::Whole(_)))
            && matches!(after(2), Some(TokenKind::Name(name)) if name == "decimals" || name == "decimal")
    }

    /// Another word where a call needs `connector`.
    fn wrong_connector(&self, header: &Header, connector: Option<Word>) -> Diagnostic {
        if let Some(error) = self.library_call_before() {
            return error;
        }
        let expected = match connector {
            Some(connector) => format!("\"{}\"", connector.text()),
            None => "a value".into(),
        };
        let error = Diagnostic::new(
            Code::E0121,
            self.span(),
            format!(
                "{} is written \"{}\", so {expected} should come here.",
                header.name,
                header.pattern()
            ),
        );
        match self.kind() {
            TokenKind::Symbol(
                Symbol::Plus
                | Symbol::Minus
                | Symbol::Star
                | Symbol::Slash
                | Symbol::SlashSlash
                | Symbol::Percent
                | Symbol::Less
                | Symbol::LessEqual
                | Symbol::Greater
                | Symbol::GreaterEqual,
            )
            | TokenKind::Word(Word::Is | Word::And | Word::Or) => {
                error.fix("put ( ) around a value that has to be worked out first.")
            }
            TokenKind::Word(Word::Otherwise) => {
                error.fix("put ( ) around the value together with its \"otherwise\".")
            }
            _ => error,
        }
    }

    // Names

    /// A name being given to something new.
    fn name(&mut self, what: &str) -> Result<Name> {
        let span = self.span();
        match self.kind() {
            TokenKind::Name(name) => {
                let header = self.headers.get(name, self.file);
                if header.is_some_and(|header| header.keeps_name(self.sources)) {
                    return self.error(headers::name_taken(name, span));
                }
                self.advance();
                self.stored.insert(name.clone());
                Ok(Name {
                    text: name.clone(),
                    span,
                })
            }
            TokenKind::Word(word) => self.error(headers::reserved(*word, span, what)),
            TokenKind::TypeName(name) => self.error(headers::capital_letter(name, span)),
            _ => self.error(Diagnostic::new(
                Code::E0111,
                span,
                format!("A name for {what} is missing here."),
            )),
        }
    }

    fn type_name(&mut self) -> Result<TypeName> {
        headers::read_type(self.tokens, &mut self.at, Code::E0111, "the colon")
            .or_else(|error| self.error(error))
    }

    // Expressions, loosest operator first

    fn expression(&mut self) -> Result<Expression> {
        self.nested(|parser| parser.otherwise(false))
    }

    /// What a line stores, prints, returns or calls. Only there can the line
    /// leave after `otherwise`.
    fn line_value(&mut self) -> Result<Expression> {
        self.nested(|parser| parser.otherwise(true))
    }

    fn otherwise(&mut self, can_leave: bool) -> Result<Expression> {
        let value = self.or()?;
        if !self.is_word(Word::Otherwise) {
            return Ok(value);
        }
        let word = self.advance();
        let start = self.span();
        let is_block = *self.kind() == TokenKind::NewLine;
        let leaves = matches!(
            self.kind(),
            TokenKind::Word(Word::Return | Word::Break | Word::Continue | Word::Fail)
        );
        if (is_block || leaves) && !can_leave {
            return self.error(
                Diagnostic::new(
                    Code::E0130,
                    if is_block { word } else { start },
                    "Only a value can come after \"otherwise\" here.",
                )
                .fix("store this in a name on a line of its own first. That line can leave."),
            );
        }
        if is_block && self.after_comma {
            return self.error(
                Diagnostic::new(
                    Code::E0116,
                    word,
                    "Only one simple action fits after the comma, and this \"otherwise\" starts a block.",
                )
                .fix("remove the comma and indent the rest under this line."),
            );
        }
        let (instead, end) = if is_block {
            let block = self.block(word)?;
            self.block_word = Some(word);
            (Instead::Block(block), word)
        } else if leaves {
            let kind = self.action()?;
            let end = self.end_of_action();
            let span = start.to(end);
            let statements = vec![Statement { kind, span }];
            (Instead::Block(Block { statements }), end)
        } else {
            self.check_instead(start)?;
            let value = self.nested(|parser| parser.otherwise(can_leave))?;
            let end = value.span;
            (Instead::Value(value), end)
        };
        Ok(Expression {
            span: value.span.to(end),
            kind: ExpressionKind::Otherwise(Box::new(Otherwise {
                value,
                word,
                instead,
            })),
        })
    }

    /// Rejects an action after `otherwise` that doesn't leave.
    fn check_instead(&mut self, start: Span) -> Result<()> {
        let is_action = match self.kind() {
            TokenKind::Word(Word::Print | Word::If | Word::For | Word::While) => true,
            TokenKind::Name(_) => self.next_is_store(),
            _ => false,
        };
        if !is_action {
            return Ok(());
        }
        self.error(
            Diagnostic::new(
                Code::E0130,
                start,
                "On the same line, only a value or one of \"return\", \"break\", \"continue\" and \"fail\" can come after \"otherwise\".",
            )
            .fix("put this on its own line under it, indented by 4 spaces."),
        )
    }

    fn or(&mut self) -> Result<Expression> {
        self.chain(Self::and, |parser| {
            parser.eat_word(Word::Or).then_some(Operator::Or)
        })
    }

    fn and(&mut self) -> Result<Expression> {
        self.chain(Self::not, |parser| {
            parser.eat_word(Word::And).then_some(Operator::And)
        })
    }

    fn not(&mut self) -> Result<Expression> {
        if !self.is_word(Word::Not) {
            return self.comparison();
        }
        let start = self.advance();
        let value = self.nested(Self::not)?;
        Ok(Expression {
            span: start.to(value.span),
            kind: ExpressionKind::Not(Box::new(value)),
        })
    }

    fn comparison(&mut self) -> Result<Expression> {
        let left = self.sum()?;
        let Some(operator) = self.compare_operator() else {
            return Ok(left);
        };
        let right = self.sum()?;
        let span = self.span();
        if self.compare_operator().is_some() {
            return self.error(
                Diagnostic::new(Code::E0112, span, "Comparisons can't follow each other.")
                    .fix("compare two values at a time and join them: \"a < b and b < c\"."),
            );
        }
        Ok(binary(operator, left, right))
    }

    fn compare_operator(&mut self) -> Option<Operator> {
        let span = self.span();
        let operator = match self.kind() {
            TokenKind::Word(Word::Is) => {
                self.advance();
                let is_not = self.eat_word(Word::Not);
                let is_in = self.eat_word(Word::In);
                return Some(match (is_in, is_not) {
                    (true, true) => Operator::IsNotIn,
                    (true, false) => Operator::IsIn,
                    (false, true) => Operator::Compare(Compare::IsNot),
                    (false, false) => Operator::Compare(Compare::Is),
                });
            }
            TokenKind::Symbol(Symbol::EqualEqual) => {
                self.errors.push(
                    Diagnostic::new(
                        Code::E0108,
                        span,
                        "Flowt compares with a word: = only ever stores a value.",
                    )
                    .fix("write \"is\" instead of \"==\".")
                    .edit(Edit::Write(span, "is".into())),
                );
                Compare::Is
            }
            TokenKind::Symbol(Symbol::NotEqual) => {
                self.errors.push(
                    Diagnostic::new(
                        Code::E0108,
                        span,
                        "Flowt compares with words: = only ever stores a value.",
                    )
                    .fix("write \"is not\" instead of \"!=\".")
                    .edit(Edit::Write(span, "is not".into())),
                );
                Compare::IsNot
            }
            TokenKind::Symbol(Symbol::Less) => Compare::Less,
            TokenKind::Symbol(Symbol::LessEqual) => Compare::LessEqual,
            TokenKind::Symbol(Symbol::Greater) => Compare::Greater,
            TokenKind::Symbol(Symbol::GreaterEqual) => Compare::GreaterEqual,
            _ => return None,
        };
        self.advance();
        Some(Operator::Compare(operator))
    }

    fn sum(&mut self) -> Result<Expression> {
        self.chain(Self::product, Self::plus_or_minus)
    }

    fn product(&mut self) -> Result<Expression> {
        self.chain(
            |parser| parser.negative(Self::value),
            Self::times_or_divided,
        )
    }

    /// What goes before another connector of a call. That ends it, so math needs
    /// no parentheses there. Calls inside it still do.
    fn argument_in_middle(&mut self) -> Result<Expression> {
        let product = |parser: &mut Self| {
            parser.chain(
                |parser| parser.negative(Self::argument),
                Self::times_or_divided,
            )
        };
        self.nested(|parser| {
            let outer = parser.middle.replace(parser.depth);
            let value = parser.chain(product, Self::plus_or_minus);
            parser.middle = outer;
            value
        })
    }

    fn plus_or_minus(&mut self) -> Option<Operator> {
        let math = match self.kind() {
            TokenKind::Symbol(Symbol::Plus) => Math::Add,
            TokenKind::Symbol(Symbol::Minus) => Math::Subtract,
            _ => return None,
        };
        self.advance();
        Some(Operator::Math(math))
    }

    fn times_or_divided(&mut self) -> Option<Operator> {
        let math = match self.kind() {
            TokenKind::Symbol(Symbol::Star) => Math::Multiply,
            TokenKind::Symbol(Symbol::Slash) => Math::Divide,
            TokenKind::Symbol(Symbol::SlashSlash) => Math::WholeDivide,
            TokenKind::Symbol(Symbol::Percent) => Math::Remainder,
            _ => return None,
        };
        self.advance();
        Some(Operator::Math(math))
    }

    /// Operators of one level, worked out left to right.
    fn chain(
        &mut self,
        operand: fn(&mut Self) -> Result<Expression>,
        operator: fn(&mut Self) -> Option<Operator>,
    ) -> Result<Expression> {
        let mut left = operand(self)?;
        for _ in 0..LONGEST {
            let start = self.span();
            let Some(operator) = operator(self) else {
                return Ok(left);
            };
            let right = operand(self)?;
            if matches!(operator, Operator::Math(_)) {
                self.check_calls_itself(&left, start, &right);
            }
            left = binary(operator, left, right);
        }
        self.error(
            Diagnostic::new(
                Code::E0118,
                left.span,
                "This calculation is too long to follow.",
            )
            .fix("store parts of it in names first."),
        )
    }

    /// `n * factorial of n - 1` in `factorial` was meant to be about `n - 1`. As it
    /// is written, it calls itself with the same `n` again and again.
    fn check_calls_itself(&mut self, left: &Expression, sign: Span, right: &Expression) {
        let mut call = left;
        while let ExpressionKind::Binary { right, .. } = &call.kind {
            call = right;
        }
        let ExpressionKind::Call {
            function: Function::Defined(id),
            arguments,
        } = &call.kind
        else {
            return;
        };
        let Some(last) = arguments.last().filter(|_| self.function == Some(*id)) else {
            return;
        };
        let header = self.headers.defined(*id);
        let is_same = |(value, parameter): (&Expression, &Parameter)| {
            parameter.mode == Mode::Look
                && matches!(&value.kind, ExpressionKind::Name(name) if *name == parameter.name)
        };
        let has_own = self.sources.text(call.span).starts_with('(');
        if has_own || !arguments.iter().zip(&header.parameters).all(is_same) {
            return;
        }
        let (whole, math) = (call.span.to(right.span), last.span.to(right.span));
        let source = |span: Span| self.sources.text(span);
        let start = Span {
            end: last.span.start,
            ..call.span
        };
        let own = format!("{}({})", source(start), source(math));
        let other = format!("({}) {}", source(call.span), source(sign.to(right.span)));
        let message = format!(
            "This calls {} with the same values again, and only then does the math after it.",
            header.name
        );
        let error = Diagnostic::new(Code::E0145, whole, message)
            .fix(format!("write \"{own}\", or \"{other}\" if that is meant."))
            .edit(Edit::Write(whole, own));
        self.errors.push(error);
    }

    fn negative(&mut self, value: fn(&mut Self) -> Result<Expression>) -> Result<Expression> {
        if !self.is_symbol(Symbol::Minus) {
            return value(self);
        }
        if let Some(number) = self.negative_number() {
            return Ok(number);
        }
        let start = self.advance();
        let value = self.nested(|parser| parser.negative(value))?;
        Ok(Expression {
            span: start.to(value.span),
            kind: ExpressionKind::Negate(Box::new(value)),
        })
    }

    /// A minus sign directly followed by digits is one number, which is the
    /// only way to write the smallest `Int`.
    fn negative_number(&mut self) -> Option<Expression> {
        let kind = match (self.kind(), self.next_kind()) {
            (TokenKind::Symbol(Symbol::Minus), TokenKind::Whole(n)) => ExpressionKind::Whole(-n),
            (TokenKind::Symbol(Symbol::Minus), TokenKind::Decimal(n)) => {
                ExpressionKind::Decimal(-n)
            }
            _ => return None,
        };
        let start = self.advance();
        let end = self.advance();
        Some(Expression {
            kind,
            span: start.to(end),
        })
    }

    fn value(&mut self) -> Result<Expression> {
        if self.is_word(Word::Give) {
            return self.nested(Self::give);
        }
        if self.is_conversion() {
            return self.conversion();
        }
        match self.call_header() {
            Some(header) => self.call(&header),
            None => self.single_value(),
        }
    }

    /// Whether this is `Float of`.
    fn is_conversion(&self) -> bool {
        matches!(self.kind(), TokenKind::TypeName(_))
            && *self.next_kind() == TokenKind::Word(Word::Of)
    }

    fn conversion(&mut self) -> Result<Expression> {
        let start = self.advance();
        self.advance();
        let value = self.argument()?;
        Ok(Expression {
            span: start.to(value.span),
            kind: ExpressionKind::Convert {
                to: Name {
                    text: self.sources.text(start).to_string(),
                    span: start,
                },
                value: Box::new(value),
            },
        })
    }

    /// The function that is called here, if the next tokens start a call.
    fn call_header(&self) -> Option<Rc<Header>> {
        // `Int from line` is a call too.
        let (TokenKind::Name(name) | TokenKind::TypeName(name)) = self.kind() else {
            return None;
        };
        let value = self.values.get(name).cloned();
        let header = value.or_else(|| self.headers.get_shared(name, self.file).cloned())?;
        if self.stored.contains(name) && header.owns_name() && !header.keeps_name(self.sources) {
            return None;
        }
        let is_own = matches!(header.function, Function::Defined(_)) && header.foreign.is_none();
        let starts = match header.first_connector() {
            Some(connector) => *self.next_kind() == TokenKind::Word(connector),
            // Its name alone is the function itself, as a value.
            None if is_own && !header.parameters.is_empty() => match self.next_kind() {
                TokenKind::NewLine | TokenKind::End => false,
                TokenKind::Symbol(Symbol::Close | Symbol::CloseList | Symbol::Comma) => false,
                TokenKind::Word(word) => {
                    !word.is_connector()
                        && !matches!(word, Word::Is | Word::And | Word::Or | Word::Otherwise)
                }
                _ => true,
            },
            None => true,
        };
        starts.then_some(header)
    }

    fn call(&mut self, header: &Header) -> Result<Expression> {
        let start = self.span();
        if header.function == Function::Broken {
            return Err(Reported);
        }
        if header.foreign.is_some() {
            match &mut self.calls_c {
                Some(calls_c) => *calls_c = true,
                None => {
                    let message = format!(
                        "{} is a function in C, where Flowt can't check what happens. So it can only be called under \"unsafe\".",
                        header.name
                    );
                    let error = Diagnostic::new(Code::E0142, start, message);
                    return self.error(error.fix(
                        "write a line with only \"unsafe\" above this one, and indent this one under it.",
                    ));
                }
            }
        }
        self.advance();
        let mut arguments = Vec::new();
        for (at, parameter) in header.parameters.iter().enumerate() {
            let ended = matches!(
                self.kind(),
                TokenKind::NewLine
                    | TokenKind::End
                    | TokenKind::Symbol(Symbol::Close | Symbol::CloseList | Symbol::Comma)
            );
            if ended {
                return self.error(header.unfinished(parameter, self.before()));
            }
            if let Some(connector) = parameter.connector
                && !self.eat_word(connector)
            {
                return self.error(self.wrong_connector(header, Some(connector)));
            }
            self.check_mode(header, parameter)?;
            arguments.push(match at + 1 < header.parameters.len() {
                true => self.argument_in_middle()?,
                false => self.argument()?,
            });
        }
        let call = Expression {
            span: start.to(self.before()),
            kind: match header.function {
                Function::Value => ExpressionKind::CallValue {
                    name: Name {
                        text: header.name.clone(),
                        span: start,
                    },
                    modes: header.parameters.iter().map(|p| p.mode).collect(),
                    arguments,
                },
                function => ExpressionKind::Call {
                    function,
                    arguments,
                },
            },
        };
        match header.parameters.is_empty() {
            true => self.after_value(call),
            // The last argument already took what comes after it.
            false => Ok(call),
        }
    }

    /// Reads `changing`, which a call has exactly where the function does.
    fn check_mode(&mut self, header: &Header, parameter: &Parameter) -> Result<()> {
        let name = &header.name;
        let span = self.span();
        let is_changing = self.eat_word(Word::Changing);
        let value = self.sources.text(self.span());
        let (message, fix) = match parameter.mode {
            Mode::Change if is_changing => return Ok(()),
            Mode::Change => (
                format!(
                    "{name} changes what comes here, and Flowt always says so with the word \"changing\"."
                ),
                match self.is_word(Word::Give) {
                    true => "write \"changing\" instead of \"give\".".to_string(),
                    false => format!("write \"changing\" before {value}."),
                },
            ),
            _ if !is_changing => return Ok(()),
            Mode::Take => (
                format!(
                    "{name} takes what comes here for itself, so there is nothing to change after it."
                ),
                "write \"give\" instead of \"changing\".".to_string(),
            ),
            Mode::Look => (
                format!("{name} only looks at what comes here and doesn't change it."),
                "leave out \"changing\".".to_string(),
            ),
        };
        let error = Diagnostic::new(Code::E0121, span, message).fix(fix);
        self.error(match parameter.mode {
            // "add" can't surprise anyone, but with other functions it may be
            // news that they change something.
            Mode::Change
                if !self.is_word(Word::Give)
                    && matches!(
                        header.function,
                        Function::Add | Function::Remove | Function::RemoveValue
                    ) =>
            {
                error.insert(self.span(), "changing ")
            }
            _ => error,
        })
    }

    /// `give temps`
    fn give(&mut self) -> Result<Expression> {
        let start = self.advance();
        let value = self.argument()?;
        Ok(Expression {
            span: start.to(value.span),
            kind: ExpressionKind::Give(Box::new(value)),
        })
    }

    /// What a function can be given without parentheses.
    fn argument(&mut self) -> Result<Expression> {
        if self.is_word(Word::Give) {
            return self.nested(Self::give);
        }
        if let Some(number) = self.negative_number() {
            return Ok(number);
        }
        let header = self.call_header();
        let header = header.as_deref();
        // A copy is of one name, so it is clear where it ends.
        let is_open =
            |header: &Header| !header.parameters.is_empty() && header.function != Function::Copy;
        if self.is_conversion() || header.is_some_and(is_open) {
            let span = self.span();
            let error = Diagnostic::new(
                Code::E0124,
                span,
                "A call inside another call needs parentheses, so that it is clear what belongs together.",
            )
            .fix(format!(
                "put ( ) around the inner call, from \"{}\" to its last value.",
                self.sources.text(span)
            ));
            let edit = self.inner_call(header);
            return self.error(match edit {
                Some(edit) => error.edit(edit),
                None => error,
            });
        }
        match header {
            Some(header) => self.call(header),
            None => self.single_value(),
        }
    }

    /// Where the parentheses go around a call that has none, if it is right apart
    /// from that. If there is another call like that in it, that one comes first.
    fn inner_call(&mut self, header: Option<&Header>) -> Option<Edit> {
        let (at, errors) = (self.at, self.errors.len());
        let in_middle = self.middle == Some(self.depth);
        let call = self.nested(|parser| match header {
            Some(header) => parser.call(header),
            None => parser.conversion(),
        });
        let edit = match call {
            Ok(call) => self.in_parentheses(call.span, last_value(&call), in_middle),
            Err(Reported) => {
                let found = self.errors.get(errors..).and_then(|errors| errors.first());
                let inner = found.filter(|error| error.code == Code::E0124);
                inner.and_then(|error| error.edits.first().cloned())
            }
        };
        self.at = at;
        self.errors.truncate(errors);
        edit
    }

    /// The edit for a call that was just read. Math after it belongs to its last
    /// value if the call around it goes on, and else that isn't clear.
    fn in_parentheses(&mut self, call: Span, last: Option<Span>, in_middle: bool) -> Option<Edit> {
        let is_math = |parser: &Self| {
            matches!(
                parser.kind(),
                TokenKind::Symbol(
                    Symbol::Plus
                        | Symbol::Minus
                        | Symbol::Star
                        | Symbol::Slash
                        | Symbol::SlashSlash
                        | Symbol::Percent
                )
            )
        };
        if !is_math(self) {
            let text = format!("({})", self.sources.text(call));
            return Some(Edit::Write(call, text));
        }
        let last = last.filter(|_| in_middle)?;
        while is_math(self) {
            self.advance();
            self.negative(Self::argument).ok()?;
        }
        let math = last.to(self.before());
        let start = Span {
            end: last.start,
            ..call
        };
        let text = format!(
            "({}({}))",
            self.sources.text(start),
            self.sources.text(math)
        );
        Some(Edit::Write(call.to(math), text))
    }

    fn single_value(&mut self) -> Result<Expression> {
        let start = self.span();
        let kind = match self.kind() {
            TokenKind::Whole(n) => ExpressionKind::Whole(*n),
            TokenKind::Decimal(n) => ExpressionKind::Decimal(*n),
            TokenKind::Word(Word::True) => ExpressionKind::Bool(true),
            TokenKind::Word(Word::False) => ExpressionKind::Bool(false),
            TokenKind::Word(Word::Nothing) => ExpressionKind::Nothing,
            TokenKind::Word(Word::Problem) => ExpressionKind::Problem,
            TokenKind::Text(pieces) => ExpressionKind::Text(self.text(pieces)?),
            TokenKind::TypeName(name)
                if self.headers.choice_with(name, self.file).is_some()
                    && *self.next_kind() != TokenKind::Symbol(Symbol::Open) =>
            {
                ExpressionKind::Shape(Name {
                    text: name.clone(),
                    span: start,
                })
            }
            TokenKind::Name(name) => {
                if *self.next_kind() == TokenKind::Symbol(Symbol::Open) {
                    let header = self.headers.get(name, self.file);
                    return self.error(
                        match header.and_then(|h| Some((h, h.parameters.first()?))) {
                            Some((header, first)) => header.unfinished(first, start),
                            None => self.headers.unknown(name, start, self.sources),
                        },
                    );
                }
                ExpressionKind::Name(name.clone())
            }
            TokenKind::Symbol(Symbol::Open) => {
                self.advance();
                let inner = self.expression()?;
                if !self.is_symbol(Symbol::Close) {
                    return self.error(if self.closes_later() {
                        self.left_over("what is in the ( )")
                    } else {
                        self.never_closed(start, Symbol::Close)
                    });
                }
                let end = self.advance();
                return self.after_value(Expression {
                    kind: inner.kind,
                    span: start.to(end),
                });
            }
            TokenKind::Symbol(Symbol::OpenList) => return self.list(),
            TokenKind::TypeName(_) if *self.next_kind() == TokenKind::Symbol(Symbol::Open) => {
                return self.thing();
            }
            _ => return self.missing_value(),
        };
        self.advance();
        self.after_value(Expression { kind, span: start })
    }

    /// `[1, 2, 3]`
    fn list(&mut self) -> Result<Expression> {
        let open = self.advance();
        let mut items = Vec::new();
        let mut values = Vec::new();
        let mut more = !self.is_symbol(Symbol::CloseList);
        while more {
            items.push(self.expression()?);
            let span = self.span();
            let is_map = self.eat_symbol(Symbol::Colon);
            if is_map != (items.len() == values.len() + 1 && (is_map || !values.is_empty())) {
                let (message, fix) = match is_map {
                    true => (
                        "This has a value for its key, and what is before it doesn't.",
                        "write a list like \"[1, 2]\", or a map like \"[1: 5, 2: 6]\".",
                    ),
                    false => (
                        "Every key of a map has a value after it.",
                        "write a colon and then the value, like \"[1: 5, 2: 6]\".",
                    ),
                };
                return self.error(Diagnostic::new(Code::E0111, span, message).fix(fix));
            }
            if is_map {
                values.push(self.expression()?);
            }
            more = self.another(open, Symbol::CloseList)?;
        }
        let end = self.advance();
        self.after_value(Expression {
            kind: match values.is_empty() {
                true => ExpressionKind::List(items),
                false => ExpressionKind::Map {
                    keys: items,
                    values,
                },
            },
            span: open.to(end),
        })
    }

    /// `Reading(temp: 21.5, time: 0)`
    fn thing(&mut self) -> Result<Expression> {
        let start = self.advance();
        let name = Name {
            text: self.sources.text(start).to_string(),
            span: start,
        };
        let open = self.advance();
        let mut fields = Vec::new();
        let mut more = !self.is_symbol(Symbol::Close);
        while more {
            let field = self.field_name(&name)?;
            fields.push((field, self.expression()?));
            more = self.another(open, Symbol::Close)?;
        }
        let end = self.advance();
        self.after_value(Expression {
            kind: ExpressionKind::Thing { name, fields },
            span: start.to(end),
        })
    }

    /// `temp:`, inside the brackets of a thing.
    fn field_name(&mut self, thing: &Name) -> Result<Name> {
        let span = self.span();
        if *self.next_kind() == TokenKind::Symbol(Symbol::Colon) {
            let text = match self.kind() {
                TokenKind::Name(name) => Some(name.clone()),
                TokenKind::Word(word) => {
                    return self.error(headers::reserved(*word, span, "a field"));
                }
                TokenKind::TypeName(name) => {
                    return self.error(headers::capital_letter(name, span));
                }
                _ => None,
            };
            if let Some(text) = text {
                self.advance();
                self.advance();
                return Ok(Name { text, span });
            }
        }
        if types::is_built_in(&thing.text) {
            let error = Diagnostic::new(
                Code::E0121,
                thing.span,
                format!(
                    "Turning something into {} needs no parentheses.",
                    types::an(&thing.text)
                ),
            );
            let of = format!("{} of ", thing.text);
            return self.error(
                error
                    .fix(format!("write \"{} of\" before the value.", thing.text))
                    .edit(Edit::Write(thing.span, of)),
            );
        }
        let uses_equal = matches!(self.kind(), TokenKind::Name(_))
            && *self.next_kind() == TokenKind::Symbol(Symbol::Equal);
        let error = match uses_equal {
            true => Diagnostic::new(
                Code::E0128,
                self.tokens[self.at + 1].span,
                "A field and its value have a colon between them, not =.",
            ),
            false => Diagnostic::new(
                Code::E0128,
                span,
                format!(
                    "Each value needs the name of its field when making {}.",
                    thing.text
                ),
            ),
        };
        let written = match self.headers.thing(&thing.text, self.file) {
            Some(known) if !known.fields.is_empty() => {
                format!("{}({})", thing.text, known.needed(0..known.fields.len()))
            }
            _ => "Reading(temp: 21.5, time: 0)".to_string(),
        };
        self.error(error.fix(format!("write it like \"{written}\".")))
    }

    /// After a value between brackets: whether another one follows.
    fn another(&mut self, open: Span, close: Symbol) -> Result<bool> {
        if self.is_symbol(close) {
            return Ok(false);
        }
        let span = self.span();
        if !self.eat_symbol(Symbol::Comma) {
            let error = match self.kind() {
                TokenKind::NewLine | TokenKind::End => self.never_closed(open, close),
                _ if self.library_call_before().is_some() => {
                    self.library_call_before().expect("just checked")
                }
                TokenKind::Word(word) if word.is_connector() && self.is_unknown_before() => {
                    let before = self.before();
                    self.unknown_function(self.sources.text(before), before)
                }
                _ => Diagnostic::new(
                    Code::E0111,
                    span,
                    format!(
                        "A comma or {} should come here, not {}.",
                        close.text(),
                        self.sources.text(span)
                    ),
                ),
            };
            return self.error(error);
        }
        let ended = self.is_symbol(close);
        if ended && self.sources.line(span) == self.sources.line(self.span()) {
            return self.error(
                Diagnostic::new(Code::E0111, span, "Nothing follows this comma.")
                    .fix("leave it out."),
            );
        }
        if matches!(self.kind(), TokenKind::NewLine | TokenKind::End) {
            return self.error(self.never_closed(open, close));
        }
        Ok(!ended)
    }

    fn never_closed(&self, open: Span, close: Symbol) -> Diagnostic {
        let bracket = self.sources.text(open);
        Diagnostic::new(
            Code::E0111,
            open,
            format!("This {bracket} is never closed."),
        )
        .fix(format!("add {} where it should end.", close.text()))
    }

    /// Reads any `.field` and `[position]` after a value.
    fn after_value(&mut self, mut value: Expression) -> Result<Expression> {
        for _ in 0..DEEPEST {
            let start = value.span;
            if self.eat_symbol(Symbol::Dot) {
                let name = self.field_after_dot(&value)?;
                value = Expression {
                    span: start.to(name.span),
                    kind: ExpressionKind::Field(Box::new(value), name),
                };
            } else if self.is_symbol(Symbol::OpenList) {
                let unknown = self.is_unknown_before().then_some(value.span);
                let position = self.position(unknown)?;
                value = Expression {
                    span: start.to(self.before()),
                    kind: ExpressionKind::Item(Box::new(value), Box::new(position)),
                };
            } else {
                return Ok(value);
            }
        }
        self.error(
            Diagnostic::new(Code::E0118, value.span, "This goes too deep to follow.")
                .fix("store the first part in a name."),
        )
    }

    fn field_after_dot(&mut self, value: &Expression) -> Result<Name> {
        let span = self.span();
        let text = match self.kind() {
            TokenKind::Name(name) => name.clone(),
            TokenKind::Word(word) => {
                return self.error(headers::reserved(*word, span, "a field"));
            }
            TokenKind::TypeName(name) => return self.error(headers::capital_letter(name, span)),
            _ => {
                let span = self.before();
                return self.error(Diagnostic::new(
                    Code::E0111,
                    span,
                    "The name of a field should follow this dot.",
                ));
            }
        };
        self.advance();
        if self.is_symbol(Symbol::Open) {
            let error = Diagnostic::new(
                Code::E0121,
                span,
                "Functions aren't called with a dot. A dot only reads a field.",
            );
            let source = self.sources.text(value.span);
            return self.error(match &text[..] {
                "append" | "push" | "add" | "insert" => {
                    error.fix(format!("write \"add _ to changing {source}\"."))
                }
                "pop" | "remove" | "delete" => {
                    error.fix(format!("write \"remove at _ from changing {source}\"."))
                }
                "count" | "len" | "length" | "size" => {
                    error.fix(format!("write \"count of {source}\"."))
                }
                _ => error.fix("start with the function's name, like \"count of temps\"."),
            });
        }
        Ok(Name { text, span })
    }

    /// `[0]`, after a list.
    /// `unknown` is a name before it that nothing has.
    fn position(&mut self, unknown: Option<Span>) -> Result<Expression> {
        let open = self.advance();
        let position = self.expression()?;
        if self.eat_symbol(Symbol::CloseList) {
            return Ok(position);
        }
        let span = self.span();
        let error = match self.kind() {
            TokenKind::NewLine | TokenKind::End => self.never_closed(open, Symbol::CloseList),
            TokenKind::Symbol(Symbol::Comma) if unknown.is_some() => {
                let name = unknown.expect("just checked");
                self.unknown_function(self.sources.text(name), name)
            }
            TokenKind::Symbol(Symbol::Comma) => {
                Diagnostic::new(Code::E0111, span, "Only one position goes between [ and ].")
                    .fix("give each position its own brackets: \"grid[0][1]\".")
            }
            TokenKind::Symbol(Symbol::Colon) => Diagnostic::new(
                Code::E0111,
                span,
                "Flowt can't take several items at once with a colon.",
            )
            .fix("go through the positions with \"for\"."),
            _ => Diagnostic::new(
                Code::E0111,
                span,
                format!("] should come here, not {}.", self.sources.text(span)),
            ),
        };
        self.error(error)
    }

    fn missing_value<T>(&mut self) -> Result<T> {
        let span = self.span();
        match self.kind() {
            TokenKind::Word(Word::Changing) => self.error(
                Diagnostic::new(
                    Code::E0111,
                    span,
                    "\"changing\" only goes inside a call, before the value that the function changes.",
                )
                .fix("write it like \"add 5 to changing numbers\"."),
            ),
            TokenKind::Word(
                word @ (Word::Print
                | Word::If
                | Word::Is
                | Word::And
                | Word::Or
                | Word::Not
                | Word::Else
                | Word::Otherwise),
            ) => {
                let word = word.text();
                self.error(Diagnostic::new(
                    Code::E0111,
                    span,
                    format!("A value is missing here, before \"{word}\"."),
                ))
            }
            TokenKind::Word(word) => self.error(headers::reserved(*word, span, "a value")),
            TokenKind::TypeName(name) if matches!(&name[..], "None" | "Null" | "Nil") => self.error(
                Diagnostic::new(
                    Code::E0110,
                    span,
                    format!("Flowt has no {name}. What isn't there is \"nothing\"."),
                )
                .fix("write \"nothing\"."),
            ),
            TokenKind::TypeName(name) => {
                let known = match &name[..] {
                    "True" => Some("true"),
                    "False" => Some("false"),
                    _ => None,
                };
                if let Some(known) = known {
                    return self.error(
                        Diagnostic::new(
                            Code::E0110,
                            span,
                            format!("{name} is written with a small letter in Flowt."),
                        )
                        .fix(format!("write {known}.")),
                    );
                }
                if *self.next_kind() == TokenKind::Word(Word::From) {
                    let error = Diagnostic::new(
                        Code::E0111,
                        span,
                        format!("Only a number can be read from a text, and {name} isn't a type of number."),
                    );
                    return self.error(error.fix("write it like \"Int from line\"."));
                }
                if let Some(error) = self.headers.type_as_value(name, span) {
                    return self.error(error);
                }
                self.name("a value").and(Err(Reported))
            }
            TokenKind::NewLine | TokenKind::End => {
                let before = self.before();
                let text = self.sources.text(before);
                self.error(Diagnostic::new(
                    Code::E0111,
                    before,
                    format!("A value is missing after {text}."),
                ))
            }
            // `page of -side`
            TokenKind::Symbol(Symbol::Minus) if matches!(self.next_kind(), TokenKind::Name(_)) => {
                let error =
                    Diagnostic::new(Code::E0111, span, "A value should come here, not -.");
                self.at += 1;
                let call = self.call_header().filter(|h| !h.parameters.is_empty());
                let edit = call.and_then(|header| self.inner_call(Some(&header)));
                let name = self.sources.text(self.span());
                self.at -= 1;
                self.error(match edit {
                    Some(Edit::Write(call, text)) => {
                        let text = format!("(-{text})");
                        let error = error.fix(format!("put ( ) around it: \"{text}\"."));
                        error.edit(Edit::Write(span.to(call), text))
                    }
                    _ => error.fix(format!("put ( ) around it: \"(-{name})\".")),
                })
            }
            _ => {
                let text = match self.sources.text(span) {
                    "," => "a comma",
                    text => text,
                };
                self.error(Diagnostic::new(
                    Code::E0111,
                    span,
                    format!("A value should come here, not {text}."),
                ))
            }
        }
    }

    fn text(&mut self, pieces: &'a [Piece]) -> Result<Vec<TextPiece>> {
        let mut parsed = Vec::new();
        for piece in pieces {
            parsed.push(match piece {
                Piece::Letters(letters) => TextPiece::Letters(letters.clone()),
                Piece::Insert(tokens) => self.insert(tokens)?,
            });
        }
        Ok(parsed)
    }

    fn insert(&mut self, tokens: &'a [Token]) -> Result<TextPiece> {
        let outer = std::mem::replace(&mut self.tokens, tokens);
        let at = std::mem::replace(&mut self.at, 0);
        let result = self.inserted_value();
        self.tokens = outer;
        self.at = at;
        result
    }

    fn inserted_value(&mut self) -> Result<TextPiece> {
        let value = self.expression()?;
        let piece = match self.is_word(Word::With) {
            true => TextPiece::Rounded(value, self.decimals()?),
            false => TextPiece::Insert(value),
        };
        if *self.kind() == TokenKind::End {
            return Ok(piece);
        }
        if let Some(error) = self.library_call_before() {
            return self.error(error);
        }
        if self.calls_unknown() {
            let before = self.before();
            let error = self.unknown_function(self.sources.text(before), before);
            return self.error(error);
        }
        let span = self.span();
        self.error(
            Diagnostic::new(Code::E0107, span, "Only one value fits between { and }.")
                .fix("give each value its own braces: \"{a} {b}\"."),
        )
    }

    /// `with 2 decimals`
    fn decimals(&mut self) -> Result<u8> {
        let start = self.advance();
        let count = match self.kind() {
            TokenKind::Whole(count) if *count <= MOST_DECIMALS => Some(*count as u8),
            _ => None,
        };
        let unit = if count == Some(1) {
            "decimal"
        } else {
            "decimals"
        };
        let fits = matches!(self.next_kind(), TokenKind::Name(name) if name == unit);
        if let Some(count) = count
            && fits
        {
            self.advance();
            self.advance();
            return Ok(count);
        }
        let error = Diagnostic::new(
            Code::E0125,
            start,
            format!("After \"with\" comes how many decimals to show, from 0 to {MOST_DECIMALS}."),
        )
        .fix("write it like \"with 1 decimal\" or \"with 2 decimals\".");
        let is_close = matches!(self.next_kind(), TokenKind::Name(name) if name == "decimal" || name == "decimals");
        self.error(match count.is_some() && is_close {
            true => error.edit(Edit::Write(self.tokens[self.at + 1].span, unit.into())),
            false => error,
        })
    }
}

fn binary(operator: Operator, left: Expression, right: Expression) -> Expression {
    Expression {
        span: left.span.to(right.span),
        kind: ExpressionKind::Binary {
            operator,
            left: Box::new(left),
            right: Box::new(right),
        },
    }
}

/// Where the last value of a call is.
fn last_value(call: &Expression) -> Option<Span> {
    match &call.kind {
        ExpressionKind::Call { arguments, .. } | ExpressionKind::CallValue { arguments, .. } => {
            arguments.last().map(|last| last.span)
        }
        ExpressionKind::Convert { value, .. } => Some(value.span),
        _ => None,
    }
}

/// The last value in a call that has math after it.
fn last_of_call(value: &Expression) -> Option<Span> {
    let mut first = value;
    while let ExpressionKind::Binary {
        operator: Operator::Math(_),
        left,
        ..
    } = &first.kind
    {
        first = left;
    }
    match &first.kind {
        ExpressionKind::Call { arguments, .. } | ExpressionKind::CallValue { arguments, .. }
            if !std::ptr::eq(first, value) =>
        {
            arguments.last().map(|last| last.span)
        }
        _ => None,
    }
}

/// The error for a value on its own line.
pub fn does_nothing(span: Span, in_function: bool) -> Diagnostic {
    let fix = match in_function {
        true => "write \"return\" before it, store it in a name, print it, or remove the line.",
        false => "store it in a name, print it, or remove the line.",
    };
    Diagnostic::new(
        Code::E0114,
        span,
        "This line works out a value and then does nothing with it.",
    )
    .fix(fix)
}
