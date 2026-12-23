//! The header pass: every function's pattern and every thing's fields, known
//! before bodies are parsed (SPEC.md section 9).

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::rc::Rc;

use crate::ast::{BuiltIn, FunctionTypeName, Mode, Name, TypeName, TypeNameKind};
use crate::diagnostic::{Code, Diagnostic};
use crate::library::{PARTS, Part, Use};
use crate::similar::similar;
use crate::source::{FileId, Sources, Span};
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
    /// `remove _ from changing _`, for sets
    RemoveValue,
    /// Defined by the program.
    Defined(FunctionId),
    /// In a name, whose type says how it is called.
    Value,
    /// Defined by a header with an error in it, which is already reported.
    Broken,
}

pub struct Header {
    pub name: String,
    pub parameters: Vec<Parameter>,
    pub written_result: Option<TypeName>,
    /// The names it gives to types that can be anything.
    pub any: Vec<Name>,
    /// The ones that it needs to compare with `<`.
    pub compares: Vec<Name>,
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
            any: Vec::new(),
            compares: Vec::new(),
            can_fail: false,
            is_public: false,
            function,
            span: None,
        }
    }

    /// How the function in a name is called.
    pub fn of_value(name: &Name, written: &FunctionTypeName) -> Header {
        let parameters = written.parameters.iter();
        Header {
            parameters: parameters
                .map(|(connector, mode, _)| Parameter {
                    connector: Some(*connector),
                    mode: *mode,
                    name: "value".into(),
                    span: None,
                    written_type: None,
                })
                .collect(),
            can_fail: written.can_fail,
            span: Some(name.span),
            ..Header::built_in(&name.text, &[], Function::Value)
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

    /// The name as errors show it. `Int` alone would look like the type.
    pub fn shown(&self) -> String {
        match self.name.starts_with(char::is_uppercase) {
            true => format!("\"{} from\"", self.name),
            false => self.name.clone(),
        }
    }

    /// Whether it changes one of the values it is given.
    pub fn changes_something(&self) -> bool {
        self.parameters.iter().any(|p| p.mode == Mode::Change)
    }

    /// Whether it is only ever checked for one set of types.
    pub fn has_one_form(&self) -> bool {
        self.any.is_empty() && self.parameters.iter().all(|p| p.written_type.is_some())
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

/// A thing or a choice, as it was written.
pub struct Thing {
    pub name: Name,
    /// The names it gives to types that can be anything, and the word before
    /// each of them.
    pub any: Vec<(Word, Name)>,
    /// For a choice, the fields of all its shapes, one shape after the other.
    pub fields: Vec<(Name, TypeName)>,
    /// Only a choice has these.
    pub shapes: Vec<Shape>,
}

/// A shape of a choice.
pub struct Shape {
    pub name: Name,
    /// Which fields of the choice belong to it.
    pub fields: Range<usize>,
}

/// A header found in the tokens.
#[derive(Clone, Copy)]
pub struct Definition {
    /// Missing when the header has an error.
    pub function: Option<FunctionId>,
    /// The token after the header.
    pub end: usize,
}

/// The headers of a program and of the library that it uses. The files are read
/// one after the other, the program last. What names mean and where definitions
/// are is about the file that was read last.
#[derive(Default)]
pub struct Headers {
    headers: Vec<Rc<Header>>,
    defined: Vec<usize>,
    pub things: Vec<Thing>,
    things_by_name: HashMap<String, usize>,
    /// The choice that each shape belongs to.
    shapes: HashMap<String, usize>,
    /// What this file can call.
    by_name: HashMap<String, usize>,
    /// By the token each definition starts with.
    definitions: HashMap<usize, Definition>,
    /// The token each thing's definition starts with.
    thing_starts: HashSet<usize>,
}

impl Headers {
    pub fn thing(&self, name: &str) -> Option<&Thing> {
        self.things_by_name.get(name).map(|&at| &self.things[at])
    }

    /// Where a thing or a choice is in `things`.
    pub fn thing_number(&self, name: &str) -> Option<usize> {
        self.things_by_name.get(name).copied()
    }

    /// The choice that has a shape with this name.
    pub fn choice_with(&self, shape: &str) -> Option<&Thing> {
        self.shapes.get(shape).map(|&at| &self.things[at])
    }

    /// The error for a type used as a value, if this is one of the program's
    /// own, or looks like one of its shapes.
    pub fn type_as_value(&self, name: &str, span: Span) -> Option<Diagnostic> {
        let Some(thing) = self.thing(name) else {
            let similar = similar(name, self.shapes.keys().map(String::as_str))?;
            let message = format!("There is no shape called {name}.");
            let error = Diagnostic::new(Code::E0110, span, message);
            return Some(error.fix(format!("did you mean {similar}?")));
        };
        if thing.shapes.is_empty() {
            let message = format!("{name} is a kind of thing, and not a value by itself.");
            let fields: Vec<String> = (thing.fields.iter())
                .map(|(field, _)| format!("{}: ...", field.text))
                .collect();
            let error = Diagnostic::new(Code::E0110, span, message);
            return Some(error.fix(format!("make one: \"{name}({})\".", fields.join(", "))));
        }
        let message = format!("{name} is a choice, and not a value by itself.");
        let shapes: Vec<&str> = thing.shapes.iter().map(|s| &s.name.text[..]).collect();
        let error = Diagnostic::new(Code::E0110, span, message);
        Some(error.fix(format!("use one of its shapes: {}.", shapes.join(", "))))
    }

    pub fn is_thing_at(&self, token: usize) -> bool {
        self.thing_starts.contains(&token)
    }

    pub fn get(&self, name: &str) -> Option<&Header> {
        self.by_name.get(name).map(|&at| &*self.headers[at])
    }

    pub fn get_shared(&self, name: &str) -> Option<Rc<Header>> {
        self.by_name.get(name).map(|&at| self.headers[at].clone())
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
        if let Some(part) = Part::with(name) {
            return error.fix(part.missing_use(name));
        }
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
        self.headers.push(Rc::new(header));
    }

    /// Reads the headers in one more file, which can call the public functions
    /// in the files that it `uses`.
    pub fn read(
        &mut self,
        tokens: &[Token],
        uses: &[FileId],
        sources: &Sources,
    ) -> Vec<Diagnostic> {
        if self.headers.is_empty() {
            self.headers = built_in().into_iter().map(Rc::new).collect();
        }
        self.by_name.clear();
        self.definitions.clear();
        self.thing_starts.clear();
        let first = self.headers.len();
        for (at, header) in self.headers.iter().enumerate() {
            let is_used = |span: Span| header.is_public && uses.contains(&span.file);
            if header.span.is_none_or(is_used) {
                self.by_name.insert(header.name.clone(), at);
            }
        }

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
            let starts = line_start && depth == 0 && !reader.next_is_store();
            match reader.kind() {
                TokenKind::Indent => depth += 1,
                TokenKind::Outdent => depth -= 1,
                TokenKind::NewLine => {
                    line_start = true;
                    reader.at += 1;
                    continue;
                }
                TokenKind::Word(Word::To | Word::Public) if starts => {
                    reader.definition(start, self);
                }
                TokenKind::Word(Word::Thing) if starts => reader.thing(start, self),
                TokenKind::Word(Word::Choice) if starts => reader.choice(start, self),
                _ => {}
            }
            if reader.at == start {
                line_start = matches!(reader.kind(), TokenKind::Indent | TokenKind::Outdent);
                reader.at += 1;
            }
        }
        let mut errors = reader.errors;
        self.check_parameters(first, &mut errors);
        errors
    }

    /// Parameters can't take the name of a function that keeps its name, and
    /// that is only known once every header is read.
    fn check_parameters(&self, first: usize, errors: &mut Vec<Diagnostic>) {
        for header in &self.headers[first..] {
            for parameter in &header.parameters {
                let is_function = (parameter.written_type.as_ref())
                    .is_some_and(|ty| matches!(ty.kind, TypeNameKind::Function(_)));
                let taken = (self.get(&parameter.name))
                    .is_some_and(|header| header.owns_name() || is_function);
                if let Some(span) = parameter.span.filter(|_| taken) {
                    errors.push(name_taken(&parameter.name, span));
                }
            }
        }
    }
}

/// The functions that every program has.
fn built_in() -> Vec<Header> {
    let of = [Some(Word::Of)];
    let mut headers = vec![Header::built_in("copy", &of, Function::Copy)];
    headers.extend(
        BuiltIn::ALL
            .map(|function| Header::built_in(function.name(), &of, Function::BuiltIn(function))),
    );
    let mut add = Header::built_in("add", &[None, Some(Word::To)], Function::Add);
    add.parameters[0].mode = Mode::Take;
    add.parameters[1].mode = Mode::Change;
    headers.push(add);
    let places = [Some(Word::At), Some(Word::From)];
    let mut remove = Header::built_in("remove", &places, Function::Remove);
    remove.parameters[1].mode = Mode::Change;
    headers.push(remove);
    headers
}

/// The `use` lines at the start of a file.
pub fn uses(tokens: &[Token], sources: &Sources) -> (Vec<Use>, Vec<Diagnostic>) {
    let mut reader = Reader {
        tokens,
        at: 0,
        sources,
        errors: Vec::new(),
    };
    let mut uses: Vec<Use> = Vec::new();
    while *reader.kind() == TokenKind::Word(Word::Use) && !reader.next_is_store() {
        if let Ok(found) = reader.use_line(&uses) {
            uses.push(found);
        }
        reader.skip_to_line_end();
        reader.at += usize::from(*reader.kind() == TokenKind::NewLine);
    }
    (uses, reader.errors)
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

    /// `use files`
    fn use_line(&mut self, before: &[Use]) -> Result<Use, Reported> {
        const FORM: &str = "write one part of the library on each line, like \"use files\".";
        self.at += 1;
        let span = self.span();
        let name = match self.kind() {
            TokenKind::Name(name) | TokenKind::TypeName(name) => name,
            _ => {
                let message = "The name of a part of the library should follow \"use\".";
                let error = Diagnostic::new(Code::E0132, self.here_or_before(), message);
                return self.error(error.fix(FORM));
            }
        };
        self.at += 1;
        if !matches!(self.kind(), TokenKind::NewLine | TokenKind::End) {
            let message = format!("Only one name goes after \"use\", and {name} is it.");
            let error = Diagnostic::new(Code::E0132, self.span(), message);
            return self.error(error.fix(FORM));
        }
        let Some(part) = Part::find(name) else {
            let message = format!("The library has no part called {name}.");
            let error = Diagnostic::new(Code::E0133, span, message);
            let names = PARTS.iter().map(|part| part.name);
            return self.error(match similar(name, names) {
                Some(similar) => error.fix(format!("did you mean {similar}?")),
                None => error
                    .fix("use \"files\", \"input\", \"lists\", \"random\", \"text\" or \"time\"."),
            });
        };
        if let Some(first) = before.iter().find(|other| other.part.name == name) {
            let line = self.sources.line(first.span);
            let message = format!("Line {line} already says to use {name}.");
            let error = Diagnostic::new(Code::E0134, span, message);
            return self.error(error.fix("leave out this line."));
        }
        Ok(Use { part, span })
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
                    Some(first) if first.file != span.file => format!(
                        "\"use {}\" already brings in a function called {name}.",
                        self.sources.file(first.file).path
                    ),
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
        let name = self.thing_name(Word::Thing);
        self.skip_to_line_end();
        self.at += usize::from(*self.kind() == TokenKind::NewLine);
        let mut thing = name.ok().map(|(name, any)| Thing {
            name,
            any,
            fields: Vec::new(),
            shapes: Vec::new(),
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
        if self.check_type_name(&thing.name, headers, "a thing") {
            let at = headers.things.len();
            headers.things_by_name.insert(thing.name.text.clone(), at);
            headers.things.push(thing);
        }
    }

    /// Whether a thing, a choice or a shape can have this name.
    fn check_type_name(&mut self, name: &Name, headers: &Headers, what: &str) -> bool {
        let Name { text, span } = name;
        let shape = headers.choice_with(text).and_then(|choice| {
            let shape = choice
                .shapes
                .iter()
                .find(|shape| shape.name.text == *text)?;
            Some((&shape.name, "a shape"))
        });
        let thing = headers.thing(text).map(|thing| {
            let what = match thing.shapes.is_empty() {
                true => "a thing",
                false => "a choice",
            };
            (&thing.name, what)
        });
        let message = match thing.or(shape) {
            Some((first, kind)) if first.span.file != span.file => format!(
                "\"use {}\" already brings in {kind} called {text}.",
                self.sources.file(first.span.file).path
            ),
            Some((first, kind)) => format!(
                "There is already {kind} called {text}, on line {}.",
                self.sources.line(first.span)
            ),
            None if types::is_built_in(text) => {
                format!("{text} is a type built into Flowt, so {what} can't have that name.")
            }
            None => return true,
        };
        let error = Diagnostic::new(Code::E0231, *span, message);
        self.errors.push(error.fix("give this one another name."));
        false
    }

    /// `choice Payment`, its shapes under it, and their fields under them.
    fn choice(&mut self, start: usize, headers: &mut Headers) {
        const FORM: &str = "write each shape on its own line under it, like \"Cash\", and the fields of a shape under that.";
        headers.thing_starts.insert(start);
        let name = self.thing_name(Word::Choice).ok();
        let has_name = name.is_some();
        let (name, any) = name.unwrap_or_else(|| {
            let text = String::new();
            let span = self.tokens[start].span;
            (Name { text, span }, Vec::new())
        });
        self.skip_to_line_end();
        self.at += usize::from(*self.kind() == TokenKind::NewLine);
        let mut choice = Thing {
            name,
            any,
            fields: Vec::new(),
            shapes: Vec::new(),
        };
        if *self.kind() != TokenKind::Indent {
            if has_name {
                let message = format!(
                    "{} has no shapes: nothing is indented under it.",
                    choice.name.text
                );
                let error = Diagnostic::new(Code::E0135, choice.name.span, message);
                self.errors.push(error.fix(FORM));
            }
            return;
        }
        self.at += 1;
        while !matches!(self.kind(), TokenKind::Outdent | TokenKind::End) {
            let shape = self.shape_name().ok();
            self.skip_to_line_end();
            self.at += usize::from(*self.kind() == TokenKind::NewLine);
            let mut fields = Vec::new();
            if *self.kind() == TokenKind::Indent {
                self.at += 1;
                fields = self.fields();
            }
            let Some(name) = shape else { continue };
            let is_twice = |other: &Shape| other.name.text == name.text;
            if let Some(first) = choice.shapes.iter().find(|other| is_twice(other)) {
                let line = self.sources.line(first.name.span);
                let message = format!(
                    "There is already a shape called {}, on line {line}.",
                    name.text
                );
                let error = Diagnostic::new(Code::E0231, name.span, message);
                self.errors.push(error.fix("give this one another name."));
                continue;
            }
            if name.text == choice.name.text {
                let message = format!("{} is the name of the choice itself.", name.text);
                let error = Diagnostic::new(Code::E0231, name.span, message);
                self.errors.push(error.fix("give this shape another name."));
                continue;
            }
            if self.check_type_name(&name, headers, "a shape") {
                let first = choice.fields.len();
                choice.fields.extend(fields);
                let fields = first..choice.fields.len();
                choice.shapes.push(Shape { name, fields });
            }
        }
        self.at += usize::from(*self.kind() == TokenKind::Outdent);
        if !has_name || choice.shapes.is_empty() {
            return;
        }
        if self.check_type_name(&choice.name, headers, "a choice") {
            let at = headers.things.len();
            headers.things_by_name.insert(choice.name.text.clone(), at);
            for shape in &choice.shapes {
                headers.shapes.insert(shape.name.text.clone(), at);
            }
            headers.things.push(choice);
        }
    }

    fn shape_name(&mut self) -> Result<Name, Reported> {
        let span = self.span();
        let text = match self.kind() {
            TokenKind::TypeName(name) => name.clone(),
            TokenKind::Name(name) => {
                let fixed = name[..1].to_uppercase() + &name[1..];
                let is_field = self.next_is_store();
                let message = match is_field {
                    true => format!("{name} is a field, and it isn't under a shape here."),
                    false => format!("Shapes start with a capital letter, and {name} doesn't."),
                };
                let error = Diagnostic::new(Code::E0135, span, message);
                return self.error(match is_field {
                    true => error.fix("indent it under the shape that it belongs to."),
                    false => error.fix(format!("write {fixed}.")),
                });
            }
            TokenKind::Word(word) => return self.error(reserved(*word, span, "a shape")),
            _ => {
                let error = Diagnostic::new(Code::E0135, span, "A shape's name should be here.");
                return self.error(error.fix("write it like \"Cash\", with its fields under it."));
            }
        };
        self.at += 1;
        if matches!(self.kind(), TokenKind::NewLine | TokenKind::End) {
            return Ok(Name { text, span });
        }
        let error = Diagnostic::new(
            Code::E0135,
            self.span(),
            "Only the name of one shape goes on this line.",
        );
        self.error(error.fix(format!(
            "write the fields of {text} on their own lines under it, like \"amount: Float\", and other shapes on lines of their own."
        )))
    }

    /// `with any Item`, after the name of a thing.
    fn any_types(&mut self, thing: &str) -> Result<Vec<(Word, Name)>, Reported> {
        let mut any: Vec<(Word, Name)> = Vec::new();
        while let TokenKind::Word(word) = self.kind()
            && word.is_connector()
        {
            let word = *word;
            if any.is_empty() && word != Word::Of {
                let error = Diagnostic::new(
                    Code::E0138,
                    self.span(),
                    "The first of these words is \"of\".",
                );
                return self.error(error.fix(format!("write it like \"{thing} of any Item\".")));
            }
            self.at += 1;
            if !is_any(self.tokens, self.at) {
                let error = Diagnostic::new(
                    Code::E0138,
                    self.here_or_before(),
                    "Here comes a name for a type that can be anything.",
                );
                return self.error(error.fix(format!("write it like \"{thing} of any Item\".")));
            }
            self.at += 1;
            let span = self.span();
            let TokenKind::TypeName(text) = self.kind() else {
                unreachable!("is_any looked at it");
            };
            self.at += 1;
            let name = Name {
                text: text.clone(),
                span,
            };
            self.check_any(&name, any.iter().map(|(_, other)| other))?;
            any.push((word, name));
        }
        Ok(any)
    }

    /// Whether a type that can be anything can have this name.
    fn check_any<'b>(
        &mut self,
        name: &Name,
        mut before: impl Iterator<Item = &'b Name>,
    ) -> Result<(), Reported> {
        let text = &name.text;
        let error = if types::is_built_in(text) {
            Diagnostic::new(
                Code::E0138,
                name.span,
                format!("{text} is a type already, so it can't stand for any type."),
            )
            .fix("use another name, such as \"any Item\".")
        } else if before.any(|other| other.text == *text) {
            Diagnostic::new(
                Code::E0138,
                name.span,
                format!("\"any\" goes only before the first {text}."),
            )
            .fix("leave it out here, or use another name for another type.")
        } else {
            return Ok(());
        };
        self.error(error)
    }

    /// The name after `thing` or `choice`, with any `of any Item`.
    fn thing_name(&mut self, word: Word) -> Result<(Name, Vec<(Word, Name)>), Reported> {
        let (code, kinds, own, example) = match word {
            Word::Choice => (Code::E0135, "Choices", "shape", "Cash"),
            _ => (Code::E0127, "Things", "field", "temp: Float"),
        };
        let word = word.text();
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
                        format!("{kinds} start with a capital letter, and {name} doesn't."),
                    )
                    .fix(format!("write {fixed}.")),
                );
            }
            TokenKind::Word(other) => {
                return self.error(reserved(*other, span, &format!("a {word}")));
            }
            _ => {
                let error = Diagnostic::new(
                    code,
                    self.here_or_before(),
                    format!("The {word}'s name should follow \"{word}\"."),
                );
                return self.error(error.fix(format!(
                    "write it like \"{word} Reading\", with its {own}s under it."
                )));
            }
        };
        self.at += 1;
        let any = self.any_types(&text)?;
        let span_after = self.span();
        match self.kind() {
            TokenKind::NewLine | TokenKind::End => Ok((Name { text, span }, any)),
            TokenKind::Symbol(Symbol::Colon) => self.error(
                Diagnostic::new(code, span_after, "This colon doesn't belong here.")
                    .fix("leave it out. Indentation alone marks a block."),
            ),
            _ => self.error(
                Diagnostic::new(
                    code,
                    span_after,
                    format!("Only the {word}'s name goes on this line."),
                )
                .fix(format!(
                    "write each {own} on its own line under it, like \"{example}\"."
                )),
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
            // `Int from line` is a function in the library.
            TokenKind::TypeName(name) if self.sources.file(span.file).is_library => name.clone(),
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
        let mut any = Vec::new();
        for written in parameters.iter().filter_map(|p| p.written_type.as_ref()) {
            self.find_any(written, &mut any)?;
        }
        if let Some(result) = &written_result {
            let known = any.len();
            self.find_any(result, &mut any)?;
            if let Some(name) = any.get(known) {
                let message = format!("Nothing in a call says what {} is.", name.text);
                let error = Diagnostic::new(Code::E0138, name.span, message);
                return self.error(error.fix("use \"any\" in the type of a parameter."));
            }
        }
        let compares = match self.eat_word(Word::Needs) {
            true => self.needs(&any)?,
            false => Vec::new(),
        };
        self.end(&function_name)?;
        Ok(Header {
            name: function_name,
            parameters,
            written_result,
            any,
            compares,
            can_fail,
            is_public,
            function: Function::Defined(FunctionId(0)),
            span: Some(span),
        })
    }

    /// Collects the names that `any` gives to types.
    fn find_any(&mut self, written: &TypeName, found: &mut Vec<Name>) -> Result<(), Reported> {
        match &written.kind {
            TypeNameKind::Named(_) => Ok(()),
            TypeNameKind::Any(text) => {
                let name = Name {
                    text: text.clone(),
                    span: written.span,
                };
                self.check_any(&name, found.iter())?;
                found.push(name);
                Ok(())
            }
            TypeNameKind::List(inner) | TypeNameKind::Maybe(inner) => self.find_any(inner, found),
            TypeNameKind::Made(_, parts) => parts
                .iter()
                .try_for_each(|(_, part)| self.find_any(part, found)),
            TypeNameKind::Function(function) => {
                let mut parts = (function.parameters.iter())
                    .map(|(_, _, part)| part)
                    .chain(&function.result);
                parts.try_for_each(|part| self.find_any(part, found))
            }
        }
    }

    /// `needs Item to compare`
    fn needs(&mut self, any: &[Name]) -> Result<Vec<Name>, Reported> {
        const FORM: &str = "write it like \"needs Item to compare\".";
        let mut compares = Vec::new();
        loop {
            let span = self.span();
            let TokenKind::TypeName(text) = self.kind() else {
                let message = "\"needs\" says which type has to have something.";
                let error = Diagnostic::new(Code::E0138, self.here_or_before(), message);
                return self.error(error.fix(FORM));
            };
            if !any.iter().any(|name| name.text == *text) {
                let message = format!("{text} isn't a type that can be anything here.");
                let error = Diagnostic::new(Code::E0138, span, message);
                return self.error(error.fix(format!(
                    "write \"any {text}\" where it first comes in the parameters."
                )));
            }
            self.at += 1;
            let compares_it =
                self.eat_word(Word::To) && *self.kind() == TokenKind::Name("compare".into());
            if !compares_it {
                let message = format!("The only thing to need from {text} is \"to compare\".");
                let error = Diagnostic::new(Code::E0138, self.here_or_before(), message);
                return self.error(error.fix(FORM));
            }
            self.at += 1;
            let text = text.clone();
            compares.push(Name { text, span });
            if !self.eat_word(Word::And) {
                return Ok(compares);
            }
        }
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
            let start = self.kind().clone();
            let written = self.type_name(Code::E0122, "the colon")?;
            let is_function = matches!(written.kind, TypeNameKind::Function(_));
            if is_function && start != TokenKind::Symbol(Symbol::Open) {
                let error = Diagnostic::new(
                    Code::E0122,
                    written.span,
                    "The type of a function needs ( ) around it here, so that it is clear where it ends.",
                );
                let written = self.sources.text(written.span);
                return self.error(error.fix(format!("write \"{name}: ({written})\".")));
            }
            written_type = Some(written);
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

/// Whether this is `any Item`.
fn is_any(tokens: &[Token], at: usize) -> bool {
    tokens[at].kind == TokenKind::Name("any".into())
        && matches!(tokens[at + 1].kind, TokenKind::TypeName(_))
}

/// `of Int`, or `of Int with Text`, after the name of a thing for any type.
fn read_parts(
    tokens: &[Token],
    at: &mut usize,
    code: Code,
    depth: u32,
    most: usize,
) -> Result<Vec<(Word, TypeName)>, Diagnostic> {
    let mut parts = Vec::new();
    while let TokenKind::Word(word) = tokens[*at].kind
        && word.is_connector()
        && parts.len() < most
    {
        // `with b: Int` is the next parameter of a function.
        let is_type = is_any(tokens, *at + 1)
            || matches!(
                tokens[*at + 1].kind,
                TokenKind::TypeName(_) | TokenKind::Symbol(Symbol::Open)
            );
        if !parts.is_empty() && !is_type {
            break;
        }
        *at += 1;
        let after = format!("\"{}\"", word.text());
        parts.push((word, read_lists(tokens, at, code, &after, depth)?));
    }
    Ok(parts)
}

/// `of Int with Text returns Bool or fails`, after the word `function`.
fn read_function(
    tokens: &[Token],
    at: &mut usize,
    code: Code,
    depth: u32,
) -> Result<TypeName, Diagnostic> {
    const FORM: &str = "write it like \"function of Int returns Bool\".";
    let start = tokens[*at].span;
    *at += 1;
    let mut parameters = Vec::new();
    while let TokenKind::Word(connector) = tokens[*at].kind
        && connector.is_connector()
    {
        let (mode, word) = match tokens[*at + 1].kind {
            TokenKind::Word(word @ Word::Changing) => (Mode::Change, word),
            TokenKind::Word(word @ Word::Take) => (Mode::Take, word),
            _ => (Mode::Look, connector),
        };
        *at += if mode == Mode::Look { 1 } else { 2 };
        let after = format!("\"{}\"", word.text());
        parameters.push((
            connector,
            mode,
            read_lists(tokens, at, code, &after, depth + 1)?,
        ));
    }
    if parameters.is_empty() {
        let span = here_or_before(tokens, *at);
        let message = "The type of a function says what it is called with.";
        return Err(Diagnostic::new(code, span, message).fix(FORM));
    }
    let mut result = None;
    let mut can_fail = false;
    if tokens[*at].kind == TokenKind::Word(Word::Returns) {
        *at += 1;
        let is_nothing = tokens[*at].kind == TokenKind::Word(Word::Nothing);
        if is_nothing && is_or(tokens, *at + 1, Word::Fails) {
            *at += 1;
        } else {
            result = Some(read_maybe(tokens, at, code, "\"returns\"", depth + 1)?);
        }
        can_fail = is_or(tokens, *at, Word::Fails);
        if can_fail {
            let is_maybe = |ty: &TypeName| matches!(ty.kind, TypeNameKind::Maybe(_));
            if result.as_ref().is_some_and(is_maybe) {
                return Err(both(tokens[*at].span));
            }
            *at += 2;
        }
    }
    let function = FunctionTypeName {
        parameters,
        result,
        can_fail,
    };
    Ok(TypeName {
        kind: TypeNameKind::Function(Box::new(function)),
        span: start.to(tokens[*at - 1].span),
    })
}

/// Whether this is `function of` and so on.
fn is_function(tokens: &[Token], at: usize) -> bool {
    tokens[at].kind == TokenKind::Name("function".into())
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
                let mut parts = Vec::new();
                if tokens[*at].kind == TokenKind::Word(Word::Of) {
                    let most = match &name[..] {
                        "Map" => 2,
                        "Set" => 1,
                        _ => usize::MAX,
                    };
                    parts = read_parts(tokens, at, code, depth + lists.len() as u32 + 1, most)?;
                }
                TypeName {
                    span: parts.last().map_or(span, |(_, last)| span.to(last.span)),
                    kind: match parts.is_empty() {
                        true => TypeNameKind::Named(name.clone()),
                        false => TypeNameKind::Made(name.clone(), parts),
                    },
                }
            }
            TokenKind::Name(any) if is_any(tokens, *at) => {
                let TokenKind::TypeName(name) = &tokens[*at + 1].kind else {
                    unreachable!("is_any looked at {any}");
                };
                *at += 2;
                TypeName {
                    span: span.to(tokens[*at - 1].span),
                    kind: TypeNameKind::Any(name.clone()),
                }
            }
            TokenKind::Symbol(Symbol::Open) => {
                let depth = depth + lists.len() as u32 + 1;
                read_in_parentheses(tokens, at, code, depth)?
            }
            TokenKind::Name(_) if is_function(tokens, *at) && (depth > 0 || !lists.is_empty()) => {
                return Err(Diagnostic::new(
                    Code::E0131,
                    span,
                    "The type of a function needs ( ) around it inside another type, so that it is clear where it ends.",
                )
                .fix("put ( ) around it, like \"List of (function of Int returns Bool)\"."));
            }
            TokenKind::Name(_) if is_function(tokens, *at) => {
                read_function(tokens, at, code, depth)?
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
    let ty = match is_function(tokens, *at) {
        true => read_function(tokens, at, code, depth)?,
        false => read_maybe(tokens, at, code, "this (", depth)?,
    };
    no_fails(tokens, *at)?;
    let close = tokens[*at].span;
    if tokens[*at].kind != TokenKind::Symbol(Symbol::Close) {
        return Err(
            Diagnostic::new(Code::E0131, open, "This ( is never closed.")
                .fix("add ) after the type."),
        );
    }
    *at += 1;
    if !matches!(ty.kind, TypeNameKind::Maybe(_) | TypeNameKind::Function(_)) {
        return Err(Diagnostic::new(
            Code::E0131,
            open.to(close),
            "These parentheses change nothing. They only go around \"or nothing\" and the type of a function.",
        )
        .fix("leave them out."));
    }
    Ok(TypeName {
        kind: ty.kind,
        span: open.to(close),
    })
}
