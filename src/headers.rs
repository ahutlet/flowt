//! The header pass: every function's pattern, known before bodies are parsed
//! (SPEC.md section 9).

use std::collections::HashMap;

use crate::ast::TypeName;
use crate::diagnostic::{Code, Diagnostic};
use crate::similar::similar;
use crate::source::{Sources, Span};
use crate::token::{Symbol, Token, TokenKind, Word};

/// Counts the functions a program defines.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FunctionId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Function {
    /// `copy of _`
    Copy,
    /// Built in, but arrives with this milestone.
    NotBuilt(u32),
    /// Defined by the program.
    Defined(FunctionId),
    /// Defined by a header with an error in it, which is already reported.
    Broken,
}

pub struct Header {
    pub name: String,
    pub parameters: Vec<Parameter>,
    pub written_result: Option<TypeName>,
    pub is_public: bool,
    pub function: Function,
    /// Where the name is written. Built-in functions have no place.
    pub span: Option<Span>,
}

pub struct Parameter {
    /// Only the first parameter can go without one.
    pub connector: Option<Word>,
    pub name: String,
    pub span: Option<Span>,
    pub written_type: Option<TypeName>,
}

impl Header {
    fn built_in(name: &str, connectors: &[Option<Word>], function: Function) -> Header {
        let parameters = connectors
            .iter()
            .map(|connector| Parameter {
                connector: *connector,
                name: "value".into(),
                span: None,
                written_type: None,
            })
            .collect();
        Header {
            name: name.into(),
            parameters,
            written_result: None,
            is_public: false,
            function,
            span: None,
        }
    }

    pub fn first_connector(&self) -> Option<Word> {
        self.parameters.first()?.connector
    }

    /// A function that doesn't start with a connector keeps its name to
    /// itself. Others can share it with a value: `count = count of temps`.
    pub fn owns_name(&self) -> bool {
        self.first_connector().is_none()
    }

    /// How a call looks, such as `area of _ by _`.
    pub fn pattern(&self) -> String {
        let mut pattern = self.name.clone();
        for parameter in &self.parameters {
            if let Some(connector) = parameter.connector {
                pattern += " ";
                pattern += connector.text();
            }
            pattern += " _";
        }
        pattern
    }

    /// The error for a call that ends before a parameter.
    pub fn unfinished(&self, parameter: &Parameter, span: Span) -> Diagnostic {
        let missing = match parameter.connector {
            Some(connector) => format!("\"{}\" and a value", connector.text()),
            None => "a value".into(),
        };
        Diagnostic::new(
            Code::E0121,
            span,
            format!(
                "{} is written \"{}\", so {missing} should follow here.",
                self.name,
                self.pattern()
            ),
        )
    }
}

/// A header found in the tokens.
#[derive(Clone, Copy)]
pub struct Definition {
    /// Missing when the header has an error.
    pub function: Option<FunctionId>,
    /// The token after the header.
    pub end: usize,
}

pub struct Headers {
    headers: Vec<Header>,
    by_name: HashMap<String, usize>,
    defined: Vec<usize>,
    /// By the token each definition starts with.
    definitions: HashMap<usize, Definition>,
}

impl Headers {
    pub fn get(&self, name: &str) -> Option<&Header> {
        self.by_name.get(name).map(|&at| &self.headers[at])
    }

    pub fn defined(&self, id: FunctionId) -> &Header {
        &self.headers[self.defined[id.0 as usize]]
    }

    pub fn count_defined(&self) -> u32 {
        self.defined.len() as u32
    }

    pub fn definition_at(&self, token: usize) -> Option<Definition> {
        self.definitions.get(&token).copied()
    }

    /// The error for a function that doesn't exist.
    pub fn unknown(&self, name: &str, span: Span) -> Diagnostic {
        let error = Diagnostic::new(
            Code::E0218,
            span,
            format!("There is no function called {name}."),
        );
        match similar(name, self.by_name.keys().map(String::as_str)) {
            Some(similar) => error.fix(format!("did you mean {similar}?")),
            None => error,
        }
    }

    fn add(&mut self, header: Header) {
        self.by_name.insert(header.name.clone(), self.headers.len());
        self.headers.push(header);
    }
}

pub fn collect(tokens: &[Token], sources: &Sources) -> (Headers, Vec<Diagnostic>) {
    let mut headers = Headers {
        headers: Vec::new(),
        by_name: HashMap::new(),
        defined: Vec::new(),
        definitions: HashMap::new(),
    };
    headers.add(Header::built_in("copy", &[Some(Word::Of)], Function::Copy));
    for name in ["count", "sum", "average", "smallest", "largest", "root"] {
        headers.add(Header::built_in(
            name,
            &[Some(Word::Of)],
            Function::NotBuilt(3),
        ));
    }
    headers.add(Header::built_in(
        "add",
        &[None, Some(Word::To)],
        Function::NotBuilt(3),
    ));

    let mut reader = Reader {
        tokens,
        at: 0,
        sources,
        errors: Vec::new(),
    };
    let mut depth = 0;
    let mut line_start = true;
    while *reader.kind() != TokenKind::End {
        let start = reader.at;
        match reader.kind() {
            TokenKind::Indent => depth += 1,
            TokenKind::Outdent => depth -= 1,
            TokenKind::NewLine => {
                line_start = true;
                reader.at += 1;
                continue;
            }
            TokenKind::Word(Word::To | Word::Public)
                if line_start && depth == 0 && !reader.next_is_store() =>
            {
                reader.definition(start, &mut headers);
            }
            _ => {}
        }
        if reader.at == start {
            line_start = matches!(reader.kind(), TokenKind::Indent | TokenKind::Outdent);
            reader.at += 1;
        }
    }
    let mut errors = reader.errors;
    check_parameters(&headers, &mut errors);
    (headers, errors)
}

/// Parameters can't take the name of a function that keeps its name, and that
/// is only known once every header is read.
fn check_parameters(headers: &Headers, errors: &mut Vec<Diagnostic>) {
    for header in &headers.headers {
        for parameter in &header.parameters {
            let taken = headers.get(&parameter.name).is_some_and(Header::owns_name);
            if let Some(span) = parameter.span.filter(|_| taken) {
                errors.push(name_taken(&parameter.name, span));
            }
        }
    }
}

/// The error for a value named like a function that keeps its name.
pub fn name_taken(name: &str, span: Span) -> Diagnostic {
    Diagnostic::new(
        Code::E0217,
        span,
        format!("{name} is a function, so a value can't have that name."),
    )
    .fix("pick another name.")
}

/// The error for a reserved word used as a name.
pub fn reserved(word: Word, span: Span, what: &str) -> Diagnostic {
    Diagnostic::new(
        Code::E0109,
        span,
        format!(
            "\"{}\" is a word Flowt keeps for itself, so {what} can't have that name.",
            word.text()
        ),
    )
    .fix("pick another name.")
}

/// The error for a value or function named like a type.
pub fn capital_letter(name: &str, span: Span) -> Diagnostic {
    let fixed = name[..1].to_lowercase() + &name[1..];
    Diagnostic::new(
        Code::E0110,
        span,
        format!("{name} starts with a capital letter, which is for types."),
    )
    .fix(format!("write {fixed}."))
}

/// The error is already reported.
struct Reported;

struct Reader<'a> {
    tokens: &'a [Token],
    at: usize,
    sources: &'a Sources,
    errors: Vec<Diagnostic>,
}

impl<'a> Reader<'a> {
    fn kind(&self) -> &'a TokenKind {
        &self.tokens[self.at].kind
    }

    fn span(&self) -> Span {
        self.tokens[self.at].span
    }

    fn next_is_store(&self) -> bool {
        matches!(
            self.tokens[self.at + 1].kind,
            TokenKind::Symbol(Symbol::Equal | Symbol::Colon)
        )
    }

    fn eat_word(&mut self, word: Word) -> bool {
        let found = *self.kind() == TokenKind::Word(word);
        self.at += usize::from(found);
        found
    }

    fn error<T>(&mut self, error: Diagnostic) -> Result<T, Reported> {
        if *self.kind() != TokenKind::Rejected {
            self.errors.push(error);
        }
        Err(Reported)
    }

    fn definition(&mut self, start: usize, headers: &mut Headers) {
        let mut name = None;
        let result = self.header(&mut name);
        while !matches!(self.kind(), TokenKind::NewLine | TokenKind::End) {
            self.at += 1;
        }
        let end = self.at;
        let mut definition = Definition {
            function: None,
            end,
        };
        if let Some((name, span)) = name {
            let mut header = result.unwrap_or_else(|Reported| {
                let mut broken = Header::built_in(&name, &[], Function::Broken);
                broken.span = Some(span);
                broken
            });
            let existing = headers.get(&name).map(|existing| existing.span);
            if let Some(first) = existing {
                let message = match first {
                    Some(first) => format!(
                        "There is already a function called {name}, on line {}.",
                        self.sources.line(first)
                    ),
                    None => format!("{name} is built into Flowt, so it can't be defined again."),
                };
                self.errors.push(
                    Diagnostic::new(Code::E0220, span, message).fix("give this one another name."),
                );
                header.function = Function::Broken;
            }
            // Calls follow the first function with a name. Only a built-in one
            // makes way, so that calls meant for this one aren't errors too.
            if !matches!(existing, Some(Some(_))) {
                if header.function != Function::Broken {
                    let id = FunctionId(headers.defined.len() as u32);
                    header.function = Function::Defined(id);
                    definition.function = Some(id);
                    headers.defined.push(headers.headers.len());
                }
                headers.add(header);
            }
        }
        headers.definitions.insert(start, definition);
    }

    /// `to area of width: Float by height: Float returns Float`
    fn header(&mut self, name: &mut Option<(String, Span)>) -> Result<Header, Reported> {
        let is_public = self.eat_word(Word::Public);
        if !self.eat_word(Word::To) {
            return self.header_error(
                "\"public\" goes before a function.",
                "write \"public to\" and then its name.",
            );
        }
        let span = self.span();
        let function_name = match self.kind() {
            TokenKind::Name(function_name) => function_name.clone(),
            TokenKind::Word(word) => return self.error(reserved(*word, span, "a function")),
            TokenKind::TypeName(name) => return self.error(capital_letter(name, span)),
            _ => {
                return self.header_error(
                    "A function's name should follow \"to\".",
                    "write it like \"to area of width by height\".",
                );
            }
        };
        self.at += 1;
        *name = Some((function_name.clone(), span));

        let mut parameters: Vec<Parameter> = Vec::new();
        loop {
            let connector = match self.kind() {
                TokenKind::Word(word) if word.is_connector() => {
                    self.at += 1;
                    Some(*word)
                }
                TokenKind::Name(_) | TokenKind::Word(Word::Changing | Word::Take)
                    if parameters.is_empty() =>
                {
                    None
                }
                _ => break,
            };
            let parameter = self.parameter(connector)?;
            if parameters.iter().any(|other| other.name == parameter.name) {
                self.errors.push(
                    Diagnostic::new(
                        Code::E0221,
                        parameter.span.expect("it is written here"),
                        format!(
                            "{function_name} already has a parameter called {}.",
                            parameter.name
                        ),
                    )
                    .fix("give each parameter its own name."),
                );
            }
            parameters.push(parameter);
        }
        let written_result = match self.eat_word(Word::Returns) {
            true => Some(self.type_name("\"returns\"")?),
            false => None,
        };
        self.end(&function_name)?;
        Ok(Header {
            name: function_name,
            parameters,
            written_result,
            is_public,
            function: Function::Defined(FunctionId(0)),
            span: Some(span),
        })
    }

    fn parameter(&mut self, connector: Option<Word>) -> Result<Parameter, Reported> {
        // The rest of the header is still read, so that calls can be checked.
        if let TokenKind::Word(word @ (Word::Changing | Word::Take)) = self.kind() {
            self.errors.push(Diagnostic::new(
                Code::E0199,
                self.span(),
                format!(
                    "\"{}\" is part of Flowt, but not built yet. Planned for milestone 4.",
                    word.text()
                ),
            ));
            self.at += 1;
        }
        let span = self.span();
        let name = match self.kind() {
            TokenKind::Name(name) => name.clone(),
            TokenKind::Word(word) => return self.error(reserved(*word, span, "a parameter")),
            TokenKind::TypeName(name) => return self.error(capital_letter(name, span)),
            _ => {
                let connector = connector.map_or("to", Word::text);
                return self.header_error(
                    &format!("A parameter's name should follow \"{connector}\"."),
                    "write it like \"to area of width by height\".",
                );
            }
        };
        self.at += 1;
        let mut written_type = None;
        if *self.kind() == TokenKind::Symbol(Symbol::Colon) {
            if self.tokens[self.at + 1].kind == TokenKind::NewLine {
                return self.header_error(
                    "This colon doesn't belong here.",
                    "leave it out. Indentation alone marks a block.",
                );
            }
            self.at += 1;
            written_type = Some(self.type_name("the colon")?);
        }
        Ok(Parameter {
            connector,
            name,
            span: Some(span),
            written_type,
        })
    }

    fn type_name(&mut self, after: &str) -> Result<TypeName, Reported> {
        let span = self.span();
        match self.kind() {
            TokenKind::TypeName(name) if name == "List" => self.error(Diagnostic::new(
                Code::E0199,
                span,
                "Lists are part of Flowt, but not built yet. Planned for milestone 3.",
            )),
            TokenKind::TypeName(name) => {
                self.at += 1;
                Ok(TypeName {
                    text: name.clone(),
                    span,
                })
            }
            _ => self.header_error(
                &format!("A type should follow {after}."),
                "write one of Int, Float, Bool or Text.",
            ),
        }
    }

    fn end(&mut self, function: &str) -> Result<(), Reported> {
        match self.kind() {
            TokenKind::NewLine | TokenKind::End => Ok(()),
            TokenKind::Symbol(Symbol::Open) => self.header_error(
                "Flowt doesn't put parameters between ( and ).",
                &format!("write a word before each one: \"to {function} of width by height\"."),
            ),
            TokenKind::Symbol(Symbol::Colon) => self.header_error(
                "This colon doesn't belong here.",
                "leave it out. Indentation alone marks a block.",
            ),
            TokenKind::Name(_) | TokenKind::Symbol(Symbol::Comma) | TokenKind::Word(Word::And) => self
                .header_error(
                    "Each parameter after the first needs one of these words before it: of, about, to, from, with, in, by, into, at.",
                    "write it like \"to area of width by height\".",
                ),
            _ => {
                let text = self.sources.text(self.span());
                self.header_error(
                    &format!("\"{text}\" doesn't belong in the first line of a function."),
                    "write it like \"to area of width by height\".",
                )
            }
        }
    }

    fn header_error<T>(&mut self, message: &str, fix: &str) -> Result<T, Reported> {
        let at_end = matches!(self.kind(), TokenKind::NewLine | TokenKind::End);
        let span = match at_end {
            true => self.tokens[self.at - 1].span,
            false => self.span(),
        };
        self.error(Diagnostic::new(Code::E0122, span, message).fix(fix))
    }
}
