//! Every type a program uses. Other stages ask questions about a `TypeId` and
//! never list the built-in types themselves, so generic and choice types can
//! be added here.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TypeId(u32);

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
    /// What a function without a result returns.
    Nothing,
    /// The type of something that already has an error. It fits everywhere, so
    /// one mistake is reported once.
    Unknown,
}

struct Entry {
    kind: Type,
    name: &'static str,
    /// The name with a few words for someone who doesn't know it.
    described: &'static str,
    ready: bool,
}

pub struct Types {
    entries: Vec<Entry>,
}

const fn whole(name: &'static str, described: &'static str, bits: u32, signed: bool) -> Entry {
    Entry {
        kind: Type::Whole { bits, signed },
        name,
        described,
        ready: false,
    }
}

const fn ready(name: &'static str, described: &'static str, kind: Type) -> Entry {
    Entry {
        kind,
        name,
        described,
        ready: true,
    }
}

impl Types {
    pub const INT: TypeId = TypeId(0);
    pub const FLOAT: TypeId = TypeId(1);
    pub const BOOL: TypeId = TypeId(2);
    pub const TEXT: TypeId = TypeId(3);
    pub const UNKNOWN: TypeId = TypeId(4);
    pub const NOTHING: TypeId = TypeId(5);

    pub fn built_in() -> Types {
        let int = Type::Whole {
            bits: 64,
            signed: true,
        };
        Types {
            entries: vec![
                ready("Int", "an Int (a whole number)", int),
                ready(
                    "Float",
                    "a Float (a decimal number)",
                    Type::Decimal { bits: 64 },
                ),
                ready("Bool", "a Bool (true or false)", Type::Bool),
                ready("Text", "Text", Type::Text),
                ready("?", "something with an error in it", Type::Unknown),
                ready("nothing", "nothing", Type::Nothing),
                whole("Int8", "an Int8", 8, true),
                whole("Int16", "an Int16", 16, true),
                whole("Int32", "an Int32", 32, true),
                whole("Int64", "an Int64", 64, true),
                whole("UInt8", "a UInt8", 8, false),
                whole("UInt16", "a UInt16", 16, false),
                whole("UInt32", "a UInt32", 32, false),
                whole("UInt64", "a UInt64", 64, false),
                Entry {
                    kind: Type::Decimal { bits: 32 },
                    name: "Float32",
                    described: "a Float32",
                    ready: false,
                },
            ],
        }
    }

    fn entry(&self, id: TypeId) -> &Entry {
        &self.entries[id.0 as usize]
    }

    pub fn get(&self, id: TypeId) -> Type {
        self.entry(id).kind
    }

    pub fn name(&self, id: TypeId) -> &'static str {
        self.entry(id).name
    }

    pub fn described(&self, id: TypeId) -> &'static str {
        self.entry(id).described
    }

    /// The type with this name, and whether this version can build it. Types
    /// that can't be written have a name without a capital letter.
    pub fn find(&self, name: &str) -> Option<(TypeId, bool)> {
        let at = self.entries.iter().position(|entry| entry.name == name)?;
        Some((TypeId(at as u32), self.entries[at].ready))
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

    /// Whether storing a value again just copies it. Everything else has one
    /// owner that frees it (SPEC.md section 11).
    pub fn copies_freely(&self, id: TypeId) -> bool {
        !matches!(self.get(id), Type::Text)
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
