//! Checks types and the things a program defines.

use std::ops::Range;

use super::choices::Fixed;
use super::*;
use crate::ast::{TypeName, TypeNameKind};
use crate::library::Part;
use crate::token::Word;
use crate::types::{Field, Shape};

/// The most bytes a thing can hold directly, counting 8 for a number and 24
/// for a list or text. Values this size sit on the stack.
const LARGEST_THING: u64 = 16 << 10;

/// How far looking inside a thing has come.
#[derive(Clone, Copy, PartialEq)]
enum Look {
    New,
    Open,
    Done { size: u64 },
}

/// A thing or a choice whose fields are being worked out.
pub(super) struct Making {
    /// Which one it is in the program.
    thing: usize,
    fields: Vec<TypeId>,
    look: Look,
}

/// How many things for any type can be made while making one.
const DEEPEST_THING: usize = 40;

impl<'a> Checker<'a> {
    pub(super) fn read_things(&mut self) {
        self.reading_things = true;
        let things = &self.headers.things;
        let is_plain = |(_, thing): &(usize, &headers::Thing)| thing.any.is_empty();
        let plain: Vec<(usize, TypeId)> = (things.iter().enumerate())
            .filter(is_plain)
            .map(|(at, thing)| {
                let id = match thing.shapes.is_empty() {
                    true => self.types.add_thing(&thing.name.text),
                    false => self.types.add_choice(&thing.name.text, shapes(thing)),
                };
                self.plain_things.insert(at, id);
                (at, id)
            })
            .collect();
        for (at, id) in &plain {
            self.read_fields(*at, *id);
        }
        for thing in things.iter().filter(|thing| thing.is_public) {
            for field in &thing.fields {
                self.check_public(&field.written_type, &thing.name.text);
            }
        }
        // Things for any type are checked by themselves too.
        for (at, thing) in things.iter().enumerate() {
            let any = thing.any.iter().map(|(_, name)| {
                self.check_free(name);
                self.types.add_any(&name.text, false)
            });
            let any: Vec<TypeId> = any.collect();
            if !any.is_empty() {
                let id = self.make(at, any, thing.name.span);
                self.any_things.insert(at, id);
            }
        }
        let mut ids: Vec<TypeId> = self.making.keys().copied().collect();
        ids.sort_unstable();
        for id in ids {
            self.finish(id, &mut Vec::new());
        }
        self.reading_things = false;
    }

    /// The type of a thing or a choice that isn't for any type.
    pub(super) fn plain_thing(&self, at: usize) -> TypeId {
        (self.plain_things.get(&at).copied()).unwrap_or(Types::UNKNOWN)
    }

    /// Reports a written type in something public that other files can't see.
    /// `what` is the name of the public one.
    pub(super) fn check_public(&mut self, written: &TypeName, what: &str) {
        let parts: Vec<&TypeName> = match &written.kind {
            TypeNameKind::Any(_) => return,
            TypeNameKind::Named(_) => Vec::new(),
            TypeNameKind::List(inner) | TypeNameKind::Maybe(inner) => vec![&**inner],
            TypeNameKind::Made(_, parts) => parts.iter().map(|(_, part)| part).collect(),
            TypeNameKind::Function(function) => {
                let parameters = function.parameters.iter().map(|(_, _, part)| part);
                parameters.chain(&function.result).collect()
            }
        };
        if let TypeNameKind::Named(name) | TypeNameKind::Made(name, _) = &written.kind
            && let Some(at) = self.headers.thing_number(name, written.span.file)
        {
            self.check_thing_public(at, written.span, what);
        }
        for part in parts {
            self.check_public(part, what);
        }
    }

    /// The same for a type that isn't written.
    pub(super) fn check_public_type(&mut self, ty: TypeId, span: Span, what: &str) {
        let at = match self.types.made_from(ty) {
            Some((at, _)) => Some(*at),
            None => {
                let mut things = self.plain_things.iter();
                things.find(|(_, thing)| **thing == ty).map(|(at, _)| *at)
            }
        };
        if let Some(at) = at {
            self.check_thing_public(at, span, what);
        } else if let Type::List(inner) | Type::Maybe(inner) | Type::Set(inner) = self.types.get(ty)
        {
            self.check_public_type(inner, span, what);
        } else if let Type::Map(key, value) = self.types.get(ty) {
            self.check_public_type(key, span, what);
            self.check_public_type(value, span, what);
        }
    }

    fn check_thing_public(&mut self, at: usize, span: Span, what: &str) {
        let thing = &self.headers.things[at];
        if thing.is_public || thing.name.span.file != span.file {
            return;
        }
        let name = &thing.name.text;
        let word = match thing.shapes.is_empty() {
            true => "thing",
            false => "choice",
        };
        let message = format!(
            "{what} is public and {name} isn't, so another file that uses {what} couldn't see what {name} is."
        );
        let error = Diagnostic::new(Code::E0269, span, message);
        let line = self.line(thing.name.span);
        self.error(error.fix(format!("write \"public {word} {name}\" on line {line}.")));
    }

    /// Reports a name for any type that is a thing already.
    pub(super) fn check_free(&mut self, name: &ast::Name) {
        if self.headers.thing(&name.text, name.span.file).is_some() {
            let message = format!(
                "There is a thing called {}, so it can't stand for any type.",
                name.text
            );
            let error = Diagnostic::new(Code::E0138, name.span, message);
            self.error(error.fix("use another name, such as \"any Item\"."));
        }
    }

    /// A thing or a choice of the program for these types.
    pub(super) fn make(&mut self, at: usize, types: Vec<TypeId>, span: Span) -> TypeId {
        let thing = &self.headers.things[at];
        let parts = thing
            .any
            .iter()
            .zip(&types)
            .map(|((word, _), ty)| format!("{} {}", word.text(), self.types.name_inside(*ty)));
        let parts = parts.collect::<Vec<_>>().join(" ");
        let base = &thing.name.text;
        let (id, is_new) = self.types.make((at, types), base, &parts, shapes(thing));
        if !is_new {
            return id;
        }
        self.making_depth += 1;
        if self.making_depth > DEEPEST_THING {
            let error = Diagnostic::new(
                Code::E0118,
                span,
                format!(
                    "{base} needs {} of something larger each time, which never ends.",
                    an(base)
                ),
            );
            self.error(error.fix(format!("use the same types for the {base} inside it.")));
            self.making_depth -= 1;
            return Types::UNKNOWN;
        }
        self.read_fields(at, id);
        self.making_depth -= 1;
        if !self.reading_things {
            self.finish(id, &mut Vec::new());
        }
        id
    }

    /// What the names after `any` stand for in this thing.
    fn names_for_any(&self, at: usize, id: TypeId) -> any::TypeNames {
        let types = self.types.made_from(id).map(|(_, types)| types.clone());
        let names = self.headers.things[at].any.iter();
        let names = names.map(|(_, name)| name.text.clone());
        names.zip(types.unwrap_or_default()).collect()
    }

    // Usual values

    /// Checks the usual value of every field, also where nothing uses it.
    pub(super) fn check_usual_values(&mut self) {
        let outer = std::mem::take(&mut self.frame);
        for (at, thing) in self.headers.things.iter().enumerate() {
            let id = match thing.any.is_empty() {
                true => self.plain_thing(at),
                false => (self.any_things.get(&at).copied()).unwrap_or(Types::UNKNOWN),
            };
            if id == Types::UNKNOWN {
                continue;
            }
            for (field, headers::Field { name, .. }) in thing.fields.iter().enumerate() {
                let Some(written) = self.usual.get(&name.span).copied() else {
                    continue;
                };
                let mut unknown = Vec::new();
                self.not_known(written, Fixed::Usual, &mut unknown);
                if !unknown.is_empty() {
                    unknown.into_iter().for_each(|error| self.error(error));
                    continue;
                }
                let value = self.usual_value(at, field, id);
                let is_kept = matches!(
                    value.kind,
                    ExpressionKind::Local(_) | ExpressionKind::Field(..) | ExpressionKind::Item(..)
                );
                if is_kept && !self.types.copies_freely(value.ty) {
                    let message = format!(
                        "Flowt doesn't copy {} unless you ask for it, and each {} needs one of its own.",
                        self.types.kind_of(value.ty),
                        thing.name.text
                    );
                    let error = Diagnostic::new(Code::E0302, value.span, message);
                    let source = self.sources.text(value.span);
                    let error = error.fix(format!("write \"copy of {source}\"."));
                    self.error(error.insert(value.span, "copy of "));
                }
            }
        }
        self.frame = outer;
    }

    /// The value of a field that isn't given, as if it were written where the
    /// thing is made.
    fn usual_value(&mut self, at: usize, field: usize, id: TypeId) -> Expression {
        let name = &self.headers.things[at].fields[field].name;
        let Some(written) = self.usual.get(&name.span).copied() else {
            // The parser has explained what is wrong with it.
            return self.unknown(name.span);
        };
        let mut errors = Vec::new();
        self.not_known(written, Fixed::Usual, &mut errors);
        if !errors.is_empty() {
            errors.retain(|error| error.code == Code::E0264);
            self.errors.extend(errors);
            return self.unknown(written.span);
        }
        if self.open_usual.contains(&name.span) {
            if !self.endless.contains(&name.span) {
                self.endless.extend(&self.open_usual);
                let message = format!(
                    "Making this needs the usual value of {} again, so it would never end.",
                    name.text
                );
                let error = Diagnostic::new(Code::E0275, name.span, message);
                self.error(error.fix(format!(
                    "give {} another usual value, such as an empty list, or none.",
                    name.text
                )));
            }
            return self.unknown(written.span);
        }
        self.open_usual.push(name.span);
        // The names where the thing is made mean something else here.
        let names = self.names_for_any(at, id);
        let names = std::mem::replace(&mut self.frame.type_names, names);
        let scopes = std::mem::replace(&mut self.frame.scopes, vec![Scope::default()]);
        let holds = self.types.fields(id)[field].ty;
        let value = self.next_to(written, holds);
        self.check_field(&name.text, holds, &value);
        let value = self.fitted(value, holds);
        self.frame.scopes = scopes;
        self.frame.type_names = names;
        self.open_usual.pop();
        value
    }

    /// Adds the usual values of these fields, where a thing is made without them.
    pub(super) fn add_usual_values(
        &mut self,
        at: usize,
        id: TypeId,
        fields: &[usize],
        values: &mut Vec<(u32, Expression)>,
    ) {
        for field in fields {
            let errors = self.errors.len();
            values.push((*field as u32, self.usual_value(at, *field, id)));
            // What is wrong with the value itself is shown once, where it is.
            let found = self.errors.split_off(errors);
            let found = found.into_iter();
            self.errors
                .extend(found.filter(|error| matches!(error.code, Code::E0264 | Code::E0275)));
        }
    }

    /// Finds the types of the fields of a thing. They may not be finished yet.
    fn read_fields(&mut self, at: usize, id: TypeId) {
        let thing = &self.headers.things[at];
        let names = self.names_for_any(at, id);
        let outer = std::mem::replace(&mut self.frame.type_names, names);
        let fields = thing.fields.iter();
        let fields = fields.map(|field| self.written_type(&field.written_type));
        let fields = fields.collect();
        self.frame.type_names = outer;
        let making = Making {
            thing: at,
            fields,
            look: Look::New,
        };
        self.making.insert(id, making);
    }

    /// Finishes the things inside a thing, and then the thing itself. `path` is
    /// the way here: things that aren't finished, and the field in each.
    fn finish(&mut self, id: TypeId, path: &mut Vec<(TypeId, usize)>) -> u64 {
        let Some(making) = self.making.get_mut(&id) else {
            return 0;
        };
        if let Look::Done { size } = making.look {
            return size;
        }
        making.look = Look::Open;
        let (thing, mut fields) = (making.thing, making.fields.clone());
        let (mut sizes, mut apart) = (Vec::new(), Vec::new());
        for (at, field) in fields.iter_mut().enumerate() {
            let present = self.types.present(*field);
            path.push((id, at));
            let mut is_apart = false;
            let size = match self.types.get(present) {
                Type::List(_) | Type::Text | Type::Any { .. } => 24,
                Type::Map(..) | Type::Set(_) => 40,
                Type::Thing | Type::Choice => {
                    let is_open = |making: &Making| making.look == Look::Open;
                    match self.making.get(&present).is_some_and(is_open) {
                        true if self.can_be_made(present) => {
                            is_apart = true;
                            8
                        }
                        true => {
                            self.contains_itself(path, present);
                            *field = Types::UNKNOWN;
                            0
                        }
                        false => self.finish(present, path),
                    }
                }
                _ => 8,
            };
            path.pop();
            sizes.push(match is_apart || present == *field {
                true => size,
                false => size + 8,
            });
            apart.push(is_apart.then(|| self.types.apart_of(*field)));
        }
        let fields: Vec<(TypeId, Option<TypeId>)> = fields.into_iter().zip(apart).collect();
        let size = self.finish_fields(id, thing, &fields, &sizes);
        if let Some(making) = self.making.get_mut(&id) {
            making.look = Look::Done { size };
        }
        size
    }

    /// Gives a thing its fields, and returns its size.
    fn finish_fields(
        &mut self,
        id: TypeId,
        at: usize,
        fields: &[(TypeId, Option<TypeId>)],
        sizes: &[u64],
    ) -> u64 {
        let thing = &self.headers.things[at];
        // The shapes of a choice take the same place.
        let size = match &thing.shapes[..] {
            [] => sizes.iter().sum(),
            shapes => {
                let sizes = shapes
                    .iter()
                    .map(|shape| sizes[shape.fields.clone()].iter().sum::<u64>());
                8 + sizes.max().unwrap_or(0)
            }
        };
        let names = thing.fields.iter().map(|field| field.name.text.clone());
        let fields = names
            .zip(fields)
            .map(|(name, &(ty, apart))| Field { name, ty, apart })
            .collect();
        self.types.set_fields(id, fields);
        if size <= LARGEST_THING {
            return size;
        }
        let error = Diagnostic::new(
            Code::E0245,
            thing.name.span,
            format!(
                "{} holds {} KB directly, and a thing can hold up to {} KB.",
                self.types.name(id),
                size.div_ceil(1024),
                LARGEST_THING >> 10
            ),
        );
        self.error(error.fix("put some of it in a list, which doesn't count towards this."));
        // Things that contain this one don't need the same error.
        0
    }

    /// Whether a value of this thing or choice can ever be complete. It can't if
    /// it always needs another one of its own type first.
    fn can_be_made(&self, id: TypeId) -> bool {
        // These need nothing but each other, as far as is known.
        let mut endless: HashSet<TypeId> = HashSet::new();
        let mut waiting = vec![id];
        while let Some(id) = waiting.pop() {
            if let Some(making) = self.making.get(&id)
                && endless.insert(id)
            {
                waiting.extend(&making.fields);
            }
        }
        loop {
            let before = endless.len();
            let known = endless.clone();
            endless.retain(|id| {
                let making = &self.making[id];
                let needs = |fields: Range<usize>| {
                    (making.fields[fields].iter()).any(|field| known.contains(field))
                };
                match &self.headers.things[making.thing].shapes[..] {
                    [] => needs(0..making.fields.len()),
                    shapes => shapes.iter().all(|shape| needs(shape.fields.clone())),
                }
            });
            if endless.len() == before {
                return !endless.contains(&id);
            }
        }
    }

    /// `path` leads to the thing that is inside itself, whose last field is
    /// `inner` again.
    fn contains_itself(&mut self, path: &[(TypeId, usize)], inner: TypeId) {
        if !self.never_ends.insert(inner) {
            return;
        }
        let start = path.iter().position(|(thing, _)| *thing == inner);
        let start = start.expect("it is open");
        let between: Vec<&str> = (path[start + 1..].iter())
            .map(|(thing, _)| self.types.name(*thing))
            .collect();
        let (outer, field) = path.last().expect("it has a field");
        let outer = &self.headers.things[self.making[outer].thing];
        let headers::Field {
            name: field_name,
            written_type: written,
            ..
        } = &outer.fields[*field];
        let has_shapes = !outer.shapes.is_empty();
        let name = self.types.name(inner);
        let through = match between.is_empty() {
            true => String::new(),
            false => format!(" through {}", between.join(" and ")),
        };
        let message = format!(
            "{} always needs another {name} inside{through}, so making one would never end.",
            an(name)
        );
        let error = values::capitalized(Diagnostic::new(Code::E0240, written.span, message));
        let field = format!("{}: {name} or nothing", field_name.text);
        self.error(error.fix(match has_shapes {
            true => format!("add a shape without one, or say that it may be missing: \"{field}\"."),
            false => format!("say that it may be missing: \"{field}\"."),
        }));
    }

    pub(super) fn written_type(&mut self, written: &TypeName) -> TypeId {
        match &written.kind {
            TypeNameKind::Named(name) => match self.frame.type_names.get(name) {
                Some(ty) => *ty,
                None => self.find_type(name, written.span),
            },
            TypeNameKind::Any(name) => match self.frame.type_names.get(name) {
                Some(ty) => *ty,
                None => {
                    let message = "\"any\" only goes in the first line of a function or a thing.";
                    let error = Diagnostic::new(Code::E0138, written.span, message);
                    self.error(error.fix(format!("write only \"{name}\", or the type itself.")));
                    Types::UNKNOWN
                }
            },
            TypeNameKind::Made(name, parts) => self.made_type(name, parts, written.span),
            TypeNameKind::List(item) => {
                let item = self.written_type(item);
                self.types.list_of(item)
            }
            TypeNameKind::Maybe(inner) => {
                let inner = self.written_type(inner);
                self.types.maybe_of(inner)
            }
            TypeNameKind::Function(function) => {
                let parameters = function.parameters.iter();
                let parameters = parameters
                    .map(|(_, mode, part)| (*mode, self.written_type(part)))
                    .collect();
                let result = function.result.as_ref();
                let result = result.map_or(Types::NOTHING, |result| self.written_type(result));
                self.types.function_of(crate::types::Signature {
                    parameters,
                    result,
                    can_fail: function.can_fail,
                })
            }
        }
    }

    /// `Stack of Int`
    fn made_type(&mut self, name: &str, parts: &[(Word, TypeName)], span: Span) -> TypeId {
        let types: Vec<TypeId> = parts.iter().map(|(_, ty)| self.written_type(ty)).collect();
        let words: Vec<Word> = parts.iter().map(|(word, _)| *word).collect();
        match name {
            "Map" if words == [Word::Of, Word::To] => return self.map_type(&types, span),
            "Map" => return self.map_type(&[], span),
            "Set" => return self.set_type(&types, span),
            _ => {}
        }
        let Some(at) = self.headers.thing_number(name, span.file) else {
            let ty = match self.frame.type_names.get(name) {
                Some(ty) => *ty,
                None => self.find_type(name, span),
            };
            if ty != Types::UNKNOWN {
                self.not_for_any(name, span);
            }
            return Types::UNKNOWN;
        };
        let any = &self.headers.things[at].any;
        if any.is_empty() {
            self.not_for_any(name, span);
            return Types::UNKNOWN;
        }
        let words = parts.iter().map(|(word, _)| word);
        if !words.eq(any.iter().map(|(word, _)| word)) {
            let form = any.iter().map(|(word, _)| format!(" {} _", word.text()));
            let form = form.collect::<String>();
            let error = Diagnostic::new(
                Code::E0265,
                span,
                format!("{name} is written \"{name}{form}\", with a type for each _."),
            );
            self.error(error);
            return Types::UNKNOWN;
        }
        self.make(at, types, span)
    }

    fn not_for_any(&mut self, name: &str, span: Span) {
        let message = format!("{name} isn't made for other types, so nothing goes after it.");
        let error = Diagnostic::new(Code::E0265, span, message);
        self.error(error.fix(format!("write only \"{name}\".")));
    }

    /// The type called `name`. Reports an error if there is none.
    pub(super) fn find_type(&mut self, name: &str, span: Span) -> TypeId {
        if let Some(ty) = self.types.find(name) {
            return ty;
        }
        let known = self.headers.thing_number(name, span.file);
        if let Some(ty) = known.and_then(|at| self.plain_things.get(&at)) {
            return *ty;
        }
        if let Some(hidden) = self.headers.hidden_thing(name, span.file) {
            let thing = (self.headers.things.iter()).find(|thing| thing.name.span == hidden);
            let word = match thing.is_some_and(|thing| thing.shapes.is_empty()) {
                true => "thing",
                false => "choice",
            };
            let error = headers::not_public(Code::E0214, name, word, hidden, span, self.sources);
            self.error(error);
            return Types::UNKNOWN;
        }
        let meant = match name.to_lowercase().as_str() {
            "integer" | "long" | "number" | "int64" => Some("Int"),
            "double" | "real" | "decimal" | "float64" => Some("Float"),
            "boolean" => Some("Bool"),
            "string" | "str" | "char" => Some("Text"),
            "array" | "vector" | "vec" => Some("a type such as List of Int"),
            _ => {
                let own = self.headers.thing_names(span.file);
                similar(name, self.types.names().chain(own))
            }
        };
        if matches!(name, "Map" | "Set") {
            let form = if name == "Map" {
                "Map of Text to Int"
            } else {
                "Set of Text"
            };
            let message = format!("{name} has to say what is in it.");
            let error = Diagnostic::new(Code::E0265, span, message);
            self.error(error.fix(format!("write it like \"{form}\".")));
            return Types::UNKNOWN;
        }
        if let Some(thing) = self
            .headers
            .thing(name, span.file)
            .filter(|thing| !thing.any.is_empty())
        {
            let form = (thing.any.iter()).map(|(word, _)| format!(" {} Int", word.text()));
            let form = form.collect::<String>();
            let message = format!("{name} can be for any type, so it has to say for which.");
            let error = Diagnostic::new(Code::E0265, span, message);
            self.error(error.fix(format!("write it like \"{name}{form}\".")));
            return Types::UNKNOWN;
        }
        if let Some(choice) = self.headers.choice_with(name, span.file) {
            let choice = &self.headers.things[choice].name.text;
            let message = format!("{name} is a shape of {choice}, and not a type by itself.");
            self.error(Diagnostic::new(Code::E0214, span, message).fix(format!("write {choice}.")));
            return Types::UNKNOWN;
        }
        let fix = match meant {
            _ if Part::with(name).is_some() => {
                Part::with(name).expect("just checked").missing_use(name)
            }
            Some(meant) => format!("write {meant}."),
            None => format!(
                "use a type such as Int, Float, Bool or Text, or define this one with \"thing {name}\"."
            ),
        };
        let error = Diagnostic::new(
            Code::E0214,
            span,
            format!("There is no type called {name}."),
        );
        let mut error = error.fix(fix);
        if let Some(part) = Part::with(name) {
            error = error.edit(Edit::Use(part.name));
        }
        self.error(error);
        Types::UNKNOWN
    }
}

/// The shapes of a choice, as the types know them.
fn shapes(thing: &headers::Thing) -> Vec<Shape> {
    let shapes = thing.shapes.iter().map(|shape| Shape {
        name: shape.name.text.clone(),
        fields: shape.fields.start as u32..shape.fields.end as u32,
    });
    shapes.collect()
}
