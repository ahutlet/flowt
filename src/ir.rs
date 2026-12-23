//! The optimizer IR: small steps in basic blocks, with every check and every
//! free written out. It knows nothing about the target machine.

use crate::ast::{BuiltIn, Compare, Math, Mode};
use crate::source::Span;
use crate::types::TypeId;

/// The runtime stops before a list gets more items than this. No machine has
/// the memory for it, and math with positions stays far from overflowing.
pub const MOST_ITEMS: i128 = 1 << 60;

pub struct Program {
    /// The first one is the top level, where the program starts.
    pub functions: Vec<Function>,
    /// Text known while compiling.
    pub letters: Vec<String>,
    /// Places where the program can stop with an error.
    pub stops: Vec<Stop>,
    /// The types of the constants that have a place of their own.
    pub constants: Vec<TypeId>,
    /// In a library for C programs, the functions that they can call.
    pub exports: Vec<FunctionId>,
    /// Whether it gives functions to C, which can call them on any thread.
    pub gives_functions: bool,
}

impl Program {
    pub fn instructions(&self) -> impl Iterator<Item = &Instruction> {
        let blocks = self.functions.iter().flat_map(|function| &function.blocks);
        blocks.flat_map(|block| &block.instructions)
    }

    /// Whether it answers visitors of a web site, and goes on when an answer
    /// stops.
    pub fn is_guarded(&self) -> bool {
        self.instructions().any(|instruction| {
            matches!(instruction, Instruction::CallForeign { function, .. } if function.starts_with("flowt_net_guarded"))
        })
    }

    /// Whether it has a parallel loop, and so more than one thread.
    pub fn is_parallel(&self) -> bool {
        let mut instructions = self.instructions();
        instructions.any(|instruction| matches!(instruction, Instruction::Parallel { .. }))
    }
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
    /// Functions kept calling each other until the stack was nearly full.
    NoRoom,
    /// The list has no item at this position.
    NotInList,
    /// The number doesn't fit in this type.
    DoesNotFit(TypeId),
    /// The list is empty, and this needs an item.
    EmptyList(BuiltIn),
    /// The program itself says `fail`, with a reason.
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FunctionId(pub u32);

pub struct Function {
    pub name: String,
    /// The slots its arguments go into.
    pub parameters: Vec<(Slot, Mode)>,
    /// The type of the value it returns. For a function that can fail that is
    /// whether it failed.
    pub result: TypeId,
    /// Where the caller wants what isn't returned as a value: a result that is
    /// too large for one, or any result of a function that can fail, and then
    /// the reason. Only the one that goes with how it ended has something.
    pub result_slots: Vec<Slot>,
    pub slots: Vec<SlotInfo>,
    /// How many values its instructions produce.
    pub values: u32,
    pub blocks: Vec<Block>,
    /// Set for a function in every cycle of calls. It checks how much room is
    /// left before a call that goes on with the cycle, so endless recursion
    /// stops with an error.
    pub checks_room: Option<StopId>,
    /// Functions have the same number if each of them can lead to the others.
    pub cycle: u32,
}

#[derive(Clone, Copy)]
pub struct SlotInfo {
    pub ty: TypeId,
    /// The slot is a place inside something else: the caller's value, or part
    /// of a list or thing. A view is set once, by the instruction that finds
    /// the place.
    pub is_view: bool,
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
    /// Results that aren't values are in the function's `result_slots`.
    Return(Option<Operand>),
    /// Never runs.
    Unreachable,
}

/// A number, a `Bool`, a function or a handle. Everything larger stays in its
/// slot.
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
        /// Missing when the answer is known to fit.
        overflow: Option<StopId>,
        /// Only for `//` and `%`, and missing when the right side is known not
        /// to be zero.
        zero: Option<StopId>,
        /// Neither side can be below zero.
        never_negative: bool,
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
    /// Any number as another type of number.
    Convert {
        to: Value,
        ty: TypeId,
        from: Operand,
        from_ty: TypeId,
        /// Missing when the number is known to fit.
        too_large: Option<StopId>,
    },
    Root {
        to: Value,
        ty: TypeId,
        from: Operand,
    },
    Compare {
        to: Value,
        compare: Compare,
        ty: TypeId,
        left: Operand,
        right: Operand,
    },
    StopIf {
        condition: Operand,
        stop: StopId,
    },
    /// Stops the program with the text in this slot as the reason.
    StopWith {
        stop: StopId,
        reason: Slot,
    },
    /// Whether a value that may be missing is there.
    IsThere {
        to: Value,
        maybe: Slot,
    },
    /// Says whether a value that may be missing is there. The value itself goes
    /// `Inside`.
    SetThere {
        maybe: Slot,
        there: bool,
    },
    /// Finds the value in one that may be missing.
    Inside {
        to: Slot,
        maybe: Slot,
    },
    /// Whether a choice has one of these shapes.
    IsShape {
        to: Value,
        choice: Slot,
        shapes: Vec<u32>,
    },
    /// Makes a map or a set without anything in it.
    MapMake {
        to: Slot,
    },
    /// Finds the value with this key in a map. If there is none, it finds a
    /// place that has nothing.
    Entry {
        to: Slot,
        map: Slot,
        key: Slot,
    },
    /// Moves a value into a map, which makes a copy of the key if it is new. If
    /// the value isn't there, this takes out the key.
    MapStore {
        map: Slot,
        key: Slot,
        value: Slot,
    },
    /// Moves a value into a set.
    SetAdd {
        set: Slot,
        item: Slot,
    },
    /// Takes a value out of a set.
    SetRemove {
        set: Slot,
        item: Slot,
    },
    /// Finds the next key at or after the position in `at`, and what goes with
    /// it. Moves `at` on.
    NextEntry {
        /// Whether there was one.
        to: Value,
        map: Slot,
        at: Slot,
        key: Slot,
        value: Option<Slot>,
    },
    /// Gives a choice its shape. The fields are built after that.
    SetShape {
        choice: Slot,
        shape: u32,
    },
    /// Finds the place of a constant.
    Constant {
        to: Slot,
        constant: u32,
    },
    /// Whether two values that are made of parts have the same parts.
    Equal {
        to: Value,
        left: Slot,
        right: Slot,
    },
    /// Whether a list has an item that is equal to this value, or a text has
    /// this text in it.
    IsIn {
        to: Value,
        wanted: Slot,
        within: Slot,
    },
    /// Finds the letter that starts at the position in `at`, and moves `at` to
    /// the next one. The letter still belongs to the text.
    NextLetter {
        /// Whether there was one.
        to: Value,
        text: Slot,
        at: Slot,
        letter: Slot,
    },
    /// Calls a function that is written in C.
    CallForeign {
        to: Option<(Value, TypeId)>,
        into: Vec<Slot>,
        function: String,
        arguments: Vec<Argument>,
    },
    /// Calls any other function in C, with values the way C has them.
    CallC {
        to: Option<(Value, TypeId)>,
        /// Where a result goes that isn't one value.
        into: Option<Slot>,
        function: String,
        arguments: Vec<Argument>,
    },
    /// Which of two texts comes first: below zero for the left one, above zero
    /// for the right one, and zero if they are the same.
    Order {
        to: Value,
        left: Slot,
        right: Slot,
    },
    Call {
        /// Where a result that is a value goes.
        to: Option<Value>,
        /// Where the function's `result_slots` are.
        into: Vec<Slot>,
        function: FunctionId,
        arguments: Vec<Argument>,
    },
    /// Makes a value of this type from a function of the program.
    FunctionValue {
        to: Value,
        function: FunctionId,
        ty: TypeId,
    },
    /// Calls the function in a value. The rest is as for `Call`.
    CallValue {
        to: Option<Value>,
        into: Vec<Slot>,
        function: Operand,
        /// The type of the function.
        ty: TypeId,
        /// The type of the value that goes `to`.
        result: TypeId,
        arguments: Vec<Argument>,
    },
    /// Calls a function for each round of a parallel loop, on several threads.
    /// After the `arguments` it gets the places of new lists, one for each of
    /// `added`, and then the number of its round. What it puts in those lists
    /// goes to the end of the ones in `added`, in the order of the rounds.
    Parallel {
        /// For names in the code that this becomes. No other one has it here.
        number: u32,
        function: FunctionId,
        first: Operand,
        last: Operand,
        /// The type of the numbers of the rounds.
        ty: TypeId,
        arguments: Vec<Argument>,
        added: Vec<Slot>,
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
    /// Adds to the end of a text. None of the pieces is part of it.
    TextAdd {
        to: Slot,
        pieces: Vec<Piece>,
    },
    /// Finds a field of a thing.
    Field {
        to: Slot,
        thing: Slot,
        field: u32,
    },
    /// Finds an item of a list.
    Item {
        to: Slot,
        list: Slot,
        position: Operand,
        position_ty: TypeId,
        /// Missing when the position is known to be in the list.
        outside: Option<StopId>,
    },
    /// Makes a list with this many items, which are then built in their places.
    ListMake {
        to: Slot,
        count: usize,
    },
    ListCount {
        to: Value,
        list: Slot,
    },
    /// Makes a list one item longer, and finds the place of the new item.
    ListAdd {
        to: Slot,
        list: Slot,
    },
    /// Closes the gap that an item leaves when it moves out of its list.
    ListClose {
        list: Slot,
        item: Slot,
    },
    /// Copies a value and everything in it.
    Copy {
        to: Slot,
        from: Slot,
    },
    /// Moves a value. The old slot no longer owns anything.
    Move {
        to: Slot,
        from: Slot,
    },
    /// Frees everything a value holds.
    Free {
        slot: Slot,
    },
    /// Writes one line of output.
    Print {
        pieces: Vec<Piece>,
    },
}

#[derive(Clone, Copy, Debug)]
pub enum Argument {
    Value(Operand, TypeId),
    /// Where the value is. What the function does with it is in its
    /// parameters.
    Place(Slot),
    /// How large a value of this type is, and how to compare two of them if
    /// that is needed. Only for functions in C.
    Type {
        ty: TypeId,
        compares: bool,
    },
}

#[derive(Clone, Copy, Debug)]
pub enum Piece {
    Letters(Letters),
    Value(Operand, TypeId),
    /// A decimal number shown with this many decimals.
    Rounded(Operand, TypeId, u8),
    Text(Slot),
    /// A list or a thing, shown the way it is written in code.
    Parts(Slot),
}
