//! The header pass: every function's pattern and every thing's fields, known
//! before bodies are parsed (SPEC.md section 9).

use std::collections::{HashMap, HashSet};

use crate::ast::{BuiltIn, Mode, Name, TypeName, TypeNameKind};
use crate::diagnostic::{Code, Diagnostic};
use crate::similar::similar;
use crate::source::{Sources, Span};
use crate::token::{Symbol, Token, TokenKind, Word};
use crate::types;

/// How many lists can be inside each other.
pub const DEEPEST_TYPE: u32 = 50;

/// Counts the functions a program defines.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FunctionId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Function {
    /// `copy of _`
    Copy,
    /// `count of _` and the like.
    BuiltIn(BuiltIn),
    /// `add _ to changing _`
    Add,
    /// `remove at _ from changing _`
    Remove,
    /// Defined by the program.
    Defined(FunctionId),
    /// Defined by a header with an error in it, which is already reported.
    Broken,
}

pub struct Header {
    pub name: String,
    pub parameters: Vec<Parameter>,
    pub written_result: Option<TypeName>,
    /// Whether it says `or fails`. Without a written result it says
    /// `returns nothing or fails`.
    pub can_fail: bool,
    pub is_public: bool,
    pub function: Function,
    /// Where the name is written. Built-in functions have no place.
    pub span: Option<Span>,
}

pub struct Parameter {
    /// Only the first parameter can go without one.
    pub connector: Option<Word>,
    pub mode: Mode,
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
                mode: Mode::Look,
                name: "value".into(),
                span: None,
                written_type: None,
            })
            .collect();
        Header {
            name: name.into(),
            parameters,
            written_result: None,
            can_fail: false,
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
            if parameter.mode == Mode::Change {
                pattern += " changing";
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

/// A thing and its fields, as they were written.
pub struct Thing {
    pub name: Name,
    pub fields: Vec<(Name, TypeName)>,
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
    pub things: Vec<Thing>,
    things_by_name: HashMap<String, usize>,
    /// The token each thing's definition starts with.
    thing_starts: HashSet<usize>,
}

impl Headers {
    pub fn thing(&self, name: &str) -> Option<&Thing> {
        self.things_by_name.get(name).map(|&at| &self.things[at])
    }

    pub fn is_thing_at(&self, token: usize) -> bool {
        self.thing_starts.contains(&token)
    }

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
        // What other languages call the built-in functions.
        let own = match name {
            "len" | "length" | "size" => "count of _",
            "avg" | "mean" => "average of _",
            "min" | "minimum" => "smallest of _",
            "max" | "maximum" => "largest of _",
            "sqrt" => "root of _",
            "append" | "push" | "insert" => "add _ to changing _",
            _ => {
                return match similar(name, self.by_name.keys().map(String::as_str)) {
                    Some(similar) => error.fix(format!("did you mean {similar}?")),
                    None => error,
                };
            }
        };
        error.fix(format!("write \"{own}\"."))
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
        things: Vec::new(),
        things_by_name: HashMap::new(),
        thing_starts: HashSet::new(),
    };
    headers.add(Header::built_in("copy", &[Some(Word::Of)], Function::Copy));
    for function in BuiltIn::ALL {
        headers.add(Header::built_in(
            function.name(),
            &[Some(Word::Of)],
            Function::BuiltIn(function),
        ));
    }
    let mut add = Header::built_in("add", &[None, Some(Word::To)], Function::Add);
    add.parameters[0].mode = Mode::Take;
    add.parameters[1].mode = Mode::Change;
    headers.add(add);
    let places = [Some(Word::At), Some(Word::From)];
    let mut remove = Header::built_in("remove", &places, Function::Remove);
    remove.parameters[1].mode = Mode::Change;
    headers.add(remove);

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
            TokenKind::Word(Word::Thing) if line_start && depth == 0 && !reader.next_is_store() => {
                reader.thing(start, &mut headers);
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
        self.skip_to_line_end();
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

    fn skip_to_line_end(&mut self) {
        while !matches!(self.kind(), TokenKind::NewLine | TokenKind::End) {
            self.at += 1;
        }
    }

    /// `thing Reading` and the lines under it.
    fn thing(&mut self, start: usize, headers: &mut Headers) {
        headers.thing_starts.insert(start);
        let name = self.thing_name();
        self.skip_to_line_end();
        self.at += usize::from(*self.kind() == TokenKind::NewLine);
        let mut thing = name.ok().map(|name| Thing {
            name,
            fields: Vec::new(),
        });
        if *self.kind() == TokenKind::Indent {
            self.at += 1;
            let fields = self.fields();
            if let Some(thing) = &mut thing {
                thing.fields = fields;
            }
        } else if let Some(thing) = &thing {
            self.errors.push(
                Diagnostic::new(
                    Code::E0127,
                    thing.name.span,
                    format!(
                        "{} has no fields: nothing is indented under it.",
                        thing.name.text
                    ),
                )
                .fix("write each field on its own line under it, like \"temp: Float\"."),
            );
        }
        let Some(thing) = thing else { return };
        let Name { text, span } = &thing.name;
        let taken = match headers.thing(text) {
            Some(first) => Some(format!(
                "There is already a thing called {text}, on line {}.",
                self.sources.line(first.name.span)
            )),
            None => types::is_built_in(text).then(|| {
                format!("{text} is a type built into Flowt, so a thing can't have that name.")
            }),
        };
        if let Some(message) = taken {
            let error = Diagnostic::new(Code::E0231, *span, message);
            self.errors.push(error.fix("give this one another name."));
            return;
        }
        let at = headers.things.len();
        headers.things_by_name.insert(text.clone(), at);
        headers.things.push(thing);
    }

    fn thing_name(&mut self) -> Result<Name, Reported> {
        self.at += 1;
        let span = self.span();
        let text = match self.kind() {
            TokenKind::TypeName(name) => name.clone(),
            TokenKind::Name(name) => {
                let fixed = name[..1].to_uppercase() + &name[1..];
                return self.error(
                    Diagnostic::new(
                        Code::E0110,
                        span,
                        format!("Things start with a capital letter, and {name} doesn't."),
                    )
                    .fix(format!("write {fixed}.")),
                );
            }
            TokenKind::Word(word) => return self.error(reserved(*word, span, "a thing")),
            _ => {
                return self.thing_error(
                    "The thing's name should follow \"thing\".",
                    "write it like \"thing Reading\", with its fields under it.",
                );
            }
        };
        self.at += 1;
        match self.kind() {
            TokenKind::NewLine | TokenKind::End => Ok(Name { text, span }),
            TokenKind::Symbol(Symbol::Colon) => self.thing_error(
                "This colon doesn't belong here.",
                "leave it out. Indentation alone marks a block.",
            ),
            _ => self.thing_error(
                "Only the thing's name goes on this line.",
                "write each field on its own line under it, like \"temp: Float\".",
            ),
        }
    }

    /// The lines under a thing, up to and including the `Outdent`.
    fn fields(&mut self) -> Vec<(Name, TypeName)> {
        let mut fields: Vec<(Name, TypeName)> = Vec::new();
        let mut depth = 0;
        let mut explained = false;
        loop {
            match self.kind() {
                TokenKind::End => return fields,
                TokenKind::Outdent if depth == 0 => {
                    self.at += 1;
                    return fields;
                }
                TokenKind::Outdent => {
                    depth -= 1;
                    self.at += 1;
                }
                TokenKind::Indent => {
                    depth += 1;
                    self.at += 1;
                    if !explained {
                        explained = true;
                        let _ = self.thing_error::<()>(
                            "This line is indented deeper than the field above it.",
                            "line it up with the other fields.",
                        );
                    }
                }
                _ => {
                    if depth == 0 {
                        let field = self.field();
                        explained = field.is_err();
                        if let Ok(field) = field {
                            self.check_twice(&fields, &field.0);
                            fields.push(field);
                        }
                    }
                    self.skip_to_line_end();
                    self.at += usize::from(*self.kind() == TokenKind::NewLine);
                }
            }
        }
    }

    fn check_twice(&mut self, fields: &[(Name, TypeName)], name: &Name) {
        if let Some((first, _)) = fields.iter().find(|(other, _)| other.text == name.text) {
            let line = self.sources.line(first.span);
            self.errors.push(
                Diagnostic::new(
                    Code::E0232,
                    name.span,
                    format!(
                        "There is already a field called {} on line {line}.",
                        name.text
                    ),
                )
                .fix("give each field its own name."),
            );
        }
    }

    /// `temp: Float`
    fn field(&mut self) -> Result<(Name, TypeName), Reported> {
        const FORM: &str = "write it like \"temp: Float\".";
        let span = self.span();
        let next = &self.tokens[self.at + 1].kind;
        let text = match self.kind() {
            TokenKind::Name(name) => name.clone(),
            TokenKind::TypeName(ty) => match next {
                TokenKind::Name(name) => {
                    let fix = format!("write \"{name}: {ty}\".");
                    return self.thing_error("A field's name comes before its type.", &fix);
                }
                _ => return self.error(capital_letter(ty, span)),
            },
            TokenKind::Word(Word::To | Word::Public)
                if *next != TokenKind::Symbol(Symbol::Colon) =>
            {
                return self.thing_error(
                    "A thing only holds fields, so a function can't be inside it.",
                    "move the function out, and give it the thing: \"to area of room\".",
                );
            }
            TokenKind::Word(word) => return self.error(reserved(*word, span, "a field")),
            _ => return self.thing_error("Each line in a thing is one field.", FORM),
        };
        self.at += 1;
        const NO_VALUE: &str =
            "A field only has a type here. It gets its value when the thing is made.";
        match self.kind() {
            TokenKind::Symbol(Symbol::Colon) => self.at += 1,
            TokenKind::Symbol(Symbol::Equal) => return self.thing_error(NO_VALUE, FORM),
            _ => {
                let message = format!("{text} needs a colon and then its type.");
                let fix = format!("write it like \"{text}: Float\".");
                return self.thing_error(&message, &fix);
            }
        }
        let written_type = self.type_name(Code::E0127, "the colon")?;
        match self.kind() {
            TokenKind::NewLine | TokenKind::End => Ok((Name { text, span }, written_type)),
            TokenKind::Symbol(Symbol::Equal) => self.thing_error(NO_VALUE, FORM),
            _ => self.thing_error("Each field goes on its own line.", FORM),
        }
    }

    fn thing_error<T>(&mut self, message: &str, fix: &str) -> Result<T, Reported> {
        let span = self.here_or_before();
        self.error(Diagnostic::new(Code::E0127, span, message).fix(fix))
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
        let (written_result, can_fail) = match self.eat_word(Word::Returns) {
            true => self.result()?,
            false => (None, false),
        };
        self.end(&function_name)?;
        Ok(Header {
            name: function_name,
            parameters,
            written_result,
            can_fail,
            is_public,
            function: Function::Defined(FunctionId(0)),
            span: Some(span),
        })
    }

    /// What follows `returns`, and whether it says `or fails`.
    fn result(&mut self) -> Result<(Option<TypeName>, bool), Reported> {
        const NOTHING_OR_FAILS: &str = "write \"returns nothing or fails\".";
        let start = self.span();
        let mut written = None;
        match self.kind() {
            TokenKind::Word(Word::Nothing) => {
                self.at += 1;
                if !self.is_or(Word::Fails) {
                    let is_or = matches!(self.kind(), TokenKind::Word(Word::Or));
                    let message = match is_or {
                        true => "The type comes first, and then \"or nothing\".",
                        false => "A function that returns nothing just leaves out \"returns\".",
                    };
                    let error = Diagnostic::new(Code::E0131, start, message);
                    return self.error(match self.kind() {
                        TokenKind::Word(Word::Or) => {
                            error.fix("write it like \"returns Int or nothing\".")
                        }
                        _ => error.fix(
                            "leave it out, or write \"returns nothing or fails\" if it can fail.",
                        ),
                    });
                }
            }
            TokenKind::Word(Word::Fails) => {
                let error = Diagnostic::new(
                    Code::E0131,
                    start,
                    "What the function returns when it doesn't fail is missing here.",
                );
                return self.error(error.fix(NOTHING_OR_FAILS));
            }
            _ => {
                let result = read_maybe(self.tokens, &mut self.at, Code::E0122, "\"returns\"", 0);
                written = Some(result.or_else(|error| self.error(error))?);
            }
        }
        let can_fail = self.is_or(Word::Fails);
        if !can_fail {
            return Ok((written, false));
        }
        let or = self.span();
        self.at += 2;
        let is_maybe = written
            .as_ref()
            .is_some_and(|written| matches!(written.kind, TypeNameKind::Maybe(_)));
        if is_maybe || self.is_or(Word::Nothing) {
            return self.error(both(or));
        }
        Ok((written, true))
    }

    /// Whether this is `or` with this word after it.
    fn is_or(&self, word: Word) -> bool {
        is_or(self.tokens, self.at, word)
    }

    fn parameter(&mut self, connector: Option<Word>) -> Result<Parameter, Reported> {
        let before = match self.kind() {
            TokenKind::Word(word @ (Word::Changing | Word::Take)) => Some(*word),
            _ => connector,
        };
        let mode = if self.eat_word(Word::Changing) {
            Mode::Change
        } else if self.eat_word(Word::Take) {
            Mode::Take
        } else {
            Mode::Look
        };
        match self.kind() {
            TokenKind::Word(Word::Changing | Word::Take) => {
                return self.header_error(
                    "Only one of \"changing\" and \"take\" can go before a parameter.",
                    "keep \"take\" if the function keeps the value. It can also change what it takes.",
                );
            }
            TokenKind::Word(Word::Give) => return self.give_in_header(),
            _ => {}
        }
        let span = self.span();
        let name = match self.kind() {
            TokenKind::Name(name) => name.clone(),
            TokenKind::Word(word) => return self.error(reserved(*word, span, "a parameter")),
            TokenKind::TypeName(name) => return self.error(capital_letter(name, span)),
            _ => {
                let example = match before {
                    Some(Word::Changing) => "to reset changing reading",
                    Some(Word::Take) => "to archive take log",
                    _ => "to area of width by height",
                };
                let before = before.map_or("to", Word::text);
                return self.header_error(
                    &format!("A parameter's name should follow \"{before}\"."),
                    &format!("write it like \"{example}\"."),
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
            written_type = Some(self.type_name(Code::E0122, "the colon")?);
        }
        Ok(Parameter {
            connector,
            mode,
            name,
            span: Some(span),
            written_type,
        })
    }

    fn give_in_header<T>(&mut self) -> Result<T, Reported> {
        self.header_error(
            "\"give\" goes where a function is called. The function itself says \"take\".",
            "write \"take\" here.",
        )
    }

    fn type_name(&mut self, code: Code, after: &str) -> Result<TypeName, Reported> {
        read_type(self.tokens, &mut self.at, code, after).or_else(|error| self.error(error))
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
            TokenKind::Word(Word::Give) => self.give_in_header(),
            TokenKind::Name(_)
            | TokenKind::Symbol(Symbol::Comma)
            | TokenKind::Word(Word::And | Word::Changing | Word::Take) => self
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
        let span = self.here_or_before();
        self.error(Diagnostic::new(Code::E0122, span, message).fix(fix))
    }

    /// This token, or the last one of the line if there is none.
    fn here_or_before(&self) -> Span {
        here_or_before(self.tokens, self.at)
    }
}

fn here_or_before(tokens: &[Token], at: usize) -> Span {
    match tokens[at].kind {
        TokenKind::NewLine | TokenKind::End => tokens[at - 1].span,
        _ => tokens[at].span,
    }
}

fn is_or(tokens: &[Token], at: usize, word: Word) -> bool {
    tokens[at].kind == TokenKind::Word(Word::Or) && tokens[at + 1].kind == TokenKind::Word(word)
}

/// The error for `or nothing` together with `or fails`.
fn both(span: Span) -> Diagnostic {
    Diagnostic::new(
        Code::E0131,
        span,
        "A function says \"or nothing\" or \"or fails\", and not both.",
    )
    .fix("use \"or fails\" with a reason for what is missing too.")
}

/// Reads the type of a value, such as `Int`, `List of Text` or
/// `Int or nothing`, and moves `at` past it.
pub fn read_type(
    tokens: &[Token],
    at: &mut usize,
    code: Code,
    after: &str,
) -> Result<TypeName, Diagnostic> {
    let ty = read_maybe(tokens, at, code, after, 0)?;
    no_fails(tokens, *at)?;
    Ok(ty)
}

/// Only the result of a function can say `or fails`.
fn no_fails(tokens: &[Token], at: usize) -> Result<(), Diagnostic> {
    if !is_or(tokens, at, Word::Fails) {
        return Ok(());
    }
    Err(Diagnostic::new(
        Code::E0131,
        tokens[at].span.to(tokens[at + 1].span),
        "Only a function can fail, so \"or fails\" goes at the end of its first line.",
    )
    .fix("write \"or nothing\" for a value that may be missing."))
}

/// A type with any `or nothing` after it. `depth` counts what it is inside.
fn read_maybe(
    tokens: &[Token],
    at: &mut usize,
    code: Code,
    after: &str,
    depth: u32,
) -> Result<TypeName, Diagnostic> {
    let ty = read_lists(tokens, at, code, after, depth)?;
    let or = tokens[*at].span;
    if tokens[*at].kind != TokenKind::Word(Word::Or) || is_or(tokens, *at, Word::Fails) {
        return Ok(ty);
    }
    if !is_or(tokens, *at, Word::Nothing) {
        let error = Diagnostic::new(Code::E0131, or, "This can't come after a type.");
        return Err(error.fix(
            "write \"or nothing\" if the value may be missing, or \"or fails\" at the end of the first line of a function that can fail.",
        ));
    }
    let nothing = tokens[*at + 1].span;
    *at += 2;
    if is_or(tokens, *at, Word::Fails) {
        return Err(both(tokens[*at].span));
    }
    let again = tokens[*at].kind == TokenKind::Word(Word::Or);
    if again || matches!(ty.kind, TypeNameKind::Maybe(_)) {
        return Err(Diagnostic::new(
            Code::E0131,
            if again { tokens[*at].span } else { or },
            "This type already says \"or nothing\".",
        )
        .fix("say it once."));
    }
    Ok(TypeName {
        span: ty.span.to(nothing),
        kind: TypeNameKind::Maybe(Box::new(ty)),
    })
}

/// A type with any `List of` before it.
fn read_lists(
    tokens: &[Token],
    at: &mut usize,
    code: Code,
    after: &str,
    depth: u32,
) -> Result<TypeName, Diagnostic> {
    let mut lists = Vec::new();
    loop {
        let span = tokens[*at].span;
        if depth + lists.len() as u32 > DEEPEST_TYPE {
            return Err(Diagnostic::new(
                Code::E0118,
                span,
                "This type is nested too deeply to follow.",
            )
            .fix("put the inner lists in a thing."));
        }
        let ty = match &tokens[*at].kind {
            TokenKind::TypeName(name) if name == "List" => {
                *at += 1;
                if tokens[*at].kind != TokenKind::Word(Word::Of) {
                    return Err(Diagnostic::new(
                        code,
                        span,
                        "This list doesn't say what it holds.",
                    )
                    .fix("write what is in it, like \"List of Int\"."));
                }
                *at += 1;
                lists.push(span);
                continue;
            }
            TokenKind::TypeName(name) => {
                *at += 1;
                TypeName {
                    kind: TypeNameKind::Named(name.clone()),
                    span,
                }
            }
            TokenKind::Symbol(Symbol::Open) => {
                let depth = depth + lists.len() as u32 + 1;
                read_in_parentheses(tokens, at, code, depth)?
            }
            TokenKind::Word(Word::Nothing) => {
                return Err(Diagnostic::new(
                    Code::E0131,
                    span,
                    "\"nothing\" isn't a type by itself.",
                )
                .fix("write the type of what may be missing first, like \"Int or nothing\"."));
            }
            kind => {
                let span = here_or_before(tokens, *at);
                let error = match lists.is_empty() {
                    true => Diagnostic::new(code, span, format!("A type should follow {after}.")),
                    false => Diagnostic::new(code, span, "What the list holds should come here."),
                };
                return Err(match kind {
                    TokenKind::Symbol(Symbol::OpenList) => {
                        error.fix("write a type for lists like \"List of Int\".")
                    }
                    _ => error.fix("write a type such as Int, Float, Bool or Text."),
                });
            }
        };
        let lists = lists.into_iter().rev();
        return Ok(lists.fold(ty, |item, list: Span| TypeName {
            span: list.to(item.span),
            kind: TypeNameKind::List(Box::new(item)),
        }));
    }
}

/// `(Int or nothing)`, as what a list holds.
fn read_in_parentheses(
    tokens: &[Token],
    at: &mut usize,
    code: Code,
    depth: u32,
) -> Result<TypeName, Diagnostic> {
    let open = tokens[*at].span;
    *at += 1;
    let ty = read_maybe(tokens, at, code, "this (", depth)?;
    no_fails(tokens, *at)?;
    let close = tokens[*at].span;
    if tokens[*at].kind != TokenKind::Symbol(Symbol::Close) {
        return Err(
            Diagnostic::new(Code::E0131, open, "This ( is never closed.")
                .fix("add ) after the type."),
        );
    }
    *at += 1;
    if !matches!(ty.kind, TypeNameKind::Maybe(_)) {
        return Err(Diagnostic::new(
            Code::E0131,
            open.to(close),
            "These parentheses change nothing. They only go around \"or nothing\" in a list.",
        )
        .fix("leave them out."));
    }
    Ok(TypeName {
        kind: ty.kind,
        span: open.to(close),
    })
}
