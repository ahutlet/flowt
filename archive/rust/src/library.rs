//! The library: files in Flowt that are kept inside the compiler, and that
//! programs bring in with `use` (SPEC.md section 18).

use crate::source::Span;
use crate::token::{Piece, Token, TokenKind};

/// A part that a program can use.
pub struct Part {
    pub name: &'static str,
    pub source: &'static str,
}

/// What every program has, without a `use`.
pub const ALWAYS: Part = Part {
    name: "numbers",
    source: include_str!("../../../library/numbers.flowt"),
};

pub const PARTS: [Part; 9] = [
    Part {
        name: "database",
        source: include_str!("../../../library/database.flowt"),
    },
    Part {
        name: "files",
        source: include_str!("../../../library/files.flowt"),
    },
    Part {
        name: "input",
        source: include_str!("../../../library/input.flowt"),
    },
    Part {
        name: "json",
        source: include_str!("../../../library/json.flowt"),
    },
    Part {
        name: "lists",
        source: include_str!("../../../library/lists.flowt"),
    },
    Part {
        name: "network",
        source: include_str!("../../../library/network.flowt"),
    },
    Part {
        name: "random",
        source: include_str!("../../../library/random.flowt"),
    },
    Part {
        name: "text",
        source: include_str!("../../../library/text.flowt"),
    },
    Part {
        name: "time",
        source: include_str!("../../../library/time.flowt"),
    },
];

/// A `use` line in a program.
pub struct Use {
    pub what: Used,
    /// What comes after `use`.
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Used {
    /// `use files`: a part of the library, or a library of one's own.
    Name(String),
    /// `use "shapes.flowt"`
    File(String),
}

impl Part {
    pub fn find(name: &str) -> Option<&'static Part> {
        PARTS.iter().find(|part| part.name == name)
    }

    /// The part that has a function or a thing with this name.
    pub fn with(name: &str) -> Option<&'static Part> {
        PARTS.iter().find(|part| part.has(name))
    }

    /// How to fix a program that uses `name` without this part.
    pub fn missing_use(&self, name: &str) -> String {
        format!(
            "write \"use {}\" at the top of the file. That part of the library has {name}.",
            self.name
        )
    }

    /// Whether it has a public function or a thing with this name.
    pub fn has(&self, name: &str) -> bool {
        self.source.lines().any(|line| {
            let rest = line.strip_prefix("public to ");
            let rest = rest.or_else(|| line.strip_prefix("public thing "));
            rest.is_some_and(|rest| rest.split(' ').next() == Some(name))
        })
    }

    /// Whether any of these tokens names something in it.
    pub fn is_used_in<'a>(&self, mut tokens: impl Iterator<Item = &'a Token>) -> bool {
        tokens.any(|token| match &token.kind {
            TokenKind::Name(name) | TokenKind::TypeName(name) => self.has(name),
            TokenKind::Text(pieces) => pieces.iter().any(|piece| match piece {
                Piece::Insert(tokens) => self.is_used_in(tokens.iter()),
                Piece::Letters(_) => false,
            }),
            _ => false,
        })
    }
}
