//! Errors, written for a person or as JSON (SPEC.md section 12).

use std::fmt::{self, Write};

use crate::source::{Sources, Span};

macro_rules! codes {
    ($($(#[$about:meta])* $code:ident,)*) => {
        /// What kind of error it is. A code never changes meaning: a new kind
        /// of error gets a new code.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Code {
            $($(#[$about])* $code,)*
        }

        impl Code {
            pub const ALL: &[Code] = &[$(Code::$code,)*];
        }

        impl fmt::Display for Code {
            fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str(match self {
                    $(Code::$code => stringify!($code),)*
                })
            }
        }
    };
}

codes! {
    // How the code is written.
    /// The file isn't UTF-8 text.
    E0100,
    /// A symbol Flowt doesn't use.
    E0101,
    /// A tab outside text and comments.
    E0102,
    /// Wrong indentation.
    E0103,
    /// Text without a closing quote.
    E0104,
    /// A number written in a form Flowt doesn't use.
    E0105,
    /// An unknown escape in text.
    E0106,
    /// `{}` used wrongly in text.
    E0107,
    /// `==` or `!=`.
    E0108,
    /// A reserved word used as a name.
    E0109,
    /// A name written in a form Flowt doesn't use.
    E0110,
    /// Something is missing, or doesn't belong where it is.
    E0111,
    /// Comparisons in a row.
    E0112,
    /// A block is missing.
    E0113,
    /// A line that does nothing.
    E0114,
    /// `break` or `continue` outside a loop.
    E0115,
    /// A comma action used wrongly.
    E0116,
    /// `else` without an `if`.
    E0117,
    /// Nested too deeply.
    E0118,
    /// A line that can never run.
    E0119,
    /// `return` outside a function.
    E0120,
    /// A call that doesn't follow its function's pattern.
    E0121,
    /// A function's first line written wrongly.
    E0122,
    /// A function defined inside a block.
    E0123,
    /// A call inside a call without parentheses.
    E0124,
    /// `with 2 decimals` used wrongly.
    E0125,
    /// A thing defined inside a block.
    E0126,
    /// A thing's definition written wrongly.
    E0127,
    /// Making a thing without naming each field.
    E0128,
    /// Changing something that isn't a name, or part of one.
    E0129,
    /// `otherwise` where it doesn't fit, or with the wrong thing after it.
    E0130,
    /// `or nothing` or `or fails` written wrongly in a type.
    E0131,
    /// A `use` line that is written wrongly, or isn't at the top.
    E0132,
    /// The library has no part with this name.
    E0133,
    /// A `use` line that isn't needed.
    E0134,
    /// A `choice` that is written wrongly.
    E0135,
    /// A `match` that is written wrongly.
    E0136,
    /// A `constant` that is written wrongly, or isn't at the top level.
    E0137,
    /// `any` or `needs` written wrongly.
    E0138,
    /// A file that another one uses, and that does things by itself.
    E0139,
    /// A file that uses itself.
    E0140,
    /// Leaving a parallel loop.
    E0141,
    /// Calling C outside of `unsafe`, or an `unsafe` that is written wrongly or
    /// not needed.
    E0142,
    /// A `foreign` block that is written wrongly.
    E0143,
    /// A `test` or a `check` that is written wrongly, or in the wrong place.
    E0144,
    /// A function that calls itself with the same values, with math after that.
    E0145,
    /// Part of Flowt, but not built yet.
    E0199,

    // Names and types.
    /// A name without a value.
    E0201,
    /// A name that may not have a value here.
    E0202,
    /// A value of another type than the name holds.
    E0203,
    /// A number too large for its type.
    E0204,
    /// `+` on text.
    E0205,
    /// Math on something that isn't a number.
    E0206,
    /// Comparing different kinds of value.
    E0207,
    /// `<` and its relatives on something that isn't a number.
    E0208,
    /// A condition that isn't true or false.
    E0209,
    /// `and`, `or` or `not` on something that isn't true or false.
    E0210,
    /// Storing into a loop variable.
    E0211,
    /// A loop variable whose name is in use.
    E0212,
    /// A range that isn't made of whole numbers.
    E0213,
    /// An unknown type.
    E0214,
    /// A type written on a name that already has one.
    E0215,
    /// `//` or `%` on decimal numbers.
    E0216,
    /// A name that belongs to a function.
    E0217,
    /// An unknown function.
    E0218,
    /// A name from outside the function that uses it.
    E0219,
    /// Two functions with one name.
    E0220,
    /// Two parameters with one name.
    E0221,
    /// Storing into a parameter.
    E0222,
    /// A value of the wrong type given to a function.
    E0223,
    /// Using the result of a function that returns nothing.
    E0224,
    /// A function that calls itself before its result type is known.
    E0225,
    /// Returning a value of the wrong type.
    E0226,
    /// A function that can end without returning its value.
    E0227,
    /// A public function that doesn't state its types.
    E0228,
    /// A function that seems to change a name outside it.
    E0229,
    /// Sizes of numbers that don't mix.
    E0230,
    /// Two things with one name.
    E0231,
    /// A field that is there twice.
    E0232,
    /// A field the thing doesn't have.
    E0233,
    /// A field left out when making a thing.
    E0234,
    /// `.field` on something that isn't a thing.
    E0235,
    /// `[0]` on something that isn't a list.
    E0236,
    /// A position that no list can have.
    E0237,
    /// Different types in one list.
    E0238,
    /// An empty list that doesn't say what it will hold.
    E0239,
    /// A thing that contains itself.
    E0240,
    /// A `for` over something that isn't a list.
    E0241,
    /// A conversion that isn't from a number to a number.
    E0242,
    // E0243 was for showing a whole list or thing, before Flowt could.
    /// `-` on a type without negative numbers.
    E0244,
    /// A thing that holds too much directly.
    E0245,
    /// Using a value that may be missing without checking it.
    E0246,
    /// Checking for nothing where there is always a value.
    E0247,
    /// `nothing` where there has to be a value, or where its type isn't known.
    E0248,
    /// A call that can fail, without saying what happens then.
    E0249,
    /// `otherwise` after something that can't be missing or fail.
    E0250,
    /// `fail` in a function whose first line doesn't say so.
    E0251,
    /// A function that can return nothing without saying so in its first line.
    E0252,
    /// A reason that isn't text.
    E0253,
    /// A value after `otherwise` of another type than what it replaces.
    E0254,
    /// A block after `otherwise` that has no value and doesn't leave.
    E0255,
    /// `problem`, or `fail` without a reason, where nothing failed.
    E0256,
    /// `is in` with something that can't be there, or that nothing can be in.
    E0257,
    /// Asking for the shape of something that isn't a choice.
    E0258,
    /// A choice that has no such shape.
    E0259,
    /// Part of a `match` that can never run.
    E0260,
    /// A `match` that leaves shapes out.
    E0261,
    /// A field of a value that may have another shape.
    E0262,
    /// Storing into a constant, or giving another value its name.
    E0263,
    /// A constant whose value needs the running program.
    E0264,
    /// Nothing says which type a thing for any type is for.
    E0265,
    /// A type that lacks what a function needs, such as an order.
    E0266,
    /// A key or a value that a map or a set can't have.
    E0267,
    /// A function that can't be the value that is needed here.
    E0268,
    /// Something public that needs something that isn't.
    E0269,
    /// A parallel loop through something that isn't a list or a range.
    E0270,
    /// A type that C doesn't know.
    E0271,
    /// A function in C that is described in two ways.
    E0272,
    /// A check that something fails, when it never can.
    E0273,
    /// A field whose usual value isn't known before the program runs.
    E0274,
    /// A usual value that needs itself.
    E0275,

    // Ownership.
    /// Using a value after giving it away.
    E0301,
    /// Storing an existing value without choosing to copy or give it.
    E0302,
    /// Returning or giving away a value that belongs to the caller.
    E0303,
    /// Returning or giving away part of a list, or of a new value.
    E0304,
    /// Changing a list while a `for` goes through it.
    E0305,
    /// Changing a value, or giving it away, while the same line uses it.
    E0306,
    /// `give` where nothing takes the value, or where it is new already.
    E0307,
    /// `give` on something that is copied freely.
    E0308,
    /// Giving a value away where the code may run again, or not at all.
    E0309,
    /// A call that changes something in the middle of a line.
    E0310,
    /// Giving away what a function only borrowed to change, without a new value
    /// in its place when the function ends.
    E0311,
    /// Changing something that other rounds of a parallel loop can see.
    E0312,
    /// Looking at a list that other rounds of a parallel loop add to.
    E0313,

    // Errors that stop a running program.
    /// A whole number grew too large or too small.
    E0901,
    /// Whole-number division by zero.
    E0902,
    /// Out of memory.
    E0903,
    /// The output couldn't be written.
    E0904,
    /// Functions kept calling each other until there was no room left.
    E0905,
    /// A position that isn't in the list.
    E0906,
    /// A conversion whose result doesn't fit.
    E0907,
    /// The average, smallest or largest of nothing.
    E0908,
    /// Lists inside each other, too deep to follow.
    E0909,
    /// The program itself says `fail`.
    E0910,
    /// Something in a test that isn't true.
    E0911,
}

#[derive(Clone, Debug)]
pub struct Diagnostic {
    pub code: Code,
    pub span: Span,
    pub message: String,
    pub fix: Option<String>,
    /// What `flowt fix` can write to do what the fix says. If there are several
    /// ways the best one comes first, and the last one always works.
    pub edits: Vec<Edit>,
}

/// A change to the source of a program.
#[derive(Clone, Debug, PartialEq)]
pub enum Edit {
    /// Writes this in place of what is there now.
    Write(Span, String),
    /// Gives what has this name another one, everywhere in the file.
    Rename(Span, String),
    /// Adds a `use` line for this part of the library.
    Use(&'static str),
}

impl Diagnostic {
    pub fn new(code: Code, span: Span, message: impl Into<String>) -> Diagnostic {
        Diagnostic {
            code,
            span,
            message: message.into(),
            fix: None,
            edits: Vec::new(),
        }
    }

    /// A way to do what the fix says.
    pub fn edit(mut self, edit: Edit) -> Diagnostic {
        self.edits.push(edit);
        self
    }

    /// The same for something to write before a place.
    pub fn insert(self, before: Span, text: &str) -> Diagnostic {
        let end = before.start;
        self.edit(Edit::Write(Span { end, ..before }, text.into()))
    }

    pub fn fix(mut self, fix: impl Into<String>) -> Diagnostic {
        self.fix = Some(fix.into());
        self
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Person,
    Json,
}

impl Format {
    pub fn render(self, error: &Diagnostic, sources: &Sources) -> String {
        let place = sources.place(error.span);
        let mut out = String::new();
        match self {
            Format::Person => {
                // Tabs would put the marker in the wrong place.
                let source = place.line_text.replace('\t', " ");
                let _ = write!(
                    out,
                    "{} {} line {}\n    {}\n    {}{}\n{}\n",
                    error.code,
                    place.path,
                    place.line,
                    source.trim_end(),
                    " ".repeat(place.column - 1),
                    "^".repeat(place.length),
                    error.message,
                );
                if let Some(fix) = &error.fix {
                    let _ = writeln!(out, "Fix: {fix}");
                }
            }
            Format::Json => {
                let _ = writeln!(
                    out,
                    "{{\"code\":\"{}\",\"file\":{},\"line\":{},\"column\":{},\"length\":{},\"message\":{},\"fix\":{}}}",
                    error.code,
                    json_text(place.path),
                    place.line,
                    place.column,
                    place.length,
                    json_text(&error.message),
                    error.fix.as_deref().map_or("null".into(), json_text),
                );
            }
        }
        out
    }

    /// An error that belongs to a whole program and not to one line of it.
    pub fn render_without_line(self, code: Code, path: &str, message: &str) -> String {
        match self {
            Format::Person => format!("{code} {path}\n{message}\n"),
            Format::Json => format!(
                "{{\"code\":\"{code}\",\"file\":{},\"line\":null,\"column\":null,\"length\":null,\"message\":{},\"fix\":null}}\n",
                json_text(path),
                json_text(message),
            ),
        }
    }
}

pub(crate) fn json_text(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}
