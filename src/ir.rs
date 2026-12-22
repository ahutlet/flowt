//! The optimizer IR: small steps in basic blocks, with every check and every
//! free written out. It knows nothing about the target machine.

use crate::ast::{Compare, Math};
use crate::source::Span;
use crate::types::TypeId;

pub struct Program {
    pub functions: Vec<Function>,
    /// Text known while compiling.
    pub letters: Vec<String>,
    /// Places where the program can stop with an error.
    pub stops: Vec<Stop>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Letters(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StopId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stop {
    pub reason: StopReason,
    pub span: Span,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StopReason {
    /// The answer doesn't fit in this type.
    Overflow(TypeId),
    /// The right side of `//` or `%` is zero.
    DivideByZero(Math),
}

pub struct Function {
    pub name: String,
    pub slots: Vec<TypeId>,
    /// How many values its instructions produce.
    pub values: u32,
    pub blocks: Vec<Block>,
}

/// A place in memory that holds one value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slot(pub u32);

/// The result of one instruction. It never changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Value(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlockId(pub u32);

pub struct Block {
    pub instructions: Vec<Instruction>,
    pub end: End,
}

pub enum End {
    Jump(BlockId),
    Branch {
        condition: Operand,
        yes: BlockId,
        no: BlockId,
    },
    Return,
}

/// A number or a `Bool`. Everything larger stays in its slot.
#[derive(Clone, Copy, Debug)]
pub enum Operand {
    Value(Value),
    Whole(i128),
    Decimal(f64),
    Bool(bool),
}

pub enum Instruction {
    Load {
        to: Value,
        from: Slot,
    },
    Store {
        to: Slot,
        value: Operand,
    },
    /// Whole-number math, which stops the program if it has no right answer.
    WholeMath {
        to: Value,
        math: Math,
        ty: TypeId,
        left: Operand,
        right: Operand,
        overflow: StopId,
        /// Only for `//` and `%`.
        zero: Option<StopId>,
    },
    DecimalMath {
        to: Value,
        math: Math,
        ty: TypeId,
        left: Operand,
        right: Operand,
    },
    /// Adds one to a whole number that is known to have room.
    CountUp {
        to: Value,
        ty: TypeId,
        from: Operand,
    },
    Negate {
        to: Value,
        ty: TypeId,
        from: Operand,
    },
    Not {
        to: Value,
        from: Operand,
    },
    ToDecimal {
        to: Value,
        ty: TypeId,
        from: Operand,
        from_ty: TypeId,
    },
    Compare {
        to: Value,
        compare: Compare,
        ty: TypeId,
        left: Operand,
        right: Operand,
    },
    /// Whether two texts have the same letters.
    TextEqual {
        to: Value,
        left: Slot,
        right: Slot,
    },
    /// Points a slot at letters built into the program.
    TextLetters {
        to: Slot,
        letters: Letters,
    },
    TextBuild {
        to: Slot,
        pieces: Vec<Piece>,
    },
    TextCopy {
        to: Slot,
        from: Slot,
    },
    /// Moves a value. The old slot no longer owns anything.
    Move {
        to: Slot,
        from: Slot,
    },
    Free {
        slot: Slot,
    },
    /// Writes one line of output.
    Print {
        pieces: Vec<Piece>,
    },
}

#[derive(Clone, Copy, Debug)]
pub enum Piece {
    Letters(Letters),
    Value(Operand, TypeId),
    Text(Slot),
}
