//! The typed tree: names are resolved, every value has a type, and mixed math
//! has its conversions written out.

use crate::ast::{Compare, Math};
use crate::source::Span;
use crate::types::TypeId;

/// Something that holds a value while the program runs. No name can hide
/// another, so two names that are never alive together may share one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Local(pub u32);

pub struct LocalInfo {
    pub name: String,
    pub ty: TypeId,
}

/// One function, checked for one set of argument types.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Instance(pub u32);

pub struct Program {
    /// The statements at the top level.
    pub main: Body,
    /// By [`Instance`]. The first `called` are used by the program, and the
    /// rest were only checked.
    pub functions: Vec<Body>,
    pub called: usize,
}

pub struct Body {
    /// Where the function's name is written. Nothing for the top level.
    pub name: Option<Span>,
    pub name_text: String,
    pub parameters: Vec<Local>,
    pub result: TypeId,
    pub locals: Vec<LocalInfo>,
    pub block: Block,
}

/// Numbers that let later stages attach facts to blocks and to `break`,
/// `continue` and `return`. Each body counts its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BlockId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LeaveId(pub u32);

pub struct Block {
    pub id: BlockId,
    pub statements: Vec<Statement>,
}

pub struct Statement {
    pub kind: StatementKind,
    pub span: Span,
}

pub enum StatementKind {
    Store {
        local: Local,
        /// Whether this store creates the name.
        creates: bool,
        value: Expression,
    },
    Print(Vec<Piece>),
    If {
        branches: Vec<(Expression, Block)>,
        otherwise: Option<Block>,
        /// Names created in every branch, which live on in the block around it.
        keeps: Vec<Local>,
    },
    For {
        local: Local,
        from: Expression,
        to: Expression,
        body: Block,
    },
    While {
        condition: Expression,
        body: Block,
    },
    Break(LeaveId),
    Continue(LeaveId),
    Return(LeaveId, Option<Expression>),
    /// A call to a function that returns nothing.
    Call(Expression),
}

pub struct Expression {
    pub kind: ExpressionKind,
    pub ty: TypeId,
    pub span: Span,
}

pub enum ExpressionKind {
    Whole(i128),
    Decimal(f64),
    Bool(bool),
    Text(Vec<Piece>),
    Local(Local),
    ToDecimal(Box<Expression>),
    Negate(Box<Expression>),
    Not(Box<Expression>),
    /// Both sides have the type of the result.
    Math(Math, Box<Expression>, Box<Expression>),
    /// Both sides have the same type.
    Compare(Compare, Box<Expression>, Box<Expression>),
    And(Box<Expression>, Box<Expression>),
    Or(Box<Expression>, Box<Expression>),
    Copy(Box<Expression>),
    Call(Instance, Vec<Expression>),
    /// A value with an error in it. Later stages never see one.
    Unknown,
}

/// A part of a text: letters, or a value to insert.
pub enum Piece {
    Letters(String),
    Value(Expression),
    /// A number shown with this many decimals.
    Rounded(Expression, u8),
}

impl Body {
    pub fn local(&self, local: Local) -> &LocalInfo {
        &self.locals[local.0 as usize]
    }
}
