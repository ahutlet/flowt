//! The header pass: every function's pattern, known before bodies are parsed
//! (SPEC.md section 9).
//!
//! Only the built-in functions exist so far. Milestone 2 adds the ones a
//! program defines.

use crate::token::Word;

pub struct Header {
    pub name: &'static str,
    /// The connector before each parameter. Only the first can be missing.
    pub connectors: &'static [Option<Word>],
    pub function: Option<Function>,
}

/// The functions that work today.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Function {
    Copy,
}

pub struct Headers {
    headers: Vec<Header>,
}

impl Headers {
    pub fn built_in() -> Headers {
        let of = |name, function| Header {
            name,
            connectors: &[Some(Word::Of)],
            function,
        };
        Headers {
            headers: vec![
                of("copy", Some(Function::Copy)),
                of("count", None),
                of("sum", None),
                of("average", None),
                of("smallest", None),
                of("largest", None),
                of("root", None),
                Header {
                    name: "add",
                    connectors: &[None, Some(Word::To)],
                    function: None,
                },
            ],
        }
    }

    pub fn get(&self, name: &str) -> Option<&Header> {
        self.headers.iter().find(|header| header.name == name)
    }
}

impl Header {
    /// A function that takes its first value directly keeps its name to
    /// itself. Others can share it with a value: `count = count of temps`.
    pub fn owns_name(&self) -> bool {
        !matches!(self.connectors.first(), Some(Some(_)))
    }
}
