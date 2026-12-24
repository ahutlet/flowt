//! Every type a program uses. Other stages ask questions about a `TypeId` and
//! never list the built-in types themselves, so generic and choice types can
//! be added here.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use crate::ast::Mode;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TypeId(u32);

impl TypeId {
    /// A different number for each type of a program.
    pub fn number(self) -> u32 {
        self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Type {
    Whole {
        bits: u32,
        signed: bool,
    },
    Decimal {
        bits: u32,
    },
    Bool,
    Text,
    /// A list of this type.
    List(TypeId),
    /// Values of the second type, each with a key of the first.
    Map(TypeId, TypeId),
    /// A set of values of this type.
    Set(TypeId),
    /// Defined by the program. [`Types::fields`] has what is in it.
    Thing,
    /// One of several shapes, which [`Types::shapes`] has. The fields of all of
    /// them are numbered through.
    Choice,
    /// This type `or nothing`.
    Maybe(TypeId),
    /// A value of this type in memory of its own. Only a field is kept like
    /// this, where a thing would be inside itself. Programs never see it.
    Apart(TypeId),
    /// A type that can be anything, while a function for any type is checked by
    /// itself. Programs that run have none.
    Any {
        /// Whether the function needs to compare it with `<`.
        compares: bool,
    },
    /// Something that belongs to C. A program can only keep it and hand it back.
    Handle,
    /// A function, as a value. [`Types::function`] has how it is called.
    Function,
    /// What a function without a result returns, and the type of `nothing`
    /// before it is known what is missing.
    Nothing,
    /// The type of something that already has an error. It fits everywhere, so
    /// one mistake is reported once.
    Unknown,
}

pub struct Field {
    pub name: String,
    pub ty: TypeId,
    /// The type of the place that leads to its value, if that is apart.
    pub apart: Option<TypeId>,
}

impl Field {
    /// The type of what is in the thing itself.
    pub fn kept(&self) -> TypeId {
        self.apart.unwrap_or(self.ty)
    }
}

/// How a function is called, and what it gives back.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Signature {
    pub parameters: Vec<(Mode, TypeId)>,
    pub result: TypeId,
    pub can_fail: bool,
}

/// A shape of a choice.
pub struct Shape {
    pub name: String,
    /// Which fields of the choice belong to it.
    pub fields: Range<u32>,
}

impl Shape {
    pub fn fields_range(&self) -> Range<usize> {
        self.fields.start as usize..self.fields.end as usize
    }
}

struct Entry {
    kind: Type,
    name: String,
    /// The name without what it is for: `Stack`, and not `Stack of Int`.
    base: Option<String>,
    /// Which thing of the program it is made from, and for which types.
    made: Option<(usize, Vec<TypeId>)>,
    fields: Vec<Field>,
    shapes: Vec<Shape>,
    function: Option<Signature>,
    /// Whether it holds memory that has to be freed.
    owns: bool,
    /// How many lists are inside each other.
    depth: u32,
}

pub struct Types {
    entries: Vec<Entry>,
    /// The built-in types with a name of one word.
    by_name: HashMap<String, TypeId>,
    /// By the type of their items.
    lists: HashMap<TypeId, TypeId>,
    /// By the type of what may be missing.
    maybes: HashMap<TypeId, TypeId>,
    /// By the type of what is apart.
    aparts: HashMap<TypeId, TypeId>,
    /// By the types of their keys and values.
    maps: HashMap<(TypeId, TypeId), TypeId>,
    sets: HashMap<TypeId, TypeId>,
    /// Things for any type, by which one and for which types.
    made: HashMap<(usize, Vec<TypeId>), TypeId>,
    functions: HashMap<Signature, TypeId>,
}

/// In the order of the constants below.
const BUILT_IN: &[(&str, Type)] = &[
    ("Int", whole(64, true)),
    ("Float", Type::Decimal { bits: 64 }),
    ("Bool", Type::Bool),
    ("Text", Type::Text),
    ("?", Type::Unknown),
    ("nothing", Type::Nothing),
    ("Int8", whole(8, true)),
    ("Int16", whole(16, true)),
    ("Int32", whole(32, true)),
    ("UInt8", whole(8, false)),
    ("UInt16", whole(16, false)),
    ("UInt32", whole(32, false)),
    ("UInt64", whole(64, false)),
    ("Float32", Type::Decimal { bits: 32 }),
    ("Handle", Type::Handle),
];

const fn whole(bits: u32, signed: bool) -> Type {
    Type::Whole { bits, signed }
}

/// Whether this name can't be given to a thing.
pub fn is_built_in(name: &str) -> bool {
    matches!(name, "List" | "Map" | "Set") || BUILT_IN.iter().any(|(built_in, _)| *built_in == name)
}

impl Types {
    pub const INT: TypeId = TypeId(0);
    pub const FLOAT: TypeId = TypeId(1);
    pub const BOOL: TypeId = TypeId(2);
    pub const TEXT: TypeId = TypeId(3);
    pub const UNKNOWN: TypeId = TypeId(4);
    pub const NOTHING: TypeId = TypeId(5);
    pub const HANDLE: TypeId = TypeId(14);

    pub fn built_in() -> Types {
        let mut types = Types {
            entries: Vec::new(),
            by_name: HashMap::new(),
            lists: HashMap::new(),
            maybes: HashMap::new(),
            aparts: HashMap::new(),
            maps: HashMap::new(),
            sets: HashMap::new(),
            made: HashMap::new(),
            functions: HashMap::new(),
        };
        for (name, kind) in BUILT_IN {
            let id = types.add_named(name, *kind);
            types.by_name.insert(name.to_string(), id);
        }
        types
    }

    fn add(&mut self, entry: Entry) -> TypeId {
        self.entries.push(entry);
        TypeId(self.entries.len() as u32 - 1)
    }

    fn add_named(&mut self, name: &str, kind: Type) -> TypeId {
        self.add(Entry {
            kind,
            name: name.to_string(),
            base: None,
            made: None,
            fields: Vec::new(),
            shapes: Vec::new(),
            function: None,
            owns: kind == Type::Text,
            depth: 0,
        })
    }

    /// Adds a thing whose fields aren't known yet.
    pub fn add_thing(&mut self, name: &str) -> TypeId {
        self.add_named(name, Type::Thing)
    }

    /// Adds a choice whose fields aren't known yet.
    pub fn add_choice(&mut self, name: &str, shapes: Vec<Shape>) -> TypeId {
        let id = self.add_named(name, Type::Choice);
        self.entries[id.0 as usize].shapes = shapes;
        id
    }

    /// The type of a thing or a choice for these types, and whether it is new.
    /// Then it has no fields yet. `parts` is how the types are written after
    /// its name.
    pub fn make(
        &mut self,
        (thing, for_types): (usize, Vec<TypeId>),
        base: &str,
        parts: &str,
        shapes: Vec<Shape>,
    ) -> (TypeId, bool) {
        let key = (thing, for_types);
        if let Some(known) = self.made.get(&key) {
            return (*known, false);
        }
        let id = self.add(Entry {
            kind: match shapes.is_empty() {
                true => Type::Thing,
                false => Type::Choice,
            },
            name: format!("{base} {parts}"),
            base: Some(base.into()),
            made: Some(key.clone()),
            fields: Vec::new(),
            shapes,
            function: None,
            owns: false,
            depth: 0,
        });
        self.made.insert(key, id);
        (id, true)
    }

    /// Which thing of the program this is made from, and for which types.
    pub fn made_from(&self, id: TypeId) -> Option<&(usize, Vec<TypeId>)> {
        self.entry(id).made.as_ref()
    }

    /// Adds a type that can be anything, with the name it has in one function.
    pub fn add_any(&mut self, name: &str, compares: bool) -> TypeId {
        self.add(Entry {
            kind: Type::Any { compares },
            name: name.into(),
            base: None,
            made: None,
            fields: Vec::new(),
            shapes: Vec::new(),
            function: None,
            // It has to be right for types that own memory.
            owns: true,
            depth: 0,
        })
    }

    /// The things inside this one must have their fields already, unless they are
    /// apart.
    pub fn set_fields(&mut self, thing: TypeId, fields: Vec<Field>) {
        let owns = (fields.iter()).any(|field| !self.copies_freely(field.kept()));
        let entry = &mut self.entries[thing.0 as usize];
        entry.owns = owns;
        entry.fields = fields;
    }

    /// The type of a list of these items.
    pub fn list_of(&mut self, item: TypeId) -> TypeId {
        if let Some(known) = self.lists.get(&item) {
            return *known;
        }
        let name = format!("List of {}", self.name_inside(item));
        let list = self.add(Entry {
            kind: Type::List(item),
            name,
            base: None,
            made: None,
            fields: Vec::new(),
            shapes: Vec::new(),
            function: None,
            owns: true,
            depth: self.entry(item).depth + 1,
        });
        self.lists.insert(item, list);
        list
    }

    /// The type of a map from these keys to these values.
    pub fn map_of(&mut self, key: TypeId, value: TypeId) -> TypeId {
        if let Some(known) = self.maps.get(&(key, value)) {
            return *known;
        }
        // What is found in it may be missing.
        self.maybe_of(value);
        let map = self.add(Entry {
            kind: Type::Map(key, value),
            name: format!(
                "Map of {} to {}",
                self.name_inside(key),
                self.name_inside(value)
            ),
            base: None,
            made: None,
            fields: Vec::new(),
            shapes: Vec::new(),
            function: None,
            owns: true,
            depth: self.depth(key).max(self.depth(value)) + 1,
        });
        self.maps.insert((key, value), map);
        map
    }

    /// The type of a set of these values.
    pub fn set_of(&mut self, item: TypeId) -> TypeId {
        if let Some(known) = self.sets.get(&item) {
            return *known;
        }
        let set = self.add(Entry {
            kind: Type::Set(item),
            name: format!("Set of {}", self.name_inside(item)),
            base: None,
            made: None,
            fields: Vec::new(),
            shapes: Vec::new(),
            function: None,
            owns: true,
            depth: self.depth(item) + 1,
        });
        self.sets.insert(item, set);
        set
    }

    /// The type of a function that is called like this.
    pub fn function_of(&mut self, signature: Signature) -> TypeId {
        if let Some(known) = self.functions.get(&signature) {
            return *known;
        }
        let mut name = "function".to_string();
        for (at, (mode, ty)) in signature.parameters.iter().enumerate() {
            name += if at == 0 { " of " } else { " with " };
            name += match mode {
                Mode::Look => "",
                Mode::Change => "changing ",
                Mode::Take => "take ",
            };
            name += &self.name_inside(*ty);
        }
        if signature.result != Types::NOTHING || signature.can_fail {
            name += &format!(" returns {}", self.name(signature.result));
        }
        if signature.can_fail {
            name += " or fails";
        }
        let function = self.add(Entry {
            kind: Type::Function,
            name,
            base: None,
            made: None,
            fields: Vec::new(),
            shapes: Vec::new(),
            function: Some(signature.clone()),
            owns: false,
            depth: 0,
        });
        self.functions.insert(signature, function);
        function
    }

    /// How a function in a value of this type is called.
    pub fn function(&self, id: TypeId) -> Option<&Signature> {
        self.entry(id).function.as_ref()
    }

    /// What finds something in a map or a set: a key, or the value itself.
    pub fn key(&self, id: TypeId) -> Option<TypeId> {
        match self.get(id) {
            Type::Map(key, _) | Type::Set(key) => Some(key),
            _ => None,
        }
    }

    /// Whether a value of this type can be a key: anything without maps and
    /// sets inside.
    pub fn can_be_key(&self, id: TypeId) -> bool {
        // A thing can have a list of itself, so each is looked at once.
        let mut waiting = vec![id];
        let mut seen = HashSet::new();
        while let Some(id) = waiting.pop() {
            if !seen.insert(id) {
                continue;
            }
            match self.get(id) {
                Type::Map(..) | Type::Set(_) => return false,
                Type::List(inner) | Type::Maybe(inner) => waiting.push(inner),
                _ => waiting.extend(self.fields(id).iter().map(|field| field.ty)),
            }
        }
        true
    }

    /// This type `or nothing`.
    pub fn maybe_of(&mut self, inner: TypeId) -> TypeId {
        if matches!(self.get(inner), Type::Maybe(_) | Type::Unknown) {
            return inner;
        }
        if let Some(known) = self.maybes.get(&inner) {
            return *known;
        }
        let maybe = self.add(Entry {
            kind: Type::Maybe(inner),
            name: format!("{} or nothing", self.name(inner)),
            base: None,
            made: None,
            fields: Vec::new(),
            shapes: Vec::new(),
            function: None,
            // This follows the type inside, which may not have its fields yet.
            owns: false,
            depth: self.entry(inner).depth,
        });
        self.maybes.insert(inner, maybe);
        maybe
    }

    /// This type in memory of its own.
    pub fn apart_of(&mut self, inner: TypeId) -> TypeId {
        if let Some(known) = self.aparts.get(&inner) {
            return *known;
        }
        let name = self.name(inner).to_string();
        let apart = self.add_named(&name, Type::Apart(inner));
        self.entries[apart.0 as usize].owns = true;
        self.aparts.insert(inner, apart);
        apart
    }

    /// The same, once every type is known.
    pub fn known_maybe(&self, inner: TypeId) -> TypeId {
        match self.get(inner) {
            Type::Maybe(_) => inner,
            _ => self.maybes[&inner],
        }
    }

    /// Whether this is only `nothing`, or lists of it, which says nothing about
    /// what is missing.
    pub fn is_nothing(&self, id: TypeId) -> bool {
        match self.get(id) {
            Type::List(item) => self.is_nothing(item),
            kind => kind == Type::Nothing,
        }
    }

    /// The type of what may be missing, if this is such a type.
    pub fn inside(&self, id: TypeId) -> Option<TypeId> {
        match self.get(id) {
            Type::Maybe(inner) => Some(inner),
            _ => None,
        }
    }

    /// The type of a value once it is known to be there.
    pub fn present(&self, id: TypeId) -> TypeId {
        self.inside(id).unwrap_or(id)
    }

    fn entry(&self, id: TypeId) -> &Entry {
        &self.entries[id.0 as usize]
    }

    pub fn get(&self, id: TypeId) -> Type {
        self.entry(id).kind
    }

    pub fn name(&self, id: TypeId) -> &str {
        &self.entry(id).name
    }

    /// The name of a thing as a program writes it to make one.
    pub fn base_name(&self, id: TypeId) -> &str {
        let entry = self.entry(id);
        entry.base.as_ref().unwrap_or(&entry.name)
    }

    /// The name inside another type, in parentheses if it needs them.
    pub fn name_inside(&self, id: TypeId) -> String {
        match self.get(id) {
            Type::Maybe(_) | Type::Function => format!("({})", self.name(id)),
            _ => self.name(id).into(),
        }
    }

    /// Whether two values of this type can be compared with `<`.
    pub fn has_order(&self, id: TypeId) -> bool {
        self.is_number(id) || matches!(self.get(id), Type::Text | Type::Any { compares: true })
    }

    /// The name with "a" or "an" before it.
    pub fn with_article(&self, id: TypeId) -> String {
        let name = self.name(id);
        match self.get(id) {
            Type::Maybe(inner) => format!("{} or nothing", self.with_article(inner)),
            Type::Text | Type::Nothing => name.to_string(),
            Type::Unknown => "something with an error in it".to_string(),
            _ => an(name),
        }
    }

    /// What a value is called in a sentence about all values like it.
    pub fn kind_of(&self, ty: TypeId) -> &'static str {
        let ty = self.present(ty);
        let holds_itself = self.fields(ty).iter().any(|field| field.apart.is_some());
        match self.get(ty) {
            Type::List(_) => "lists",
            Type::Map(..) => "maps",
            Type::Set(_) => "sets",
            Type::Thing if holds_itself => "things that hold others like them",
            Type::Choice if holds_itself => "choices that hold others like them",
            Type::Thing => "things that hold text or lists",
            Type::Choice => "choices that hold text or lists",
            Type::Any { .. } => "values of any type",
            _ => "text",
        }
    }

    /// The name with a few words for someone who doesn't know it.
    pub fn described(&self, id: TypeId) -> String {
        let name = self.with_article(id);
        match (id, self.get(id)) {
            (Types::INT, _) => format!("{name} (a whole number)"),
            (Types::FLOAT, _) => format!("{name} (a decimal number)"),
            (_, Type::Whole { .. }) => {
                let (low, high) = self.range(id).expect("it is a whole number");
                format!("{name} (a whole number from {low} to {high})")
            }
            (_, Type::Decimal { .. }) => format!("{name} (a small decimal number)"),
            (_, Type::Bool) => format!("{name} (true or false)"),
            (_, Type::Handle) => format!("{name} (something that belongs to C)"),
            (_, Type::Maybe(inner)) => format!("{} or nothing", self.described(inner)),
            _ => name,
        }
    }

    /// The built-in type with this name. `List` isn't one, because it needs to
    /// say what it holds.
    pub fn find(&self, name: &str) -> Option<TypeId> {
        self.by_name.get(name).copied()
    }

    /// The names of those that a program can write. The others have no capital
    /// letter.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        let names = self.by_name.keys().map(String::as_str);
        names.filter(|name| name.starts_with(|c: char| c.is_ascii_uppercase()))
    }

    pub fn is_whole(&self, id: TypeId) -> bool {
        matches!(self.get(id), Type::Whole { .. })
    }

    pub fn is_decimal(&self, id: TypeId) -> bool {
        matches!(self.get(id), Type::Decimal { .. })
    }

    pub fn is_number(&self, id: TypeId) -> bool {
        self.is_whole(id) || self.is_decimal(id)
    }

    pub fn is_signed(&self, id: TypeId) -> bool {
        matches!(self.get(id), Type::Whole { signed: true, .. })
    }

    /// Whether it is one number, a `Bool`, a function or a handle. Everything
    /// else is made of parts.
    pub fn is_single(&self, id: TypeId) -> bool {
        self.is_number(id) || self.get(id) == Type::Bool || self.is_pointer(id)
    }

    /// Whether it is only a place in memory, which can't be shown.
    pub fn is_pointer(&self, id: TypeId) -> bool {
        matches!(self.get(id), Type::Function | Type::Handle)
    }

    /// What a list holds.
    pub fn item(&self, id: TypeId) -> Option<TypeId> {
        match self.get(id) {
            Type::List(item) => Some(item),
            _ => None,
        }
    }

    /// Nothing for types that aren't things.
    pub fn fields(&self, id: TypeId) -> &[Field] {
        &self.entry(id).fields
    }

    /// Nothing for types that aren't choices.
    pub fn shapes(&self, id: TypeId) -> &[Shape] {
        &self.entry(id).shapes
    }

    /// The shape that a field of a choice belongs to.
    pub fn shape_with(&self, id: TypeId, field: u32) -> Option<u32> {
        let shapes = self.shapes(id).iter();
        let at = shapes
            .map(|shape| &shape.fields)
            .position(|fields| fields.contains(&field))?;
        Some(at as u32)
    }

    /// Every thing and every choice that a program can really have.
    pub fn things(&self) -> impl Iterator<Item = TypeId> {
        let ids = (0..self.entries.len() as u32).map(TypeId);
        let things = ids.filter(|id| matches!(self.get(*id), Type::Thing | Type::Choice));
        things.filter(|id| !self.is_open(*id))
    }

    /// Whether part of the type can be anything.
    pub fn is_open(&self, id: TypeId) -> bool {
        match self.get(id) {
            Type::Any { .. } | Type::Unknown => true,
            Type::List(inner) | Type::Maybe(inner) | Type::Set(inner) => self.is_open(inner),
            Type::Map(key, value) => self.is_open(key) || self.is_open(value),
            Type::Function => self.has_part(id, |ty| self.is_open(ty)),
            _ => (self.made_from(id))
                .is_some_and(|(_, types)| types.iter().any(|ty| self.is_open(*ty))),
        }
    }

    /// Whether it is a decimal number, or a list of them.
    pub fn is_decimals(&self, id: TypeId) -> bool {
        match self.get(id) {
            Type::List(inner) => self.is_decimals(inner),
            _ => self.is_decimal(id),
        }
    }

    /// How many lists are inside each other.
    pub fn depth(&self, id: TypeId) -> u32 {
        self.entry(id).depth
    }

    /// Whether storing a value again just copies it. Everything else has one
    /// owner that frees it (SPEC.md section 11).
    pub fn copies_freely(&self, id: TypeId) -> bool {
        !self.entry(self.present(id)).owns
    }

    /// Whether two types are the same. An unknown type can turn out to be
    /// anything.
    pub fn same(&self, a: TypeId, b: TypeId) -> bool {
        match (self.get(a), self.get(b)) {
            (Type::Unknown, _) | (_, Type::Unknown) => true,
            (Type::List(a), Type::List(b))
            | (Type::Maybe(a), Type::Maybe(b))
            | (Type::Set(a), Type::Set(b)) => self.same(a, b),
            (Type::Map(key, value), Type::Map(other_key, other_value)) => {
                self.same(key, other_key) && self.same(value, other_value)
            }
            (Type::Function, Type::Function) => {
                let (a, b) = (self.function(a), self.function(b));
                let (a, b) = (a.expect("it is one"), b.expect("it is one"));
                let mut pairs = a.parameters.iter().zip(&b.parameters);
                a.can_fail == b.can_fail
                    && a.parameters.len() == b.parameters.len()
                    && self.same(a.result, b.result)
                    && pairs.all(|((mode, a), (other, b))| mode == other && self.same(*a, *b))
            }
            _ => a == b,
        }
    }

    /// Whether a value of one type can go where the other is expected.
    pub fn accepts(&self, holds: TypeId, value: TypeId) -> bool {
        let is_missing_or_there = |inner| value == Types::NOTHING || self.same(inner, value);
        self.same(holds, value) || self.inside(holds).is_some_and(is_missing_or_there)
    }

    /// Whether part of the type is unknown.
    pub fn is_unknown(&self, id: TypeId) -> bool {
        match self.get(id) {
            Type::List(inner) | Type::Maybe(inner) | Type::Set(inner) => self.is_unknown(inner),
            Type::Map(key, value) => self.is_unknown(key) || self.is_unknown(value),
            Type::Function => self.has_part(id, |ty| self.is_unknown(ty)),
            kind => kind == Type::Unknown,
        }
    }

    /// Whether this is true for something that a function takes or returns.
    fn has_part(&self, function: TypeId, is_one: impl Fn(TypeId) -> bool) -> bool {
        self.function(function).is_some_and(|signature| {
            is_one(signature.result) || signature.parameters.iter().any(|(_, ty)| is_one(*ty))
        })
    }

    /// The smallest and largest value of a whole-number type.
    pub fn range(&self, id: TypeId) -> Option<(i128, i128)> {
        match self.get(id) {
            Type::Whole { bits, signed } => Some(whole_range(bits, signed)),
            _ => None,
        }
    }

    /// Whether a written whole number fits in a type.
    pub fn fits(&self, value: i128, id: TypeId) -> bool {
        self.range(id)
            .is_none_or(|(low, high)| (low..=high).contains(&value))
    }
}

fn whole_range(bits: u32, signed: bool) -> (i128, i128) {
    match signed {
        true => (-(1 << (bits - 1)), (1 << (bits - 1)) - 1),
        false => (0, (1 << bits) - 1),
    }
}

/// A name with "a" or "an" before it, by how it sounds.
pub fn an(name: &str) -> String {
    let is_vowel = |at: usize| {
        let letter = name.as_bytes().get(at);
        letter.is_some_and(|letter| b"aeiou".contains(&letter.to_ascii_lowercase()))
    };
    let sounds_like_vowel = match name.as_bytes().first() {
        // "a Unit" and "a UInt8" are said with "you", and "an Umbrella" isn't.
        Some(b'U') => !is_vowel(1) && !is_vowel(2),
        Some(_) => is_vowel(0) && !name.starts_with("One") || name.starts_with("Hour"),
        None => false,
    };
    match sounds_like_vowel {
        true => format!("an {name}"),
        false => format!("a {name}"),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn names_get_the_right_word_before_them() {
        for name in ["Empty", "Int", "Animal", "Umbrella", "Up", "Hour", "Orange"] {
            assert_eq!(super::an(name), format!("an {name}"));
        }
        for name in ["Full", "UInt8", "Unit", "User", "OneOrMore", "Horse", "X"] {
            assert_eq!(super::an(name), format!("a {name}"));
        }
    }
}
