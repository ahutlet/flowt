//! The header pass: every function's pattern and every thing's fields, known
//! before bodies are parsed (SPEC.md section 9).

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::rc::Rc;

use crate::ast::{BuiltIn, FunctionTypeName, Mode, Name, TypeName, TypeNameKind};
use crate::diagnostic::{Code, Diagnostic, Edit};
use crate::library::{PARTS, Part, Use, Used};
use crate::similar::similar;
use crate::source::{FileId, Sources, Span};
use crate::token::{Piece, Symbol, Token, TokenKind, Word};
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
    /// The name of the function in C that this is.
    pub foreign: Option<String>,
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
            foreign: None,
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

    /// The same for a name that nothing else can have. What the library brings
    /// makes way for the names of a program.
    pub fn keeps_name(&self, sources: &Sources) -> bool {
        self.owns_name()
            && !self
                .span
                .is_some_and(|span| sources.file(span.file).is_library)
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
    pub is_public: bool,
    pub name: Name,
    /// The names it gives to types that can be anything, and the word before
    /// each of them.
    pub any: Vec<(Word, Name)>,
    /// For a choice, the fields of all its shapes, one shape after the other.
    pub fields: Vec<Field>,
    /// Only a choice has these.
    pub shapes: Vec<Shape>,
}

impl Thing {
    /// What to write for each of these fields that has no usual value.
    pub fn needed(&self, fields: Range<usize>) -> String {
        let needed = self.fields[fields].iter().filter(|field| !field.has_usual);
        let needed = needed.map(|field| format!("{}: ...", field.name.text));
        needed.collect::<Vec<_>>().join(", ")
    }
}

pub struct Field {
    pub name: Name,
    pub written_type: TypeName,
    /// Whether things can be made without it. The parser reads that value.
    pub has_usual: bool,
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

/// What the names in one file stand for.
#[derive(Default)]
struct Scope {
    functions: HashMap<String, usize>,
    things: HashMap<String, usize>,
    /// The choice that each shape belongs to.
    shapes: HashMap<String, usize>,
    uses: Vec<Uses>,
}

/// A file that another one uses.
#[derive(Clone, Copy)]
pub struct Uses {
    pub file: FileId,
    /// Where it says so. Every file uses the functions for numbers.
    pub span: Option<Span>,
}

/// The headers of every file of a program and of the library. Every file is read
/// by itself first, because files can use each other. Then each of them gets
/// what the others make public.
#[derive(Default)]
pub struct Headers {
    headers: Vec<Rc<Header>>,
    defined: Vec<usize>,
    pub things: Vec<Thing>,
    scopes: HashMap<FileId, Scope>,
    /// By the token each definition starts with.
    definitions: HashMap<(FileId, usize), Definition>,
    /// The token each thing's definition starts with.
    thing_starts: HashSet<(FileId, usize)>,
    /// The same for blocks with functions in C.
    foreign_starts: HashSet<(FileId, usize)>,
    /// The libraries and files with these functions, and which file says so.
    pub libraries: Vec<Name>,
}

impl Headers {
    fn scope(&self, file: FileId) -> &Scope {
        &self.scopes[&file]
    }

    fn scope_of(&mut self, file: FileId) -> &mut Scope {
        self.scopes.entry(file).or_default()
    }

    /// The files that this one uses.
    pub fn uses(&self, file: FileId) -> &[Uses] {
        &self.scope(file).uses
    }

    /// The thing or choice with this name in a file.
    pub fn thing(&self, name: &str, file: FileId) -> Option<&Thing> {
        self.thing_number(name, file).map(|at| &self.things[at])
    }

    /// Where it is in `things`.
    pub fn thing_number(&self, name: &str, file: FileId) -> Option<usize> {
        self.scope(file).things.get(name).copied()
    }

    /// The names of the things and choices that a file knows.
    pub fn thing_names(&self, file: FileId) -> impl Iterator<Item = &str> {
        self.scope(file).things.keys().map(String::as_str)
    }

    /// The choice that has a shape with this name.
    pub fn choice_with(&self, shape: &str, file: FileId) -> Option<usize> {
        self.scope(file).shapes.get(shape).copied()
    }

    /// The error for a type used as a value, if this is one of the program's
    /// own, or looks like one of its shapes.
    pub fn type_as_value(&self, name: &str, span: Span) -> Option<Diagnostic> {
        let Some(thing) = self.thing(name, span.file) else {
            let shapes = self.scope(span.file).shapes.keys();
            let similar = similar(name, shapes.map(String::as_str))?;
            let message = format!("There is no shape called {name}.");
            let error = Diagnostic::new(Code::E0110, span, message);
            return Some(error.fix(format!("did you mean {similar}?")));
        };
        if thing.shapes.is_empty() {
            let message = format!("{name} is a kind of thing, and not a value by itself.");
            let fields = thing.needed(0..thing.fields.len());
            let error = Diagnostic::new(Code::E0110, span, message);
            return Some(error.fix(format!("make one: \"{name}({fields})\".")));
        }
        let message = format!("{name} is a choice, and not a value by itself.");
        let shapes: Vec<&str> = thing.shapes.iter().map(|s| &s.name.text[..]).collect();
        let error = Diagnostic::new(Code::E0110, span, message);
        Some(error.fix(format!("use one of its shapes: {}.", shapes.join(", "))))
    }

    pub fn is_foreign_at(&self, file: FileId, token: usize) -> bool {
        self.foreign_starts.contains(&(file, token))
    }

    pub fn is_thing_at(&self, file: FileId, token: usize) -> bool {
        self.thing_starts.contains(&(file, token))
    }

    /// The function that a file calls by this name.
    pub fn get(&self, name: &str, file: FileId) -> Option<&Header> {
        self.get_shared(name, file).map(|header| &**header)
    }

    pub fn get_shared(&self, name: &str, file: FileId) -> Option<&Rc<Header>> {
        let at = self.scope(file).functions.get(name);
        at.map(|&at| &self.headers[at])
    }

    pub fn defined(&self, id: FunctionId) -> &Header {
        &self.headers[self.defined[id.0 as usize]]
    }

    pub fn count_defined(&self) -> u32 {
        self.defined.len() as u32
    }

    pub fn definition_at(&self, file: FileId, token: usize) -> Option<Definition> {
        self.definitions.get(&(file, token)).copied()
    }

    /// Where a function with this name is, if a file that this one uses has it
    /// and it isn't public.
    fn hidden_function(&self, name: &str, file: FileId) -> Option<Span> {
        let spans = self.headers.iter().filter(|header| header.name == name);
        let mut spans = spans.filter_map(|header| header.span);
        spans.find(|span| self.is_used(span.file, file))
    }

    /// The same for a thing or a choice.
    pub fn hidden_thing(&self, name: &str, file: FileId) -> Option<Span> {
        let spans = self.things.iter().map(|thing| &thing.name);
        let mut spans = spans.filter(|other| other.text == name);
        (spans.find(|other| self.is_used(other.span.file, file))).map(|other| other.span)
    }

    /// Whether one file uses another.
    pub fn is_used(&self, used: FileId, by: FileId) -> bool {
        self.uses(by).iter().any(|uses| uses.file == used)
    }

    /// The error for a function that doesn't exist.
    pub fn unknown(&self, name: &str, span: Span, sources: &Sources) -> Diagnostic {
        if let Some(hidden) = self.hidden_function(name, span.file)
            && !sources.file(hidden.file).is_library
        {
            return not_public(Code::E0218, name, "to", hidden, span, sources);
        }
        let error = Diagnostic::new(
            Code::E0218,
            span,
            format!("There is no function called {name}."),
        );
        if let Some(part) = Part::with(name) {
            return error.fix(part.missing_use(name)).edit(Edit::Use(part.name));
        }
        // What other languages call the built-in functions.
        let own = match name {
            "len" | "length" | "size" => "count of _",
            "avg" | "mean" => "average of _",
            "min" | "minimum" => "smallest of _",
            "max" | "maximum" => "largest of _",
            "sqrt" => "root of _",
            "append" | "push" | "insert" => "add _ to changing _",
            "del" | "delete" | "pop" => "remove at _ from changing _",
            _ => {
                let functions = self.scope(span.file).functions.keys();
                return match similar(name, functions.map(String::as_str)) {
                    Some(similar) => error.fix(format!("did you mean {similar}?")),
                    None => error,
                };
            }
        };
        error.fix(format!("write \"{own}\"."))
    }

    fn add(&mut self, header: Header, file: FileId) {
        let at = self.headers.len();
        self.scope_of(file)
            .functions
            .insert(header.name.clone(), at);
        self.headers.push(Rc::new(header));
    }

    /// Reads the headers in one more file. It can't see any other file yet.
    pub fn read(&mut self, file: FileId, tokens: &[Token], sources: &Sources) -> Vec<Diagnostic> {
        if self.headers.is_empty() {
            self.headers = built_in().into_iter().map(Rc::new).collect();
        }
        let mut reader = Reader {
            tokens,
            at: 0,
            file,
            is_foreign: false,
            sources,
            errors: Vec::new(),
        };
        let mut scope = Scope::default();
        for (at, header) in self.headers.iter().enumerate() {
            if header.span.is_none() {
                scope.functions.insert(header.name.clone(), at);
            }
        }
        self.scopes.insert(file, scope);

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
                TokenKind::Word(Word::Public) if starts => {
                    reader.at += 1;
                    match reader.kind() {
                        TokenKind::Word(Word::Thing) => reader.thing(start, self),
                        TokenKind::Word(Word::Choice) => reader.choice(start, self),
                        // The parser reads these.
                        TokenKind::Word(Word::Constant) => reader.skip_to_line_end(),
                        _ => {
                            reader.at = start;
                            reader.definition(start, self);
                        }
                    }
                }
                TokenKind::Word(Word::To) if starts => reader.definition(start, self),
                TokenKind::Word(Word::Foreign) if starts => reader.foreign(start, self),
                TokenKind::Word(Word::Thing) if starts => reader.thing(start, self),
                TokenKind::Word(Word::Choice) if starts => reader.choice(start, self),
                _ => {}
            }
            if reader.at == start {
                line_start = matches!(reader.kind(), TokenKind::Indent | TokenKind::Outdent);
                reader.at += 1;
            }
        }
        reader.errors
    }

    /// Finds the names that a file gets from the files that it `uses`, once all
    /// of them are read. Two of them can't both have one, and the file itself
    /// can't have it again.
    pub fn bring_in(
        &mut self,
        file: FileId,
        uses: Vec<Uses>,
        sources: &Sources,
    ) -> Vec<Diagnostic> {
        let mut errors = Vec::new();
        let own = self.scopes.remove(&file).unwrap_or_default();
        let mut scope = Scope::default();
        let clash = |code: Code, first: Span, at: &Uses, what: &str| {
            let span = at.span.expect("only one file is used without saying so");
            let message = format!(
                "{} and {} both have {what}, so it isn't clear which one is meant.",
                sources.file(first.file).path,
                sources.file(at.file).path
            );
            let error = Diagnostic::new(code, span, message);
            error.fix("rename one of them, or use only one of the files.")
        };
        for used in &uses {
            for (at, header) in self.headers.iter().enumerate() {
                let is_there = |span: Span| header.is_public && span.file == used.file;
                if !header.span.is_some_and(is_there) {
                    continue;
                }
                let name = &header.name;
                let first = scope.functions.get(name).map(|&at| &self.headers[at]);
                if let Some(first) = first.and_then(|first| first.span) {
                    let what = format!("a function called {name}");
                    errors.push(clash(Code::E0220, first, used, &what));
                    continue;
                }
                if let Some(span) = (own.functions.get(name)).and_then(|&at| self.headers[at].span)
                {
                    let message = format!(
                        "{} already has a function called {name}.",
                        brought_in_by(used.file, sources)
                    );
                    let error = Diagnostic::new(Code::E0220, span, message);
                    errors.push(error.fix("give this one another name."));
                }
                scope.functions.insert(name.clone(), at);
            }
            for (at, thing) in self.things.iter().enumerate() {
                if !thing.is_public || thing.name.span.file != used.file {
                    continue;
                }
                let shapes = thing.shapes.iter().map(|shape| &shape.name);
                let is_known = |name: &&Name| {
                    scope.things.contains_key(&name.text) || scope.shapes.contains_key(&name.text)
                };
                let taken = std::iter::once(&thing.name).chain(shapes.clone());
                if let Some(name) = taken.clone().find(is_known) {
                    let places = [&scope.things, &scope.shapes];
                    let first = places.iter().find_map(|names| names.get(&name.text));
                    let first = &self.things[*first.expect("just found")];
                    let what = format!("a type or a shape called {}", name.text);
                    errors.push(clash(Code::E0231, first.name.span, used, &what));
                    continue;
                }
                for name in taken {
                    let Some(span) = self.own_type(&own, &name.text) else {
                        continue;
                    };
                    let kind = match (name.span == thing.name.span, thing.shapes.is_empty()) {
                        (true, true) => "a thing",
                        (true, false) => "a choice",
                        (false, _) => "a shape",
                    };
                    let message = format!(
                        "{} already has {kind} called {}.",
                        brought_in_by(used.file, sources),
                        name.text
                    );
                    let error = Diagnostic::new(Code::E0231, span, message);
                    errors.push(error.fix("give this one another name."));
                }
                scope.things.insert(thing.name.text.clone(), at);
                scope
                    .shapes
                    .extend(shapes.map(|shape| (shape.text.clone(), at)));
            }
        }
        // Names of its own that clash are errors already.
        for (names, own) in [
            (&mut scope.functions, own.functions),
            (&mut scope.things, own.things),
            (&mut scope.shapes, own.shapes),
        ] {
            for (name, at) in own {
                names.entry(name).or_insert(at);
            }
        }
        scope.uses = uses;
        self.scopes.insert(file, scope);
        self.check_parameters(file, sources, &mut errors);
        errors
    }

    /// Where a file has a thing, a choice or a shape with this name.
    fn own_type(&self, own: &Scope, name: &str) -> Option<Span> {
        if let Some(&at) = own.things.get(name) {
            return Some(self.things[at].name.span);
        }
        let shapes = &self.things[*own.shapes.get(name)?].shapes;
        let shape = shapes.iter().find(|shape| shape.name.text == name)?;
        Some(shape.name.span)
    }

    /// Parameters can't take the name of a function that keeps its name, and
    /// that is only known once every header is read.
    fn check_parameters(&self, file: FileId, sources: &Sources, errors: &mut Vec<Diagnostic>) {
        let is_own = |header: &&Rc<Header>| header.span.is_some_and(|span| span.file == file);
        for header in self.headers.iter().filter(is_own) {
            for parameter in &header.parameters {
                let is_function = (parameter.written_type.as_ref())
                    .is_some_and(|ty| matches!(ty.kind, TypeNameKind::Function(_)));
                let taken = (self.get(&parameter.name, file))
                    .is_some_and(|header| header.keeps_name(sources) || is_function);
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
        file: tokens[0].span.file,
        is_foreign: false,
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

/// The error for something that another file keeps to itself.
pub fn not_public(
    code: Code,
    name: &str,
    word: &str,
    hidden: Span,
    span: Span,
    sources: &Sources,
) -> Diagnostic {
    let path = &sources.file(hidden.file).path;
    let line = sources.line(hidden);
    let message =
        format!("{name} is in {path}, but it isn't public, so only that file can use it.");
    Diagnostic::new(code, span, message).fix(format!(
        "write \"public {word} {name}\" on line {line} of that file."
    ))
}

/// How a file says that it uses this one.
fn brought_in_by(used: FileId, sources: &Sources) -> String {
    let file = sources.file(used);
    match file.is_library {
        true => format!("\"use {}\"", file.path),
        false => format!("{}, which this file uses,", file.path),
    }
}

/// The error for a `use` of the same file or part again.
pub fn used_twice(first: Span, again: Span, sources: &Sources) -> Diagnostic {
    let line = sources.line(first);
    let message = format!("Line {line} already says to use {}.", sources.text(first));
    Diagnostic::new(Code::E0134, again, message).fix("leave out this line.")
}

/// The error for a `use` of a library that nobody has. `file` is where one of
/// the program's own would be.
pub fn no_such_library(name: &str, file: &str, span: Span) -> Diagnostic {
    let message = format!("There is no library called {name}, and no file {file}.");
    let error = Diagnostic::new(Code::E0133, span, message);
    match similar(name, PARTS.iter().map(|part| part.name)) {
        Some(similar) => error.fix(format!("did you mean {similar}?")),
        None => error.fix(
            "use \"database\", \"files\", \"input\", \"json\", \"lists\", \"network\", \"random\", \"text\" or \"time\".",
        ),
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
    .edit(Edit::Rename(span, fixed))
}

/// The error is already reported.
struct Reported;

struct Reader<'a> {
    tokens: &'a [Token],
    at: usize,
    file: FileId,
    /// Under `foreign`.
    is_foreign: bool,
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
        let what = match self.kind() {
            TokenKind::Name(name) | TokenKind::TypeName(name) => Used::Name(name.clone()),
            TokenKind::Text(pieces) => self.file_name(pieces)?,
            _ => {
                let message = "The name of a part of the library should follow \"use\".";
                let error = Diagnostic::new(Code::E0132, self.here_or_before(), message);
                return self.error(error.fix(FORM));
            }
        };
        self.at += 1;
        let name = self.sources.text(span);
        if !matches!(self.kind(), TokenKind::NewLine | TokenKind::End) {
            let message = format!("Only one name goes after \"use\", and {name} is it.");
            let error = Diagnostic::new(Code::E0132, self.span(), message);
            return self.error(error.fix(FORM));
        }
        if let Some(first) = before.iter().find(|other| other.what == what) {
            return self.error(used_twice(first.span, span, self.sources));
        }
        Ok(Use { what, span })
    }

    /// `"shapes.flowt"`
    fn file_name(&mut self, pieces: &[Piece]) -> Result<Used, Reported> {
        let span = self.span();
        let name = match pieces {
            [Piece::Letters(name)] => name.as_str(),
            _ => "",
        };
        let message = if !name.ends_with(".flowt") {
            "This should be the name of a file with Flowt code, which ends in .flowt."
        } else if name.starts_with('/') || name.contains('\\') {
            "A file is found from the folder of this one, so that the program also works on another computer."
        } else {
            return Ok(Used::File(name.into()));
        };
        let error = Diagnostic::new(Code::E0132, span, message);
        self.error(error.fix(
            "write it like this: use \"shapes.flowt\". For a file in a folder: use \"parts/shapes.flowt\".",
        ))
    }

    /// `foreign "SDL3"`, and the functions under it.
    fn foreign(&mut self, start: usize, headers: &mut Headers) {
        headers.foreign_starts.insert((self.file, start));
        self.at += 1;
        let _ = self.foreign_library(headers);
        self.skip_to_line_end();
        self.at += usize::from(*self.kind() == TokenKind::NewLine);
        if *self.kind() != TokenKind::Indent {
            let span = self.tokens[start].span;
            let _ = self.foreign_error::<()>(span, "There is no function under this.");
            return;
        }
        self.at += 1;
        let mut depth = 0;
        while *self.kind() != TokenKind::End {
            match self.kind() {
                TokenKind::Outdent if depth == 0 => {
                    self.at += 1;
                    return;
                }
                TokenKind::Outdent => depth -= 1,
                TokenKind::Indent => {
                    if depth == 0 {
                        let message = "A function in C has no lines under it here.";
                        let _ = self.foreign_error::<()>(self.tokens[self.at + 1].span, message);
                    }
                    depth += 1;
                }
                TokenKind::Word(Word::To | Word::Public) if depth == 0 => {
                    self.is_foreign = true;
                    self.definition(self.at, headers);
                    self.is_foreign = false;
                }
                TokenKind::NewLine => {}
                _ => {
                    if depth == 0 {
                        let message = "Only the first lines of functions go under \"foreign\".";
                        let _ = self.foreign_error::<()>(self.span(), message);
                    }
                    self.skip_to_line_end();
                }
            }
            self.at += usize::from(*self.kind() != TokenKind::End);
        }
    }

    /// The library after `foreign`. Without one the functions are in the library
    /// of C itself.
    fn foreign_library(&mut self, headers: &mut Headers) -> Result<(), Reported> {
        let span = self.span();
        let name = match self.kind() {
            TokenKind::NewLine | TokenKind::End => return Ok(()),
            TokenKind::Text(pieces) => match &pieces[..] {
                [Piece::Letters(name)] => name.as_str(),
                _ => "",
            },
            _ => {
                let message = "The name of a library goes between quotes.";
                return self.foreign_error(span, message);
            }
        };
        let is_plain = |c: char| c.is_ascii_alphanumeric() || "_.+-/".contains(c);
        if !name.starts_with(|c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '_'))
            || !name.contains(|c: char| c.is_ascii_alphanumeric())
            || !name.chars().all(is_plain)
        {
            let message = "This can't be the name of a library, or of a file with C code.";
            return self.foreign_error(span, message);
        }
        self.at += 1;
        if !matches!(self.kind(), TokenKind::NewLine | TokenKind::End) {
            let message = "Only one library goes after \"foreign\".";
            return self.foreign_error(self.span(), message);
        }
        let text = name.to_string();
        headers.libraries.push(Name { text, span });
        Ok(())
    }

    fn foreign_error<T>(&mut self, span: Span, message: &str) -> Result<T, Reported> {
        self.error(Diagnostic::new(Code::E0143, span, message).fix(
            "write \"foreign\" and the library, like \"foreign \"SDL3\"\", and under it a line for each function, like \"to pause of time: UInt32 as SDL_Delay\".",
        ))
    }

    /// The name in C, after `as`. It is the same as the one here without that.
    fn name_in_c(&mut self, name: &str) -> Result<String, Reported> {
        let span = self.span();
        if !self.eat_word(Word::As) {
            return Ok(name.to_string());
        }
        let name = match self.kind() {
            TokenKind::Name(name) | TokenKind::TypeName(name) => name.clone(),
            TokenKind::Word(word) => word.text().to_string(),
            _ => {
                let message = "The name that the function has in C comes after \"as\".";
                let error = Diagnostic::new(Code::E0143, self.here_or_before(), message);
                return self.error(error.fix("write it without quotes, like \"as SDL_Delay\"."));
            }
        };
        self.at += 1;
        if name == "main" || name.starts_with("flowt_") {
            let message = format!("{name} is a part of every Flowt program already.");
            let span = span.to(self.tokens[self.at - 1].span);
            return self.error(Diagnostic::new(Code::E0143, span, message));
        }
        Ok(name)
    }

    /// What a function in C can't have in its first line.
    fn check_foreign(
        &mut self,
        span: Span,
        parameters: &[Parameter],
        any: &[Name],
        can_fail: bool,
    ) -> Result<(), Reported> {
        for parameter in parameters {
            let place = parameter.span.expect("it is written here");
            let name = &parameter.name;
            if parameter.written_type.is_none() {
                let message = format!("C has to know what {name} is, so it needs a type.");
                let error = Diagnostic::new(Code::E0143, place, message);
                return self.error(error.fix(format!("write it like \"{name}: Int32\".")));
            }
            if parameter.mode == Mode::Take {
                let message =
                    "C doesn't know when a value of Flowt has to go, so it can't take one.";
                let error = Diagnostic::new(Code::E0143, place, message);
                return self.error(error.fix("leave out \"take\"."));
            }
        }
        if let Some(name) = any.first() {
            let message = "A function in C is for the types it was written for, and not for any.";
            return self.error(Diagnostic::new(Code::E0143, name.span, message));
        }
        if can_fail {
            let message = "A function in C has no reason to fail with. Many return a number or a Bool that says how it went.";
            let error = Diagnostic::new(Code::E0143, span, message);
            return self.error(error.fix("leave out \"or fails\", and check what it returns."));
        }
        Ok(())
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
            let existing = headers.get(&name, span.file).map(|existing| existing.span);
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
                headers.add(header, self.file);
            }
        }
        headers.definitions.insert((self.file, start), definition);
    }

    fn skip_to_line_end(&mut self) {
        while !matches!(self.kind(), TokenKind::NewLine | TokenKind::End) {
            self.at += 1;
        }
    }

    /// `thing Reading` and the lines under it.
    fn thing(&mut self, start: usize, headers: &mut Headers) {
        headers.thing_starts.insert((self.file, start));
        let is_public = self.at > start;
        let name = self.thing_name(Word::Thing);
        self.skip_to_line_end();
        self.at += usize::from(*self.kind() == TokenKind::NewLine);
        let mut thing = name.ok().map(|(name, any)| Thing {
            is_public,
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
            let name = thing.name.text.clone();
            headers.scope_of(self.file).things.insert(name, at);
            headers.things.push(thing);
        }
    }

    /// Whether a thing, a choice or a shape can have this name.
    fn check_type_name(&mut self, name: &Name, headers: &Headers, what: &str) -> bool {
        let Name { text, span } = name;
        let shape = headers.choice_with(text, span.file).and_then(|choice| {
            let shape = headers.things[choice]
                .shapes
                .iter()
                .find(|shape| shape.name.text == *text)?;
            Some((&shape.name, "a shape"))
        });
        let thing = headers.thing(text, span.file).map(|thing| {
            let what = match thing.shapes.is_empty() {
                true => "a thing",
                false => "a choice",
            };
            (&thing.name, what)
        });
        let message = match thing.or(shape) {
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
        headers.thing_starts.insert((self.file, start));
        let is_public = self.at > start;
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
            is_public,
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
            let scope = headers.scope_of(self.file);
            scope.things.insert(choice.name.text.clone(), at);
            for shape in &choice.shapes {
                scope.shapes.insert(shape.name.text.clone(), at);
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
    fn fields(&mut self) -> Vec<Field> {
        let mut fields: Vec<Field> = Vec::new();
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
                            self.check_twice(&fields, &field.name);
                            fields.push(field);
                        }
                    }
                    self.skip_to_line_end();
                    self.at += usize::from(*self.kind() == TokenKind::NewLine);
                }
            }
        }
    }

    fn check_twice(&mut self, fields: &[Field], name: &Name) {
        if let Some(first) = fields.iter().find(|other| other.name.text == name.text) {
            let line = self.sources.line(first.name.span);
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

    /// `temp: Float`, or `temp: Float = 20`
    fn field(&mut self) -> Result<Field, Reported> {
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
        match self.kind() {
            TokenKind::Symbol(Symbol::Colon) => self.at += 1,
            TokenKind::Symbol(Symbol::Equal) => {
                let next = self.at + 1;
                let ty = match &self.tokens[next].kind {
                    TokenKind::Whole(_) => "Int",
                    TokenKind::Decimal(_) => "Float",
                    TokenKind::Text(_) => "Text",
                    TokenKind::Word(Word::True | Word::False) => "Bool",
                    _ => return self.thing_error("A field needs its type here too.", FORM),
                };
                let value = self.sources.text(self.tokens[next].span);
                let fix = format!("write it like \"{text}: {ty} = {value}\".");
                return self.thing_error("A field needs its type here too.", &fix);
            }
            _ => {
                let message = format!("{text} needs a colon and then its type.");
                let fix = format!("write it like \"{text}: Float\".");
                return self.thing_error(&message, &fix);
            }
        }
        let written_type = self.type_name(Code::E0127, "the colon")?;
        let has_usual = *self.kind() == TokenKind::Symbol(Symbol::Equal);
        if !has_usual && !matches!(self.kind(), TokenKind::NewLine | TokenKind::End) {
            return self.thing_error("Each field goes on its own line.", FORM);
        }
        Ok(Field {
            name: Name { text, span },
            written_type,
            has_usual,
        })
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
                "\"public\" goes before a function, a thing, a choice or a constant.",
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
        let foreign = match self.is_foreign {
            true => {
                self.check_foreign(span, &parameters, &any, can_fail)?;
                Some(self.name_in_c(&function_name)?)
            }
            false => None,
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
            foreign,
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
    .fix("write \"returns nothing or fails\" there, or the type of what it returns in place of \"nothing\". A value that may be missing is \"or nothing\"."))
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
        // In `square: Int of king: Int` the "of" was meant for a parameter.
        if let [_, of, next, colon, ..] = &tokens[*at..]
            && of.kind == TokenKind::Word(Word::Of)
            && let TokenKind::Name(next) = &next.kind
            && colon.kind == TokenKind::Symbol(Symbol::Colon)
        {
            let message = "After a type, \"of\" says what is in it, so it can't come before a parameter here.";
            let error = Diagnostic::new(code, of.span, message);
            return Err(error.fix(format!(
                "use another word before {next}, such as \"with\", \"to\" or \"from\"."
            )));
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
