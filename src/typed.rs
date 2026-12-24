//! The typed tree: names are resolved, every value has a type, and mixed math
//! has its conversions written out.

use crate::ast::{BuiltIn, Compare, Math, Mode};
use crate::source::Span;
use crate::types::TypeId;

/// Something that holds a value while the program runs. No name can hide
/// another, so two names that are never alive together may share one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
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
    /// The types of the constants that are kept in a place of their own.
    pub constants: Vec<TypeId>,
    /// In a library for C programs, the functions that they can call.
    pub exports: Vec<Instance>,
}

pub struct Body {
    /// Where the function's name is written. Nothing for the top level.
    pub name: Option<Span>,
    pub name_text: String,
    pub parameters: Vec<Parameter>,
    /// Whether every parameter has a written type, so that the function is
    /// only ever checked for these types.
    pub types_written: bool,
    pub result: TypeId,
    /// Whether it can end with a reason in place of its result.
    pub can_fail: bool,
    pub locals: Vec<LocalInfo>,
    pub block: Block,
    /// The C function that is behind it. The block is empty.
    pub foreign: Option<Foreign>,
    /// What the names after `any` stand for, and whether it compares them. A C
    /// function has to be told.
    pub any: Vec<(TypeId, bool)>,
    /// The names of constants that it uses, and which ones they are.
    pub constants: Vec<(Local, u32)>,
}

pub enum Foreign {
    /// In the runtime of the library, which knows how Flowt keeps its values.
    Library(String),
    /// Any other one. It gets values the way C has them.
    Any(String),
}

#[derive(Clone, Copy)]
pub struct Parameter {
    pub local: Local,
    pub mode: Mode,
}

/// Numbers that let later stages attach facts to blocks, to stores, and to
/// `break`, `continue`, `return` and `fail`. Each body counts its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BlockId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LeaveId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct StoreId(pub u32);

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
        id: StoreId,
        local: Local,
        /// Whether this store creates the name.
        creates: bool,
        value: Expression,
    },
    /// Stores into a field, or an item of a list.
    StoreInto {
        id: StoreId,
        place: Expression,
        value: Expression,
    },
    /// Gives a key of a map this value, or takes the key out if there is none.
    StoreEntry {
        map: Expression,
        key: Expression,
        value: Expression,
    },
    /// Takes a value out of a set.
    RemoveValue {
        set: Expression,
        value: Expression,
    },
    /// Gives a constant its value, before anything else runs.
    SetConstant(u32, Expression),
    /// Puts a value at the end of a list, or in a set.
    Add {
        list: Expression,
        value: Expression,
    },
    Print(Vec<Piece>),
    If {
        branches: Vec<(Expression, Block)>,
        last_else: Option<Block>,
        /// Names created in every branch, which live on in the block around it.
        keeps: Vec<Local>,
    },
    /// A block that always runs, because it is the only one of a `match`.
    Block {
        /// The question that has only one answer.
        condition: Expression,
        body: Block,
        /// Names created in it, which live on in the block around it.
        keeps: Vec<Local>,
    },
    For {
        local: Local,
        from: Expression,
        to: Expression,
        body: Block,
        /// Whether the rounds run at the same time.
        is_parallel: bool,
    },
    ForEach {
        /// The position of the item, or the key of the value.
        at: Option<Local>,
        /// Each item in turn. It borrows from the list. A loop over the keys of
        /// a map has none.
        item: Option<Local>,
        /// A place for a new value that only the loop uses, such as the
        /// result of a call.
        holder: Option<(Local, Expression)>,
        /// A name, or part of one. It is a list or a text.
        list: Expression,
        body: Block,
        is_parallel: bool,
    },
    While {
        condition: Expression,
        body: Block,
    },
    Break(LeaveId),
    Continue(LeaveId),
    Return(LeaveId, Option<Expression>),
    /// Ends the function with this text as the reason.
    Fail(LeaveId, Expression),
    /// `fail` with a sentence of its own, where no function can pass it on. That
    /// sentence is for the person who runs the program.
    Finish(LeaveId, Expression),
    /// Ends a test with this text, because something in it isn't true.
    Untrue(LeaveId, Expression),
    /// A call to a function that returns nothing, with any `otherwise`.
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
    /// Any number as another type of number.
    Convert(Box<Expression>),
    Negate(Box<Expression>),
    Not(Box<Expression>),
    /// Both sides have the type of the result.
    Math(Math, Box<Expression>, Box<Expression>),
    /// Both sides have the same type.
    Compare(Compare, Box<Expression>, Box<Expression>),
    /// Whether the first one is an item of a list, or part of a text.
    IsIn(Box<Expression>, Box<Expression>),
    And(Box<Expression>, Box<Expression>),
    Or(Box<Expression>, Box<Expression>),
    Copy(Box<Expression>),
    /// `give temps`
    Give(Box<Expression>),
    BuiltIn(BuiltIn, Box<Expression>),
    /// Takes this item out of its list.
    Remove(Box<Expression>),
    Call(Instance, Vec<Argument>),
    /// A function, as a value.
    Function(Instance),
    /// Calls the function in a name.
    CallValue(Box<Expression>, Vec<Argument>),
    List(Vec<Expression>),
    /// Keys with their values. A key that comes again gets the last value.
    Map(Vec<(Expression, Expression)>),
    Set(Vec<Expression>),
    /// The number of each field with its value, in the order they are written.
    Thing(Vec<(u32, Expression)>),
    /// The same for a choice, with its shape.
    Shape(u32, Vec<(u32, Expression)>),
    /// Whether a choice has one of these shapes.
    IsShape(Box<Expression>, Vec<u32>),
    Field(Box<Expression>, u32),
    /// A list, and a position in it.
    Item(Box<Expression>, Box<Expression>),
    /// A map, and a key. The value may be missing.
    Entry(Box<Expression>, Box<Expression>),
    /// `nothing`, where a value may be missing.
    Nothing,
    /// A value that is there, where one may be missing.
    There(Box<Expression>),
    /// What is in a place that may have nothing, where it is known to be there.
    Inside(Box<Expression>),
    /// Whether a value that may be missing is there.
    IsThere(Box<Expression>),
    Otherwise(Box<Otherwise>),
    /// The reason of a failure, on its way out of the `otherwise` it ends with.
    HandOver(Local),
    /// Whether it is the turn of the test with this number.
    IsTest(u32),
    /// A value with an error in it. Later stages never see one.
    Unknown,
}

pub struct Otherwise {
    /// A value that may be missing, or a call that can fail.
    pub value: Expression,
    /// Where the reason goes, for a call that can fail.
    pub problem: Option<Local>,
    pub instead: Instead,
}

pub enum Instead {
    /// The block is only a place for facts about when this value is used.
    Value(BlockId, Expression),
    Block(Block),
}

/// A value in a call. To be changed, it has to be a name or part of one.
pub struct Argument {
    pub mode: Mode,
    pub value: Expression,
}

/// A part of a text: letters, or a value to insert.
pub enum Piece {
    Letters(String),
    Value(Expression),
    /// A number shown with this many decimals.
    Rounded(Expression, u8),
}

impl Piece {
    fn uses(&self, local: Local) -> bool {
        match self {
            Piece::Letters(_) => false,
            Piece::Value(value) | Piece::Rounded(value, _) => value.uses(local),
        }
    }
}

impl Expression {
    /// Whether this is the same name, number or part as another one. It only
    /// says yes if that is easy to see.
    fn is_same(&self, other: &Expression) -> bool {
        match (&self.kind, &other.kind) {
            (ExpressionKind::Whole(one), ExpressionKind::Whole(other)) => one == other,
            (ExpressionKind::Local(one), ExpressionKind::Local(other)) => one == other,
            (ExpressionKind::Field(one, field), ExpressionKind::Field(other, other_field)) => {
                field == other_field && one.is_same(other)
            }
            (ExpressionKind::Item(one, at), ExpressionKind::Item(other, other_at))
            | (ExpressionKind::Entry(one, at), ExpressionKind::Entry(other, other_at)) => {
                one.is_same(other) && at.is_same(other_at)
            }
            (ExpressionKind::Inside(one), ExpressionKind::Inside(other)) => one.is_same(other),
            _ => false,
        }
    }

    /// Whether working this out changes nothing and calls nothing.
    fn is_quiet(&self) -> bool {
        match &self.kind {
            ExpressionKind::Whole(_)
            | ExpressionKind::Decimal(_)
            | ExpressionKind::Bool(_)
            | ExpressionKind::Local(_) => true,
            ExpressionKind::Convert(inner)
            | ExpressionKind::Negate(inner)
            | ExpressionKind::Field(inner, _)
            | ExpressionKind::There(inner)
            | ExpressionKind::Inside(inner) => inner.is_quiet(),
            ExpressionKind::Math(_, left, right)
            | ExpressionKind::Item(left, right)
            | ExpressionKind::Entry(left, right) => left.is_quiet() && right.is_quiet(),
            ExpressionKind::Otherwise(otherwise) => {
                let instead = match &otherwise.instead {
                    Instead::Value(_, value) => value.is_quiet(),
                    Instead::Block(_) => false,
                };
                instead && otherwise.value.is_quiet()
            }
            _ => false,
        }
    }

    /// Where a value that will be stored in a map looks up what the map has
    /// there now, as in `counts[name] = (counts[name] otherwise 0) + 1`.
    pub fn looks_up(&self, map: &Expression, key: &Expression) -> Option<&Expression> {
        fn find<'a>(
            value: &'a Expression,
            map: &Expression,
            key: &Expression,
        ) -> Option<&'a Expression> {
            match &value.kind {
                ExpressionKind::Entry(other, other_key)
                    if other.is_same(map) && other_key.is_same(key) =>
                {
                    Some(value)
                }
                ExpressionKind::Convert(inner)
                | ExpressionKind::Negate(inner)
                | ExpressionKind::There(inner)
                | ExpressionKind::Inside(inner) => find(inner, map, key),
                ExpressionKind::Math(_, left, right) => {
                    find(left, map, key).or_else(|| find(right, map, key))
                }
                ExpressionKind::Otherwise(otherwise) => find(&otherwise.value, map, key),
                _ => None,
            }
        }
        self.is_quiet().then(|| find(self, map, key)).flatten()
    }

    /// Whether working this out can use what is in a name.
    fn uses(&self, local: Local) -> bool {
        use ExpressionKind::*;
        let any = |parts: &[Piece]| parts.iter().any(|piece| piece.uses(local));
        match &self.kind {
            Local(other) | HandOver(other) => *other == local,
            Whole(_) | Decimal(_) | Bool(_) | Function(_) | IsTest(_) | Nothing | Unknown => false,
            Text(pieces) => any(pieces),
            Convert(inner)
            | Negate(inner)
            | Not(inner)
            | Copy(inner)
            | Give(inner)
            | BuiltIn(_, inner)
            | Remove(inner)
            | Field(inner, _)
            | There(inner)
            | Inside(inner)
            | IsThere(inner)
            | IsShape(inner, _) => inner.uses(local),
            Math(_, left, right)
            | Compare(_, left, right)
            | IsIn(left, right)
            | And(left, right)
            | Or(left, right)
            | Item(left, right)
            | Entry(left, right) => left.uses(local) || right.uses(local),
            List(items) | Set(items) => items.iter().any(|item| item.uses(local)),
            Map(entries) => {
                (entries.iter()).any(|(key, value)| key.uses(local) || value.uses(local))
            }
            Thing(fields) | Shape(_, fields) => fields.iter().any(|(_, value)| value.uses(local)),
            Call(_, arguments) => arguments.iter().any(|argument| argument.value.uses(local)),
            CallValue(function, arguments) => {
                let mut values = arguments.iter().map(|argument| &argument.value);
                function.uses(local) || values.any(|value| value.uses(local))
            }
            Otherwise(otherwise) => {
                otherwise.value.uses(local)
                    || match &otherwise.instead {
                        Instead::Value(_, value) => value.uses(local),
                        Instead::Block(_) => true,
                    }
            }
        }
    }

    /// What is added, if this is the text in a name with more after it.
    pub fn added_to(&self, local: Local) -> Option<&[Piece]> {
        let ExpressionKind::Text(pieces) = &self.kind else {
            return None;
        };
        let (Piece::Value(first), added) = pieces.split_first()? else {
            return None;
        };
        let is_same = matches!(first.kind, ExpressionKind::Local(other) if other == local);
        let uses_it = added.iter().any(|piece| piece.uses(local));
        (is_same && !uses_it).then_some(added)
    }

    /// Whether it is an existing value, or part of one, and not a new one.
    /// The value itself, if this only says that it is there.
    pub fn bare(&self) -> &Expression {
        match &self.kind {
            ExpressionKind::There(inner) => inner.bare(),
            _ => self,
        }
    }

    pub fn is_place(&self) -> bool {
        matches!(
            self.kind,
            ExpressionKind::Local(_)
                | ExpressionKind::Field(..)
                | ExpressionKind::Item(..)
                | ExpressionKind::Entry(..)
                | ExpressionKind::Inside(_)
        )
    }
}

impl Body {
    pub fn local(&self, local: Local) -> &LocalInfo {
        &self.locals[local.0 as usize]
    }
}
