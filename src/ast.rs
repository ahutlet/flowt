//! The syntax tree: what was written, before names and types mean anything.

use crate::headers::{Function, FunctionId};
use crate::source::Span;
use crate::token::Word;

pub struct Program {
    pub functions: Vec<(FunctionId, Block)>,
    pub constants: Vec<Constant>,
    /// The usual values of fields, each with the name of its field.
    pub usual: Vec<(Span, Expression)>,
    /// The statements at the top level.
    pub block: Block,
    /// Each one is a `Test`.
    pub tests: Block,
}

/// `constant tax = 0.13`
pub struct Constant {
    pub is_public: bool,
    pub name: Name,
    pub written_type: Option<TypeName>,
    pub value: Expression,
}

pub struct Block {
    pub statements: Vec<Statement>,
}

pub struct Statement {
    pub kind: StatementKind,
    pub span: Span,
}

pub enum StatementKind {
    Store {
        name: Name,
        written_type: Option<TypeName>,
        value: Expression,
    },
    /// `reading.temp = 22.0` or `temps[0] = 22.0`
    StoreInto {
        place: Expression,
        value: Expression,
    },
    Print(Expression),
    If {
        branches: Vec<Branch>,
        last_else: Option<Else>,
    },
    Match {
        value: Expression,
        arms: Vec<Arm>,
        last_else: Option<Else>,
    },
    For {
        name: Name,
        from: Expression,
        to: Expression,
        body: Block,
        /// Whether it says `parallel` before it.
        is_parallel: bool,
    },
    /// `for temp in temps`, or `for i, temp in temps`
    ForEach {
        /// The position or the key, if there are two names.
        at: Option<Name>,
        name: Name,
        list: Expression,
        body: Block,
        is_parallel: bool,
    },
    While {
        condition: Expression,
        body: Block,
    },
    Break,
    Continue,
    Return(Option<Expression>),
    /// `fail "reason"`, or `fail` alone for the reason there already is.
    Fail(Option<Expression>),
    /// A function call on its own line, with any `otherwise` after it.
    Call(Expression),
    /// `test "name"`, with a number among all tests of the program.
    Test {
        number: u32,
        name: String,
        body: Block,
    },
    /// `check value`, in a test.
    Check(Expression),
    /// `check call fails`, or `check call fails with "reason"`.
    CheckFails {
        call: Expression,
        reason: Option<Expression>,
    },
    /// The whole body of a function that is written in C.
    Foreign(String),
}

pub struct Branch {
    /// The `if` or `else`, to point at the branch.
    pub start: Span,
    pub condition: Expression,
    pub body: Block,
}

/// `Cash or Card` in a `match`, and what to do for them.
pub struct Arm {
    /// From the first to the last of the shapes.
    pub start: Span,
    pub shapes: Vec<Name>,
    pub body: Block,
}

pub struct Else {
    pub start: Span,
    pub body: Block,
}

pub struct Name {
    pub text: String,
    pub span: Span,
}

pub struct TypeName {
    pub kind: TypeNameKind,
    pub span: Span,
}

pub enum TypeNameKind {
    Named(String),
    /// `any Item`, which gives a type a name.
    Any(String),
    /// `List of _`
    List(Box<TypeName>),
    /// `Stack of _`, or `Pair of _ with _`
    Made(String, Vec<(Word, TypeName)>),
    /// `_ or nothing`
    Maybe(Box<TypeName>),
    /// `function of _ returns _`
    Function(Box<FunctionTypeName>),
}

pub struct FunctionTypeName {
    pub parameters: Vec<(Word, Mode, TypeName)>,
    pub result: Option<TypeName>,
    pub can_fail: bool,
}

pub struct Expression {
    pub kind: ExpressionKind,
    /// Includes any parentheses around it.
    pub span: Span,
}

pub enum ExpressionKind {
    /// A minus sign written directly before the digits is part of the number.
    Whole(i128),
    Decimal(f64),
    Bool(bool),
    Text(Vec<TextPiece>),
    Nothing,
    Name(String),
    /// The reason of a failure.
    Problem,
    Negate(Box<Expression>),
    Not(Box<Expression>),
    Binary {
        operator: Operator,
        left: Box<Expression>,
        right: Box<Expression>,
    },
    Call {
        function: Function,
        arguments: Vec<Expression>,
    },
    /// A call to the function in a name.
    CallValue {
        name: Name,
        modes: Vec<Mode>,
        arguments: Vec<Expression>,
    },
    /// `give temps`
    Give(Box<Expression>),
    /// `Float of n`
    Convert {
        to: Name,
        value: Box<Expression>,
    },
    /// `[1, 2, 3]`
    List(Vec<Expression>),
    /// `["eggs": 3, "hay": 7]`
    Map {
        keys: Vec<Expression>,
        values: Vec<Expression>,
    },
    /// `Reading(temp: 21.5, time: 0)`
    Thing {
        name: Name,
        fields: Vec<(Name, Expression)>,
    },
    /// `Unpaid`, a shape of a choice by its name alone.
    Shape(Name),
    /// `reading.temp`
    Field(Box<Expression>, Name),
    /// `temps[0]`
    Item(Box<Expression>, Box<Expression>),
    /// `place of "hen" in animals otherwise 0`
    Otherwise(Box<Otherwise>),
}

pub struct Otherwise {
    pub value: Expression,
    /// The word itself.
    pub word: Span,
    pub instead: Instead,
}

/// What happens when the value before `otherwise` isn't there.
pub enum Instead {
    Value(Expression),
    /// Lines that run then. One action on the same line is a block too.
    Block(Block),
}

/// What a function does with a value it is called with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mode {
    /// It only looks at the value. This is the usual one, and has no word.
    Look,
    /// `changing`: it can change the caller's value.
    Change,
    /// `take`: the value is its own from now on.
    Take,
}

/// Built-in functions that give a number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuiltIn {
    Count,
    Sum,
    Average,
    Smallest,
    Largest,
    Root,
}

impl BuiltIn {
    pub const ALL: [BuiltIn; 6] = [
        BuiltIn::Count,
        BuiltIn::Sum,
        BuiltIn::Average,
        BuiltIn::Smallest,
        BuiltIn::Largest,
        BuiltIn::Root,
    ];

    pub fn name(self) -> &'static str {
        match self {
            BuiltIn::Count => "count",
            BuiltIn::Sum => "sum",
            BuiltIn::Average => "average",
            BuiltIn::Smallest => "smallest",
            BuiltIn::Largest => "largest",
            BuiltIn::Root => "root",
        }
    }
}

pub enum TextPiece {
    Letters(String),
    Insert(Expression),
    /// `{value with 2 decimals}`
    Rounded(Expression, u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operator {
    Math(Math),
    Compare(Compare),
    IsIn,
    IsNotIn,
    And,
    Or,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Math {
    Add,
    Subtract,
    Multiply,
    /// `/`, always a `Float`.
    Divide,
    /// `//`, whole numbers only.
    WholeDivide,
    /// `%`, whole numbers only.
    Remainder,
}

impl Math {
    pub fn symbol(self) -> &'static str {
        match self {
            Math::Add => "+",
            Math::Subtract => "-",
            Math::Multiply => "*",
            Math::Divide => "/",
            Math::WholeDivide => "//",
            Math::Remainder => "%",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Compare {
    Is,
    IsNot,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
}

impl Compare {
    pub fn symbol(self) -> &'static str {
        match self {
            Compare::Is => "is",
            Compare::IsNot => "is not",
            Compare::Less => "<",
            Compare::LessEqual => "<=",
            Compare::Greater => ">",
            Compare::GreaterEqual => ">=",
        }
    }
}
