//! Turns tokens into a syntax tree.
//!
//! After an error the parser drops the rest of the line and goes on, so one
//! run reports every mistake. Nothing after it runs when there were any.

use crate::ast::*;
use crate::diagnostic::{Code, Diagnostic};
use crate::headers::Headers;
use crate::source::{Sources, Span};
use crate::token::{Piece, Symbol, Token, TokenKind, Word};

/// How deep blocks, parentheses and inserts can nest.
const DEEPEST: usize = 200;
/// How many operators can follow each other at one level.
const LONGEST: usize = 5000;

pub fn parse(tokens: &[Token], headers: &Headers, sources: &Sources) -> (Block, Vec<Diagnostic>) {
    let mut parser = Parser {
        tokens,
        at: 0,
        headers,
        sources,
        errors: Vec::new(),
        depth: 0,
        loops: 0,
    };
    let block = parser.statements();
    (block, parser.errors)
}

/// The error is already reported.
struct Reported;

type Result<T> = std::result::Result<T, Reported>;

struct Parser<'a> {
    tokens: &'a [Token],
    at: usize,
    headers: &'a Headers,
    sources: &'a Sources,
    errors: Vec<Diagnostic>,
    depth: usize,
    loops: usize,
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

    fn not_built<T>(&mut self, span: Span, what: &str, milestone: u32) -> Result<T> {
        self.error(Diagnostic::new(
            Code::E0199,
            span,
            format!("{what} part of Flowt, but this version can't build them yet. They arrive with milestone {milestone}."),
        ))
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
            let is_if = self.is_word(Word::If);
            let after_comma_if = self.is_word(Word::Else) && self.follows_comma_if(start);
            match self.statement(after_comma_if) {
                Ok(statement) => statements.push(statement),
                Err(Reported) => self.recover(start, is_if),
            }
        }
        Block { statements }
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

    fn statement(&mut self, after_comma_if: bool) -> Result<Statement> {
        let start = self.span();
        let kind = match self.kind() {
            TokenKind::Word(Word::If) => self.if_statement()?,
            TokenKind::Word(Word::For) => self.for_statement()?,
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
            _ => {
                let kind = self.action()?;
                self.end_of_line()?;
                kind
            }
        };
        Ok(Statement {
            kind,
            span: start.to(self.before()),
        })
    }

    /// A statement that fits after the comma of an `if`.
    fn action(&mut self) -> Result<StatementKind> {
        let start = self.span();
        match self.kind() {
            TokenKind::Word(Word::Print) => {
                self.advance();
                Ok(StatementKind::Print(self.expression()?))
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
                Ok(match word {
                    Word::Break => StatementKind::Break,
                    _ => StatementKind::Continue,
                })
            }
            TokenKind::Word(Word::To | Word::Public | Word::Thing) if !self.next_is_store() => {
                let what = match self.kind() {
                    TokenKind::Word(Word::Thing) => ("Things are", 3),
                    _ => ("Your own functions are", 2),
                };
                let result = self.not_built(start, what.0, what.1);
                self.skip_definition();
                result
            }
            TokenKind::Word(Word::Return) if !self.next_is_store() => {
                self.not_built(start, "\"return\" and functions are", 2)
            }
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
            value: self.expression()?,
        })
    }

    /// A line that starts with a name but doesn't store into it.
    fn other_name(&mut self, name: &str) -> Result<StatementKind> {
        let start = self.span();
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
        if self
            .headers
            .get(name)
            .is_some_and(|header| header.owns_name())
        {
            return self.not_built(start, &format!("\"{name}\" and lists are"), 3);
        }
        self.unused_value()
    }

    fn unused_value(&mut self) -> Result<StatementKind> {
        let errors = self.errors.len();
        let value = self.expression()?;
        self.end_of_line()?;
        if self.errors.len() > errors {
            return Err(Reported);
        }
        self.error(
            Diagnostic::new(
                Code::E0114,
                value.span,
                "This line works out a value and then does nothing with it.",
            )
            .fix("store it in a name, print it, or remove the line."),
        )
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
                    otherwise: None,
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
                    otherwise: None,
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
            otherwise: Some(Otherwise { start, body }),
        })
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
        let kind = self.action()?;
        let span = start.to(self.before());
        self.end_of_line()?;
        Ok(Block {
            statements: vec![Statement { kind, span }],
        })
    }

    fn for_statement(&mut self) -> Result<StatementKind> {
        let start = self.advance();
        let name = self.name("the loop's value")?;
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
            if matches!(
                self.kind(),
                TokenKind::NewLine | TokenKind::Symbol(Symbol::Comma)
            ) {
                return self.not_built(from.span, "Loops over a list are", 3);
            }
            self.end_of_line()?;
        }
        let to = self.expression()?;
        self.loops += 1;
        let body = self.block(start);
        self.loops -= 1;
        Ok(StatementKind::For {
            name,
            from,
            to,
            body: body?,
        })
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
        let body = self.nested(|parser| Ok(parser.statements()))?;
        if *self.kind() == TokenKind::Outdent {
            self.advance();
        }
        Ok(body)
    }

    fn end_of_line(&mut self) -> Result<()> {
        let span = self.span();
        let error = match self.kind() {
            TokenKind::NewLine => {
                self.advance();
                return Ok(());
            }
            TokenKind::Word(word) if word.is_connector() => self.stray_connector(*word),
            TokenKind::Symbol(Symbol::Colon) => {
                Diagnostic::new(Code::E0111, span, "This colon doesn't belong here.")
                    .fix("leave it out. Indentation alone marks a block.")
            }
            TokenKind::Symbol(Symbol::Equal) => Diagnostic::new(
                Code::E0111,
                span,
                "= only stores a value, so it can't be used to compare.",
            )
            .fix("write \"is\" to compare."),
            TokenKind::Name(name) if name == "then" => {
                Diagnostic::new(Code::E0111, span, "Flowt has no \"then\".").fix("leave it out.")
            }
            _ => Diagnostic::new(
                Code::E0111,
                span,
                format!(
                    "{} doesn't belong here: the line was already complete before it.",
                    self.sources.text(span)
                ),
            ),
        };
        self.error(error)
    }

    /// A connector where a line should have ended.
    fn stray_connector(&self, word: Word) -> Diagnostic {
        let before = &self.tokens[self.at.saturating_sub(1)];
        match &before.kind {
            _ if word == Word::To => Diagnostic::new(
                Code::E0111,
                self.span(),
                "A range such as \"1 to 10\" only works in \"for\".",
            ),
            TokenKind::Name(name) if self.headers.get(name).is_none() => Diagnostic::new(
                Code::E0218,
                before.span,
                format!("There is no function called {name}."),
            ),
            _ => Diagnostic::new(
                Code::E0111,
                self.span(),
                format!("\"{}\" doesn't belong here.", word.text()),
            ),
        }
    }

    // Names

    /// A name being given to something new.
    fn name(&mut self, what: &str) -> Result<Name> {
        let span = self.span();
        match self.kind() {
            TokenKind::Name(name) => {
                if self
                    .headers
                    .get(name)
                    .is_some_and(|header| header.owns_name())
                {
                    return self.error(Diagnostic::new(
                        Code::E0217,
                        span,
                        format!("{name} is a built-in function, so {what} can't have that name."),
                    ));
                }
                self.advance();
                Ok(Name {
                    text: name.clone(),
                    span,
                })
            }
            TokenKind::Word(word) => self.reserved(*word, what),
            TokenKind::TypeName(name) => self.error(
                Diagnostic::new(
                    Code::E0110,
                    span,
                    format!("{name} starts with a capital letter, which is for types."),
                )
                .fix(format!("write {}.", lowercase_first(name))),
            ),
            _ => self.error(Diagnostic::new(
                Code::E0111,
                span,
                format!("A name for {what} is missing here."),
            )),
        }
    }

    fn reserved<T>(&mut self, word: Word, what: &str) -> Result<T> {
        let span = self.span();
        self.error(
            Diagnostic::new(
                Code::E0109,
                span,
                format!(
                    "\"{}\" is a word Flowt keeps for itself, so {what} can't have that name.",
                    word.text()
                ),
            )
            .fix("pick another name."),
        )
    }

    fn type_name(&mut self) -> Result<TypeName> {
        let span = self.span();
        match self.kind() {
            TokenKind::TypeName(name) if name == "List" => self.not_built(span, "Lists are", 3),
            TokenKind::TypeName(name) => {
                self.advance();
                Ok(TypeName {
                    text: name.clone(),
                    span,
                })
            }
            _ => self.error(
                Diagnostic::new(Code::E0111, span, "A type is missing after the colon.")
                    .fix("write one of Int, Float, Bool or Text."),
            ),
        }
    }

    // Expressions, loosest operator first

    fn expression(&mut self) -> Result<Expression> {
        self.nested(|parser| {
            parser.chain(Self::and, |parser| {
                parser.eat_word(Word::Or).then_some(Operator::Or)
            })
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
        Ok(binary(Operator::Compare(operator), left, right))
    }

    fn compare_operator(&mut self) -> Option<Compare> {
        let span = self.span();
        let operator = match self.kind() {
            TokenKind::Word(Word::Is) => {
                self.advance();
                return Some(match self.eat_word(Word::Not) {
                    true => Compare::IsNot,
                    false => Compare::Is,
                });
            }
            TokenKind::Symbol(Symbol::EqualEqual) => {
                self.errors.push(
                    Diagnostic::new(
                        Code::E0108,
                        span,
                        "Flowt compares with a word: = only ever stores a value.",
                    )
                    .fix("write \"is\" instead of \"==\"."),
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
                    .fix("write \"is not\" instead of \"!=\"."),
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
        Some(operator)
    }

    fn sum(&mut self) -> Result<Expression> {
        self.chain(Self::product, |parser| {
            let math = match parser.kind() {
                TokenKind::Symbol(Symbol::Plus) => Math::Add,
                TokenKind::Symbol(Symbol::Minus) => Math::Subtract,
                _ => return None,
            };
            parser.advance();
            Some(Operator::Math(math))
        })
    }

    fn product(&mut self) -> Result<Expression> {
        self.chain(Self::negative, |parser| {
            let math = match parser.kind() {
                TokenKind::Symbol(Symbol::Star) => Math::Multiply,
                TokenKind::Symbol(Symbol::Slash) => Math::Divide,
                TokenKind::Symbol(Symbol::SlashSlash) => Math::WholeDivide,
                TokenKind::Symbol(Symbol::Percent) => Math::Remainder,
                _ => return None,
            };
            parser.advance();
            Some(Operator::Math(math))
        })
    }

    /// Operators of one level, worked out left to right.
    fn chain(
        &mut self,
        operand: fn(&mut Self) -> Result<Expression>,
        operator: fn(&mut Self) -> Option<Operator>,
    ) -> Result<Expression> {
        let mut left = operand(self)?;
        for _ in 0..LONGEST {
            let Some(operator) = operator(self) else {
                return Ok(left);
            };
            let right = operand(self)?;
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

    fn negative(&mut self) -> Result<Expression> {
        if !self.is_symbol(Symbol::Minus) {
            return self.value();
        }
        if let Some(number) = self.negative_number() {
            return Ok(number);
        }
        let start = self.advance();
        let value = self.nested(Self::negative)?;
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
        if let TokenKind::Name(name) = self.kind()
            && let Some(header) = self.headers.get(name)
            && let Some(Some(connector)) = header.connectors.first()
            && *self.next_kind() == TokenKind::Word(*connector)
        {
            let start = self.span();
            let Some(function) = header.function else {
                let what = format!("\"{name} {}\" and lists are", connector.text());
                return self.not_built(start, &what, 3);
            };
            self.advance();
            self.advance();
            let argument = self.argument()?;
            return Ok(Expression {
                span: start.to(argument.span),
                kind: ExpressionKind::Call {
                    function,
                    argument: Box::new(argument),
                },
            });
        }
        self.single_value()
    }

    /// What a function can be given without parentheses.
    fn argument(&mut self) -> Result<Expression> {
        match self.negative_number() {
            Some(number) => Ok(number),
            None => self.single_value(),
        }
    }

    fn single_value(&mut self) -> Result<Expression> {
        let start = self.span();
        let kind = match self.kind() {
            TokenKind::Whole(n) => ExpressionKind::Whole(*n),
            TokenKind::Decimal(n) => ExpressionKind::Decimal(*n),
            TokenKind::Word(Word::True) => ExpressionKind::Bool(true),
            TokenKind::Word(Word::False) => ExpressionKind::Bool(false),
            TokenKind::Text(pieces) => ExpressionKind::Text(self.text(pieces)?),
            TokenKind::Name(name) => {
                if self
                    .headers
                    .get(name)
                    .is_some_and(|header| header.owns_name())
                {
                    return self.error(Diagnostic::new(
                        Code::E0217,
                        start,
                        format!("{name} is a built-in function, not a value."),
                    ));
                }
                ExpressionKind::Name(name.clone())
            }
            TokenKind::Symbol(Symbol::Open) => {
                self.advance();
                let inner = self.expression()?;
                if !self.is_symbol(Symbol::Close) {
                    return self.error(
                        Diagnostic::new(Code::E0111, start, "This ( is never closed.")
                            .fix("add ) where it should end."),
                    );
                }
                let end = self.advance();
                return self.after_value(Expression {
                    kind: inner.kind,
                    span: start.to(end),
                });
            }
            _ => return self.missing_value(),
        };
        self.advance();
        self.after_value(Expression { kind, span: start })
    }

    /// Checks for `.field` and `[index]`.
    fn after_value(&mut self, value: Expression) -> Result<Expression> {
        let span = self.span();
        match self.kind() {
            TokenKind::Symbol(Symbol::Dot) => self.not_built(span, "Things and fields are", 3),
            TokenKind::Symbol(Symbol::OpenList) => self.not_built(span, "Lists are", 3),
            _ => Ok(value),
        }
    }

    fn missing_value<T>(&mut self) -> Result<T> {
        let span = self.span();
        match self.kind() {
            TokenKind::Symbol(Symbol::OpenList) => self.not_built(span, "Lists are", 3),
            TokenKind::Word(Word::Give) => self.not_built(span, "\"give\" and \"take\" are", 4),
            TokenKind::Word(
                word @ (Word::Print
                | Word::If
                | Word::Is
                | Word::And
                | Word::Or
                | Word::Not
                | Word::Else),
            ) => {
                let word = word.text();
                self.error(Diagnostic::new(
                    Code::E0111,
                    span,
                    format!("A value is missing here, before \"{word}\"."),
                ))
            }
            TokenKind::Word(word) => self.reserved(*word, "a value"),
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
                match self.next_kind() {
                    TokenKind::Word(Word::Of) => {
                        self.not_built(span, "Conversions between types are", 3)
                    }
                    TokenKind::Symbol(Symbol::Open) => self.not_built(span, "Things are", 3),
                    _ => self.name("a value").and(Err(Reported)),
                }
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
            _ => {
                let text = self.sources.text(span);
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
                Piece::Insert(tokens) => TextPiece::Insert(self.insert(tokens)?),
            });
        }
        Ok(parsed)
    }

    fn insert(&mut self, tokens: &'a [Token]) -> Result<Expression> {
        let outer = std::mem::replace(&mut self.tokens, tokens);
        let at = std::mem::replace(&mut self.at, 0);
        let result = self.expression().and_then(|value| {
            if *self.kind() == TokenKind::End {
                return Ok(value);
            }
            let span = self.span();
            self.error(
                Diagnostic::new(Code::E0107, span, "Only one value fits between { and }.")
                    .fix("give each value its own braces: \"{a} {b}\"."),
            )
        });
        self.tokens = outer;
        self.at = at;
        result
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

fn lowercase_first(name: &str) -> String {
    name[..1].to_lowercase() + &name[1..]
}
