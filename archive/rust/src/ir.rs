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
    /// The program itself says why, in a sentence for the person who runs it.
    Finished,
    /// Something in a test isn't true.
    Untrue,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FunctionId(pub u32);

#[derive(Clone)]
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

#[derive(Clone)]
pub struct Block {
    pub instructions: Vec<Instruction>,
    pub end: End,
}

#[derive(Clone)]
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

#[derive(Clone)]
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
    /// Whether a whole number is no further from zero than `SMALL`. What comes
    /// after a yes needs fewer checks.
    IsSmall {
        to: Value,
        ty: TypeId,
        number: Operand,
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
    /// Finds a value that is in memory of its own. A new one gets that memory
    /// first.
    Apart {
        to: Slot,
        from: Slot,
        is_new: bool,
    },
    /// Frees only that memory, because the value itself is gone.
    FreeApart {
        slot: Slot,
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
    /// Makes a list of values that are all known already.
    ListKnown {
        to: Slot,
        items: Vec<Known>,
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

/// Numbers up to this are small. Two sums of two of them can still be
/// multiplied.
pub const SMALL: i128 = 1 << 30;

/// Something that an instruction names.
pub enum Name<'a> {
    /// The value that it makes.
    Made(&'a mut Value),
    /// The view that it sets.
    Found(&'a mut Slot),
    Used(&'a mut Operand),
    /// A slot that it reads or writes, or both.
    Place(&'a mut Slot),
    Stop(&'a mut StopId),
}

impl Instruction {
    /// Goes through everything that it names, apart from functions, types and
    /// letters.
    pub fn names(&mut self, act: &mut dyn FnMut(Name)) {
        fn all(arguments: &mut [Argument], act: &mut dyn FnMut(Name)) {
            for argument in arguments {
                match argument {
                    Argument::Value(value, _) => act(Name::Used(value)),
                    Argument::Place(slot) => act(Name::Place(slot)),
                    Argument::Type { .. } => {}
                }
            }
        }
        fn each(pieces: &mut [Piece], act: &mut dyn FnMut(Name)) {
            for piece in pieces {
                match piece {
                    Piece::Value(value, _) | Piece::Rounded(value, ..) => act(Name::Used(value)),
                    Piece::Text(slot) | Piece::Parts(slot) => act(Name::Place(slot)),
                    Piece::Letters(_) => {}
                }
            }
        }
        match self {
            Instruction::Load { to, from } => {
                act(Name::Place(from));
                act(Name::Made(to));
            }
            Instruction::Store { to, value } => {
                act(Name::Used(value));
                act(Name::Place(to));
            }
            Instruction::WholeMath {
                to,
                left,
                right,
                overflow,
                zero,
                ..
            } => {
                act(Name::Used(left));
                act(Name::Used(right));
                overflow.iter_mut().for_each(|stop| act(Name::Stop(stop)));
                zero.iter_mut().for_each(|stop| act(Name::Stop(stop)));
                act(Name::Made(to));
            }
            Instruction::DecimalMath {
                to, left, right, ..
            }
            | Instruction::Compare {
                to, left, right, ..
            } => {
                act(Name::Used(left));
                act(Name::Used(right));
                act(Name::Made(to));
            }
            Instruction::CountUp { to, from, .. }
            | Instruction::Negate { to, from, .. }
            | Instruction::Not { to, from }
            | Instruction::Root { to, from, .. }
            | Instruction::IsSmall {
                to, number: from, ..
            } => {
                act(Name::Used(from));
                act(Name::Made(to));
            }
            Instruction::Convert {
                to,
                from,
                too_large,
                ..
            } => {
                act(Name::Used(from));
                too_large.iter_mut().for_each(|stop| act(Name::Stop(stop)));
                act(Name::Made(to));
            }
            Instruction::StopIf { condition, stop } => {
                act(Name::Used(condition));
                act(Name::Stop(stop));
            }
            Instruction::StopWith { stop, reason } => {
                act(Name::Place(reason));
                act(Name::Stop(stop));
            }
            Instruction::IsThere { to, maybe } => {
                act(Name::Place(maybe));
                act(Name::Made(to));
            }
            Instruction::IsShape { to, choice, .. } => {
                act(Name::Place(choice));
                act(Name::Made(to));
            }
            Instruction::SetThere { maybe: slot, .. }
            | Instruction::SetShape { choice: slot, .. }
            | Instruction::MapMake { to: slot }
            | Instruction::TextLetters { to: slot, .. }
            | Instruction::ListMake { to: slot, .. }
            | Instruction::ListKnown { to: slot, .. }
            | Instruction::Free { slot }
            | Instruction::FreeApart { slot } => act(Name::Place(slot)),
            Instruction::Inside { to, maybe: from }
            | Instruction::Apart { to, from, .. }
            | Instruction::Field {
                to, thing: from, ..
            } => {
                act(Name::Place(from));
                act(Name::Found(to));
            }
            Instruction::Entry { to, map, key } => {
                act(Name::Place(map));
                act(Name::Place(key));
                act(Name::Found(to));
            }
            Instruction::MapStore { map, key, value } => {
                act(Name::Place(map));
                act(Name::Place(key));
                act(Name::Place(value));
            }
            Instruction::SetAdd {
                set: one,
                item: other,
            }
            | Instruction::SetRemove {
                set: one,
                item: other,
            }
            | Instruction::ListClose {
                list: one,
                item: other,
            }
            | Instruction::Copy {
                to: one,
                from: other,
            }
            | Instruction::Move {
                to: one,
                from: other,
            } => {
                act(Name::Place(one));
                act(Name::Place(other));
            }
            Instruction::NextEntry {
                to,
                map,
                at,
                key,
                value,
            } => {
                act(Name::Place(map));
                act(Name::Place(at));
                act(Name::Made(to));
                act(Name::Found(key));
                value.iter_mut().for_each(|value| act(Name::Found(value)));
            }
            Instruction::Constant { to, .. } => act(Name::Found(to)),
            Instruction::Equal { to, left, right } | Instruction::Order { to, left, right } => {
                act(Name::Place(left));
                act(Name::Place(right));
                act(Name::Made(to));
            }
            Instruction::IsIn { to, wanted, within } => {
                act(Name::Place(wanted));
                act(Name::Place(within));
                act(Name::Made(to));
            }
            Instruction::NextLetter {
                to,
                text,
                at,
                letter,
            } => {
                act(Name::Place(text));
                act(Name::Place(at));
                act(Name::Place(letter));
                act(Name::Made(to));
            }
            Instruction::CallForeign {
                to,
                into,
                arguments,
                ..
            } => {
                all(arguments, act);
                into.iter_mut().for_each(|slot| act(Name::Place(slot)));
                to.iter_mut().for_each(|(to, _)| act(Name::Made(to)));
            }
            Instruction::CallC {
                to,
                into,
                arguments,
                ..
            } => {
                all(arguments, act);
                into.iter_mut().for_each(|slot| act(Name::Place(slot)));
                to.iter_mut().for_each(|(to, _)| act(Name::Made(to)));
            }
            Instruction::Call {
                to,
                into,
                arguments,
                ..
            } => {
                all(arguments, act);
                into.iter_mut().for_each(|slot| act(Name::Place(slot)));
                to.iter_mut().for_each(|to| act(Name::Made(to)));
            }
            Instruction::CallValue {
                to,
                into,
                function,
                arguments,
                ..
            } => {
                act(Name::Used(function));
                all(arguments, act);
                into.iter_mut().for_each(|slot| act(Name::Place(slot)));
                to.iter_mut().for_each(|to| act(Name::Made(to)));
            }
            Instruction::FunctionValue { to, .. } => act(Name::Made(to)),
            Instruction::Parallel {
                first,
                last,
                arguments,
                added,
                ..
            } => {
                act(Name::Used(first));
                act(Name::Used(last));
                all(arguments, act);
                added.iter_mut().for_each(|slot| act(Name::Place(slot)));
            }
            Instruction::TextBuild { to, pieces } | Instruction::TextAdd { to, pieces } => {
                each(pieces, act);
                act(Name::Place(to));
            }
            Instruction::Item {
                to,
                list,
                position,
                outside,
                ..
            } => {
                act(Name::Place(list));
                act(Name::Used(position));
                outside.iter_mut().for_each(|stop| act(Name::Stop(stop)));
                act(Name::Found(to));
            }
            Instruction::ListCount { to, list } => {
                act(Name::Place(list));
                act(Name::Made(to));
            }
            Instruction::ListAdd { to, list } => {
                act(Name::Place(list));
                act(Name::Found(to));
            }
            Instruction::Print { pieces } => each(pieces, act),
        }
    }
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

/// An item of a list that is written out.
#[derive(Clone, Copy, Debug)]
pub enum Known {
    Value(Operand),
    Letters(Letters),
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
