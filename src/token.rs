//! What the lexer produces and the parser reads.

use crate::source::Span;

macro_rules! spelled {
    ($(#[$about:meta])* $name:ident { $($variant:ident $text:literal,)* }) => {
        $(#[$about])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum $name { $($variant,)* }

        impl $name {
            pub const ALL: &'static [$name] = &[$($name::$variant,)*];

            pub fn parse(text: &str) -> Option<$name> {
                match text {
                    $($text => Some($name::$variant),)*
                    _ => None,
                }
            }

            pub fn text(self) -> &'static str {
                match self { $($name::$variant => $text,)* }
            }
        }
    };
}

spelled! {
    /// Every reserved word. None of them can be a name.
    Word {
        If "if", Else "else", For "for", While "while", Break "break", Continue "continue",
        Return "return", Print "print",
        And "and", Or "or", Not "not", Is "is", True "true", False "false",
        Thing "thing", Public "public", Returns "returns",
        Changing "changing", Take "take", Give "give",
        Nothing "nothing", Fail "fail", Fails "fails", Otherwise "otherwise", Problem "problem",
        // Connectors. `to` also starts a function, and `in` and `to` are used by `for`.
        Of "of", About "about", To "to", From "from", With "with", In "in", By "by",
        Into "into", At "at",
        Use "use", Choice "choice", Match "match", Constant "constant",
        // Kept for later (SPEC.md section 15). The library already has `foreign`.
        Parallel "parallel", Unsafe "unsafe",
        Async "async", Wait "wait", Share "share", Try "try", As "as", Needs "needs",
        Foreign "foreign",
    }
}

impl Word {
    pub fn is_connector(self) -> bool {
        use Word::*;
        matches!(self, Of | About | To | From | With | In | By | Into | At)
    }

    /// Whether it will start a line in a later version.
    pub fn is_planned(self) -> bool {
        use Word::*;
        matches!(self, Parallel | Unsafe | Async | Wait) || matches!(self, Share | Foreign)
    }
}

spelled! {
    /// Listed longest first where one starts with another; the lexer relies on it.
    Symbol {
        SlashSlash "//", EqualEqual "==", NotEqual "!=", LessEqual "<=", GreaterEqual ">=",
        Plus "+", Minus "-", Star "*", Slash "/", Percent "%",
        Equal "=", Less "<", Greater ">",
        Open "(", Close ")", OpenList "[", CloseList "]",
        Comma ",", Colon ":", Dot ".",
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum TokenKind {
    Word(Word),
    Symbol(Symbol),
    /// A lowercase name.
    Name(String),
    /// An uppercase name.
    TypeName(String),
    /// A whole number, without its sign. Absurdly long ones are capped, and the
    /// checker rejects them as too large.
    Whole(i128),
    Decimal(f64),
    Text(Vec<Piece>),
    NewLine,
    /// The next line is one level deeper.
    Indent,
    /// The next line is one level shallower.
    Outdent,
    /// The rest of this line was rejected, and the error is already reported.
    Rejected,
    End,
}

/// A part of a text: letters, or a value inserted with `{}`.
#[derive(Clone, Debug, PartialEq)]
pub enum Piece {
    Letters(String),
    /// The tokens between the braces, closed by an `End`.
    Insert(Vec<Token>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
}
