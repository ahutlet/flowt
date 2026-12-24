//! Works out how low and how high each whole number of a program can be, and
//! removes the checks that can't fail (SPEC.md section 6).
//!
//! It follows the whole program: through calls, around loops, and into the
//! sides of an `if`, where the condition says more about a number. First the
//! ranges only grow, until nothing changes. Around a loop they would grow one
//! step at a time, so there they jump to the limit of the type. After that, a
//! few more passes make them as small as the program shows they are.

use std::collections::HashMap;

use crate::ast::{Compare, Math};
use crate::ir::*;
use crate::types::{TypeId, Types};

/// A program that takes more rounds than this keeps all its checks. The
/// deepest calls and loops need a few.
const MOST_ROUNDS: usize = 200;
/// Arguments and results can grow step by step until a function has been
/// visited this many times.
const PATIENT_VISITS: usize = 4;
/// How often ranges are made smaller again. Each pass carries what is known
/// one call or one loop further.
const PASSES: usize = 8;
/// In a function with more places than this to remember, numbers are only
/// followed within a block.
const MOST_PLACES: usize = 1 << 19;

/// Every number from `low` to `high`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Range {
    low: i128,
    high: i128,
}

/// For what isn't a whole number.
const ANYTHING: Range = Range {
    low: i128::MIN,
    high: i128::MAX,
};

impl Range {
    fn new((low, high): (i128, i128)) -> Range {
        Range { low, high }
    }

    fn of(types: &Types, ty: TypeId) -> Range {
        types.range(ty).map_or(ANYTHING, Range::new)
    }

    fn one(number: i128) -> Range {
        Range::new((number, number))
    }

    fn contains(self, number: i128) -> bool {
        (self.low..=self.high).contains(&number)
    }

    fn is_in(self, other: Range) -> bool {
        other.low <= self.low && self.high <= other.high
    }

    /// The numbers in both, if there are any.
    fn and(self, other: Range) -> Option<Range> {
        let (low, high) = (self.low.max(other.low), self.high.min(other.high));
        (low <= high).then_some(Range { low, high })
    }

    fn or(self, other: Range) -> Range {
        Range {
            low: self.low.min(other.low),
            high: self.high.max(other.high),
        }
    }

    /// The smallest range with all of these numbers.
    fn around(numbers: &[i128]) -> Option<Range> {
        let low = numbers.iter().min()?;
        let high = numbers.iter().max()?;
        Some(Range::new((*low, *high)))
    }

    /// Every answer this math can have, also the ones that don't fit in the
    /// type. Nothing if it always divides by zero.
    fn math(math: Math, left: Range, right: Range) -> Option<Range> {
        match math {
            Math::Add => Some(Range {
                low: left.low.saturating_add(right.low),
                high: left.high.saturating_add(right.high),
            }),
            Math::Subtract => Some(Range {
                low: left.low.saturating_sub(right.high),
                high: left.high.saturating_sub(right.low),
            }),
            Math::Multiply => Range::around(&[
                left.low.saturating_mul(right.low),
                left.low.saturating_mul(right.high),
                left.high.saturating_mul(right.low),
                left.high.saturating_mul(right.high),
            ]),
            Math::WholeDivide => {
                let sides = [
                    right.and(Range::new((i128::MIN, -1))),
                    right.and(Range::new((1, i128::MAX))),
                ];
                let mut answers = Vec::new();
                for by in sides.into_iter().flatten() {
                    for number in [left.low, left.high] {
                        answers.push(number.saturating_div(by.low));
                        answers.push(number.saturating_div(by.high));
                    }
                }
                Range::around(&answers)
            }
            Math::Remainder => {
                // It has the sign of the left side, and is closer to zero than
                // both sides are.
                let by = right.low.saturating_abs().max(right.high.saturating_abs());
                (by != 0).then(|| Range {
                    low: left.low.max(1 - by).min(0),
                    high: left.high.min(by - 1).max(0),
                })
            }
            Math::Divide => Some(ANYTHING),
        }
    }
}

/// What a comparison found out about its two sides. Nothing if it can't be so.
fn compared(compare: Compare, left: Range, right: Range) -> Option<(Range, Range)> {
    let below = |high: i128| Range::new((i128::MIN, high));
    let above = |low: i128| Range::new((low, i128::MAX));
    Some(match compare {
        Compare::Is => {
            let both = left.and(right)?;
            (both, both)
        }
        Compare::IsNot => (without(left, right)?, without(right, left)?),
        Compare::Less => (
            left.and(below(right.high.saturating_sub(1)))?,
            right.and(above(left.low.saturating_add(1)))?,
        ),
        Compare::LessEqual => (left.and(below(right.high))?, right.and(above(left.low))?),
        Compare::Greater | Compare::GreaterEqual => {
            let turned = match compare {
                Compare::Greater => Compare::Less,
                _ => Compare::LessEqual,
            };
            let (right, left) = compared(turned, right, left)?;
            (left, right)
        }
    })
}

/// The range when it isn't this one number. A number in the middle makes no
/// difference.
fn without(range: Range, other: Range) -> Option<Range> {
    if other.low != other.high {
        return Some(range);
    }
    let low = range.low + i128::from(range.low == other.low);
    let high = range.high - i128::from(range.high == other.low);
    (low <= high).then_some(Range { low, high })
}

fn opposite(compare: Compare) -> Compare {
    match compare {
        Compare::Is => Compare::IsNot,
        Compare::IsNot => Compare::Is,
        Compare::Less => Compare::GreaterEqual,
        Compare::GreaterEqual => Compare::Less,
        Compare::Greater => Compare::LessEqual,
        Compare::LessEqual => Compare::Greater,
    }
}

/// Removes every check that can't fail.
pub fn remove_checks(program: &mut Program, types: &Types) {
    let exports = program.exports.iter().map(|function| function.0 as usize);
    let mut analysis = Analysis::new(&program.functions, exports.collect(), types);
    if !analysis.grow() {
        return;
    }
    analysis.shrink();
    let Analysis { shapes, facts, .. } = analysis;
    for (at, shape) in shapes.iter().enumerate() {
        let Function { slots, blocks, .. } = &mut program.functions[at];
        for (block, state) in blocks.iter_mut().zip(&facts.blocks[at]) {
            // A block without a state never runs.
            let Some(state) = state else { continue };
            let mut walk = Walk::new(shape, slots, types, &facts.results, state.clone());
            for instruction in &mut block.instructions {
                walk.remove_checks(instruction);
                if !walk.step(instruction) {
                    break;
                }
            }
        }
    }
}

/// The range of each place a function remembers, at one point.
type State = Vec<Range>;

/// What doesn't change about a function while its numbers are worked out.
struct Shape {
    /// Its blocks, each one after those that lead to it. Only a loop also leads
    /// back.
    order: Vec<usize>,
    /// For each block that starts a loop, whether the loop changes each place
    /// in a state.
    loops: Vec<Option<Vec<bool>>>,
    /// Where a state has each slot and value. It has the slots with whole
    /// numbers, and the values used outside the block they come from.
    slots: Vec<Option<usize>>,
    values: Vec<Option<usize>>,
    /// The range of each value's type.
    widest: Vec<Range>,
    /// The range of the type of each place in a state.
    start: State,
}

/// Everything that is known so far. What is missing hasn't been reached.
struct Facts {
    /// The ranges of the arguments of each function, over all its calls.
    parameters: Vec<Option<Vec<Range>>>,
    results: Vec<Option<Range>>,
    /// The state at the start of each block.
    blocks: Vec<Vec<Option<State>>>,
}

impl Facts {
    /// The program starts with the first function. C calls the `exports`, with
    /// any number.
    fn none(functions: &[Function], exports: &[usize]) -> Facts {
        let mut parameters = vec![None; functions.len()];
        parameters[0] = Some(Vec::new());
        for at in exports {
            parameters[*at] = Some(vec![ANYTHING; functions[*at].parameters.len()]);
        }
        Facts {
            parameters,
            results: vec![None; functions.len()],
            blocks: functions
                .iter()
                .map(|function| vec![None; function.blocks.len()])
                .collect(),
        }
    }
}

struct Analysis<'a> {
    functions: &'a [Function],
    exports: Vec<usize>,
    types: &'a Types,
    shapes: Vec<Shape>,
    calls: Calls,
    facts: Facts,
}

/// Which functions call which.
struct Calls {
    /// The functions the program can reach. Each one comes after those that
    /// call it, unless they call each other in a circle.
    order: Vec<usize>,
    callers: Vec<Vec<usize>>,
    /// Whether it does come after everything that calls it.
    is_after_callers: Vec<bool>,
}

impl Calls {
    fn new(functions: &[Function], exports: &[usize]) -> Calls {
        let mut called: Vec<Vec<usize>> = functions
            .iter()
            .map(|function| {
                let blocks = function.blocks.iter();
                let mut called: Vec<usize> = blocks
                    .flat_map(|block| &block.instructions)
                    .filter_map(|instruction| match instruction {
                        // Something may call a function that is a value.
                        Instruction::Call { function, .. }
                        | Instruction::Parallel { function, .. }
                        | Instruction::FunctionValue { function, .. } => Some(function.0 as usize),
                        _ => None,
                    })
                    .collect();
                called.sort_unstable();
                called.dedup();
                called
            })
            .collect();
        called[0].extend(exports);
        let order = in_order(functions.len(), |at| called[at].clone());
        let mut callers = vec![Vec::new(); functions.len()];
        let mut is_after_callers = vec![true; functions.len()];
        let mut seen = vec![false; functions.len()];
        for &at in &order {
            seen[at] = true;
            for &function in &called[at] {
                callers[function].push(at);
                is_after_callers[function] &= !seen[function];
            }
        }
        Calls {
            order,
            callers,
            is_after_callers,
        }
    }
}

/// What running a block leads to.
struct Outcome {
    calls: Vec<(usize, Vec<Range>)>,
    next: Vec<(usize, State)>,
    result: Option<Range>,
}

impl<'a> Analysis<'a> {
    fn new(functions: &'a [Function], exports: Vec<usize>, types: &'a Types) -> Analysis<'a> {
        Analysis {
            functions,
            types,
            shapes: functions
                .iter()
                .map(|function| Shape::new(function, functions, types))
                .collect(),
            calls: Calls::new(functions, &exports),
            facts: Facts::none(functions, &exports),
            exports,
        }
    }

    /// Runs one block from this state.
    fn run(&self, at: usize, block: usize, state: State) -> Outcome {
        let function = &self.functions[at];
        let shape = &self.shapes[at];
        let mut walk = Walk::new(
            shape,
            &function.slots,
            self.types,
            &self.facts.results,
            state,
        );
        let block = &function.blocks[block];
        let goes_on = block.instructions.iter().all(|step| walk.step(step));
        let mut outcome = Outcome {
            calls: std::mem::take(&mut walk.calls),
            next: Vec::new(),
            result: None,
        };
        if goes_on {
            match &block.end {
                End::Jump(to) => outcome.next.push((to.0 as usize, walk.state)),
                End::Branch { condition, yes, no } => {
                    for (answer, to) in [(true, yes), (false, no)] {
                        if let Some(state) = walk.state_when(condition, answer) {
                            outcome.next.push((to.0 as usize, state));
                        }
                    }
                }
                End::Return(Some(value)) => outcome.result = Some(walk.range(value)),
                End::Return(None) | End::Unreachable => {}
            }
        }
        outcome
    }

    /// The state a function starts in, once something calls it.
    fn entry(&self, at: usize) -> Option<State> {
        let arguments = self.facts.parameters[at].as_ref()?;
        Some(self.entry_with(at, arguments))
    }

    fn entry_with(&self, at: usize, arguments: &[Range]) -> State {
        let shape = &self.shapes[at];
        let mut state = shape.start.clone();
        for ((slot, _), range) in self.functions[at].parameters.iter().zip(arguments) {
            if let Some(place) = shape.slots[slot.0 as usize] {
                state[place] = range.and(shape.start[place]).unwrap_or(shape.start[place]);
            }
        }
        state
    }

    /// Lets the ranges grow until they hold everything that can happen.
    /// Returns whether that worked out.
    fn grow(&mut self) -> bool {
        let mut visits = vec![0; self.functions.len()];
        // Whether something a function depends on has changed since its last
        // visit.
        let mut stale = vec![true; self.functions.len()];
        for round in 0..MOST_ROUNDS {
            // Arguments travel down the calls, and results travel up.
            let mut order = self.calls.order.clone();
            if round % 2 == 1 {
                order.reverse();
            }
            for at in order {
                let Some(entry) = self.entry(at) else {
                    continue;
                };
                if std::mem::take(&mut stale[at]) {
                    visits[at] += 1;
                    if !self.grow_function(at, &entry, &visits, &mut stale) {
                        return false;
                    }
                }
            }
            let is_done = |at: &usize| !stale[*at] || self.facts.parameters[*at].is_none();
            if self.calls.order.iter().all(is_done) {
                return true;
            }
        }
        false
    }

    fn grow_function(
        &mut self,
        at: usize,
        entry: &State,
        visits: &[usize],
        stale: &mut [bool],
    ) -> bool {
        let jumps = |at: usize| visits[at] >= PATIENT_VISITS;
        let widest = &self.shapes[at].start;
        grow_all(&mut self.facts.blocks[at][0], entry, widest, jumps(at));
        for round in 0..MOST_ROUNDS {
            let mut changed = false;
            for place in 0..self.shapes[at].order.len() {
                let block = self.shapes[at].order[place];
                let Some(state) = self.facts.blocks[at][block].clone() else {
                    continue;
                };
                let outcome = self.run(at, block, state);
                let shape = &self.shapes[at];
                for (to, state) in outcome.next {
                    let jumps = shape.loops[to].is_some() && (round > 0 || visits[at] > 1);
                    let known = &mut self.facts.blocks[at][to];
                    changed |= grow_all(known, &state, &shape.start, jumps);
                }
                for (function, arguments) in outcome.calls {
                    let widest = self.parameter_types(function);
                    let known = &mut self.facts.parameters[function];
                    stale[function] |= grow_all(known, &arguments, &widest, jumps(function));
                }
                if let Some(result) = outcome.result {
                    let widest = Range::of(self.types, self.functions[at].result);
                    let known = &mut self.facts.results[at];
                    let more = match *known {
                        Some(range) => grown(range, result, widest, jumps(at)),
                        None => result,
                    };
                    if *known != Some(more) {
                        *known = Some(more);
                        for caller in &self.calls.callers[at] {
                            stale[*caller] = true;
                        }
                    }
                }
            }
            if !changed {
                return true;
            }
        }
        false
    }

    fn parameter_types(&self, at: usize) -> Vec<Range> {
        let function = &self.functions[at];
        let ty = |slot: Slot| function.slots[slot.0 as usize].ty;
        let slots = function.parameters.iter().map(|(slot, _)| *slot);
        slots.map(|slot| Range::of(self.types, ty(slot))).collect()
    }

    /// Works everything out again from what is known. That holds everything
    /// that can happen, so the answer does too, and it can be smaller.
    fn shrink(&mut self) {
        for _ in 0..PASSES {
            let mut next = Facts::none(self.functions, &self.exports);
            for &at in &self.calls.order {
                // After all of its callers, the new arguments are complete.
                let arguments = match self.calls.is_after_callers[at] {
                    true => &next.parameters[at],
                    false => &self.facts.parameters[at],
                };
                let Some(arguments) = arguments else {
                    continue;
                };
                let entry = self.entry_with(at, arguments);
                let shape = &self.shapes[at];
                let mut blocks = vec![None; self.functions[at].blocks.len()];
                join_all(&mut blocks[0], &entry);
                for &block in &shape.order {
                    let Some(mut state) = blocks[block].clone() else {
                        continue;
                    };
                    if let Some(changes) = &shape.loops[block] {
                        // The way back from the end of the loop hasn't been
                        // followed yet. It matters for what the loop changes.
                        let Some(known) = &self.facts.blocks[at][block] else {
                            continue;
                        };
                        for (place, _) in changes.iter().enumerate().filter(|(_, is)| **is) {
                            state[place] = known[place];
                        }
                    }
                    let outcome = self.run(at, block, state);
                    for (to, state) in outcome.next {
                        join_all(&mut blocks[to], &state);
                    }
                    for (function, arguments) in outcome.calls {
                        join_all(&mut next.parameters[function], &arguments);
                    }
                    if let Some(result) = outcome.result {
                        let known = &mut next.results[at];
                        *known = Some(known.map_or(result, |range| range.or(result)));
                    }
                }
                next.blocks[at] = blocks;
            }
            let same = next.blocks == self.facts.blocks
                && next.parameters == self.facts.parameters
                && next.results == self.facts.results;
            self.facts = next;
            if same {
                break;
            }
        }
    }
}

/// The range with these numbers added. If it `jumps`, a side that has to move
/// goes to zero or to the limit of the type.
fn grown(range: Range, more: Range, widest: Range, jumps: bool) -> Range {
    let mut both = range.or(more);
    if jumps {
        if both.low < range.low {
            both.low = if both.low >= 0 { 0 } else { widest.low };
        }
        if both.high > range.high {
            both.high = widest.high;
        }
    }
    both
}

/// Adds these ranges to the known ones, and returns whether that changed any.
fn grow_all(known: &mut Option<Vec<Range>>, more: &[Range], widest: &[Range], jumps: bool) -> bool {
    let Some(known) = known else {
        *known = Some(more.to_vec());
        return true;
    };
    let mut changed = false;
    for ((range, more), widest) in known.iter_mut().zip(more).zip(widest) {
        let both = grown(*range, *more, *widest, jumps);
        changed |= both != *range;
        *range = both;
    }
    changed
}

fn join_all(known: &mut Option<Vec<Range>>, more: &[Range]) {
    grow_all(known, more, more, false);
}

impl Shape {
    fn new(function: &Function, functions: &[Function], types: &Types) -> Shape {
        let mut widest = vec![ANYTHING; function.values as usize];
        let mut home = vec![usize::MAX; function.values as usize];
        for (at, block) in function.blocks.iter().enumerate() {
            for instruction in &block.instructions {
                if let Some((Value(to), ty)) = made(instruction, function, functions) {
                    widest[to as usize] = Range::of(types, ty);
                    home[to as usize] = at;
                }
            }
        }

        let mut shape = Shape {
            order: in_order(function.blocks.len(), |block| next(function, block)),
            loops: vec![None; function.blocks.len()],
            slots: vec![None; function.slots.len()],
            values: vec![None; function.values as usize],
            widest,
            start: Vec::new(),
        };
        for (at, slot) in function.slots.iter().enumerate() {
            if !slot.is_view && types.is_whole(slot.ty) {
                shape.slots[at] = Some(shape.start.len());
                shape.start.push(Range::of(types, slot.ty));
            }
        }
        for (at, block) in function.blocks.iter().enumerate() {
            let mut used = Vec::new();
            for instruction in &block.instructions {
                uses(instruction, &mut used);
            }
            match &block.end {
                End::Branch { condition, .. } => used.push(*condition),
                End::Return(Some(value)) => used.push(*value),
                End::Return(None) | End::Jump(_) | End::Unreachable => {}
            }
            for operand in used {
                let Operand::Value(Value(value)) = operand else {
                    continue;
                };
                let value = value as usize;
                let is_whole = shape.widest[value] != ANYTHING;
                if is_whole && home[value] != at && shape.values[value].is_none() {
                    shape.values[value] = Some(shape.start.len());
                    shape.start.push(shape.widest[value]);
                }
            }
        }
        if shape.start.len().saturating_mul(function.blocks.len()) > MOST_PLACES {
            shape.slots.fill(None);
            shape.values.fill(None);
            shape.start.clear();
        }
        shape.find_loops(function, functions);
        shape
    }

    fn find_loops(&mut self, function: &Function, functions: &[Function]) {
        let mut position = vec![usize::MAX; function.blocks.len()];
        for (at, block) in self.order.iter().enumerate() {
            position[*block] = at;
        }
        let mut before = vec![Vec::new(); function.blocks.len()];
        let mut changed = vec![Vec::new(); function.blocks.len()];
        for &block in &self.order {
            for to in next(function, block) {
                before[to].push(block);
            }
            for instruction in &function.blocks[block].instructions {
                let value = made(instruction, function, functions);
                let value = value.and_then(|(Value(to), _)| self.values[to as usize]);
                let slots = stores(instruction).into_iter();
                changed[block].extend(slots.filter_map(|slot| self.slots[slot.0 as usize]));
                changed[block].extend(value);
            }
        }
        for &start in &self.order {
            let mut open: Vec<usize> = before[start]
                .iter()
                .copied()
                .filter(|block| position[*block] >= position[start])
                .collect();
            if open.is_empty() {
                continue;
            }
            // Everything that leads back to the start is in the loop.
            let mut inside = vec![false; function.blocks.len()];
            inside[start] = true;
            let mut changes = vec![false; self.start.len()];
            let mut look = |block: usize| changed[block].iter().for_each(|at| changes[*at] = true);
            look(start);
            while let Some(block) = open.pop() {
                if !std::mem::replace(&mut inside[block], true) {
                    look(block);
                    open.extend(&before[block]);
                }
            }
            self.loops[start] = Some(changes);
        }
    }
}

/// The blocks a block can lead to.
pub fn next(function: &Function, block: usize) -> Vec<usize> {
    match &function.blocks[block].end {
        End::Jump(to) => vec![to.0 as usize],
        End::Branch { yes, no, .. } => vec![yes.0 as usize, no.0 as usize],
        End::Return(_) | End::Unreachable => Vec::new(),
    }
}

/// Everything that can be reached from 0 by going to the `next` ones. Each one
/// comes after those that lead to it, unless they lead to each other.
pub fn in_order(count: usize, next: impl Fn(usize) -> Vec<usize>) -> Vec<usize> {
    let mut order = Vec::new();
    let mut seen = vec![false; count];
    let mut open = vec![(0, next(0))];
    seen[0] = true;
    while let Some((at, left)) = open.last_mut() {
        match left.pop() {
            Some(to) if !seen[to] => {
                seen[to] = true;
                open.push((to, next(to)));
            }
            Some(_) => {}
            None => {
                order.push(*at);
                open.pop();
            }
        }
    }
    order.reverse();
    order
}

/// The slots of this function that an instruction can write to.
fn stores(instruction: &Instruction) -> Vec<Slot> {
    match instruction {
        Instruction::Store { to, .. }
        | Instruction::Copy { to, .. }
        | Instruction::Move { to, .. } => vec![*to],
        Instruction::Call {
            arguments, into, ..
        }
        | Instruction::CallValue {
            arguments, into, ..
        } => {
            let places = arguments.iter().filter_map(|argument| match argument {
                Argument::Place(slot) => Some(*slot),
                Argument::Value(..) | Argument::Type { .. } => None,
            });
            places.chain(into.iter().copied()).collect()
        }
        Instruction::CallC { arguments, .. } => {
            let places = arguments.iter().filter_map(|argument| match argument {
                Argument::Place(slot) => Some(*slot),
                Argument::Value(..) | Argument::Type { .. } => None,
            });
            places.collect()
        }
        Instruction::NextLetter { at, .. } | Instruction::NextEntry { at, .. } => vec![*at],
        Instruction::Parallel { added, .. } => added.clone(),
        // These only write to slots with text, lists and things.
        Instruction::Load { .. }
        | Instruction::WholeMath { .. }
        | Instruction::DecimalMath { .. }
        | Instruction::CountUp { .. }
        | Instruction::Negate { .. }
        | Instruction::Not { .. }
        | Instruction::Convert { .. }
        | Instruction::Root { .. }
        | Instruction::Compare { .. }
        | Instruction::IsSmall { .. }
        | Instruction::StopIf { .. }
        | Instruction::StopWith { .. }
        | Instruction::IsShape { .. }
        | Instruction::SetShape { .. }
        | Instruction::MapMake { .. }
        | Instruction::Entry { .. }
        | Instruction::MapStore { .. }
        | Instruction::SetAdd { .. }
        | Instruction::SetRemove { .. }
        | Instruction::Constant { .. }
        | Instruction::IsThere { .. }
        | Instruction::SetThere { .. }
        | Instruction::Inside { .. }
        | Instruction::Apart { .. }
        | Instruction::FreeApart { .. }
        | Instruction::Equal { .. }
        | Instruction::IsIn { .. }
        | Instruction::Order { .. }
        | Instruction::CallForeign { .. }
        | Instruction::FunctionValue { .. }
        | Instruction::TextAdd { .. }
        | Instruction::TextLetters { .. }
        | Instruction::TextBuild { .. }
        | Instruction::Field { .. }
        | Instruction::Item { .. }
        | Instruction::ListMake { .. }
        | Instruction::ListKnown { .. }
        | Instruction::ListCount { .. }
        | Instruction::ListAdd { .. }
        | Instruction::ListClose { .. }
        | Instruction::Free { .. }
        | Instruction::Print { .. } => Vec::new(),
    }
}

/// The value an instruction makes, and its type.
pub fn made(
    instruction: &Instruction,
    function: &Function,
    functions: &[Function],
) -> Option<(Value, TypeId)> {
    match instruction {
        Instruction::Load { to, from } => Some((*to, function.slots[from.0 as usize].ty)),
        Instruction::WholeMath { to, ty, .. }
        | Instruction::DecimalMath { to, ty, .. }
        | Instruction::CountUp { to, ty, .. }
        | Instruction::Negate { to, ty, .. }
        | Instruction::Convert { to, ty, .. }
        | Instruction::Root { to, ty, .. } => Some((*to, *ty)),
        Instruction::Not { to, .. }
        | Instruction::Compare { to, .. }
        | Instruction::IsSmall { to, .. }
        | Instruction::IsShape { to, .. }
        | Instruction::IsThere { to, .. }
        | Instruction::Equal { to, .. }
        | Instruction::IsIn { to, .. }
        | Instruction::NextLetter { to, .. }
        | Instruction::NextEntry { to, .. } => Some((*to, Types::BOOL)),
        Instruction::CallForeign { to, .. } | Instruction::CallC { to, .. } => *to,
        Instruction::ListCount { to, .. } | Instruction::Order { to, .. } => {
            Some((*to, Types::INT))
        }
        Instruction::Call {
            to: Some(to),
            function,
            ..
        } => Some((*to, functions[function.0 as usize].result)),
        Instruction::CallValue {
            to: Some(to),
            result,
            ..
        } => Some((*to, *result)),
        Instruction::FunctionValue { to, ty, .. } => Some((*to, *ty)),
        Instruction::Call { to: None, .. }
        | Instruction::CallValue { to: None, .. }
        | Instruction::Parallel { .. }
        | Instruction::Store { .. }
        | Instruction::StopIf { .. }
        | Instruction::StopWith { .. }
        | Instruction::SetThere { .. }
        | Instruction::SetShape { .. }
        | Instruction::MapMake { .. }
        | Instruction::Entry { .. }
        | Instruction::MapStore { .. }
        | Instruction::SetAdd { .. }
        | Instruction::SetRemove { .. }
        | Instruction::Constant { .. }
        | Instruction::Inside { .. }
        | Instruction::Apart { .. }
        | Instruction::FreeApart { .. }
        | Instruction::TextLetters { .. }
        | Instruction::TextBuild { .. }
        | Instruction::TextAdd { .. }
        | Instruction::Field { .. }
        | Instruction::Item { .. }
        | Instruction::ListMake { .. }
        | Instruction::ListKnown { .. }
        | Instruction::ListAdd { .. }
        | Instruction::ListClose { .. }
        | Instruction::Copy { .. }
        | Instruction::Move { .. }
        | Instruction::Free { .. }
        | Instruction::Print { .. } => None,
    }
}

/// Collects the values an instruction uses.
fn uses(instruction: &Instruction, used: &mut Vec<Operand>) {
    match instruction {
        Instruction::Store { value: from, .. }
        | Instruction::CountUp { from, .. }
        | Instruction::Negate { from, .. }
        | Instruction::Not { from, .. }
        | Instruction::Convert { from, .. }
        | Instruction::Root { from, .. }
        | Instruction::StopIf {
            condition: from, ..
        }
        | Instruction::IsSmall { number: from, .. }
        | Instruction::Item { position: from, .. } => used.push(*from),
        Instruction::WholeMath { left, right, .. }
        | Instruction::DecimalMath { left, right, .. }
        | Instruction::Compare { left, right, .. } => used.extend([*left, *right]),
        Instruction::Call { arguments, .. }
        | Instruction::CallValue { arguments, .. }
        | Instruction::Parallel { arguments, .. }
        | Instruction::CallC { arguments, .. }
        | Instruction::CallForeign { arguments, .. } => {
            if let Instruction::Parallel { first, last, .. } = instruction {
                used.extend([*first, *last]);
            }
            if let Instruction::CallValue { function, .. } = instruction {
                used.push(*function);
            }
            used.extend(arguments.iter().filter_map(|argument| match argument {
                Argument::Value(value, _) => Some(*value),
                Argument::Place(_) | Argument::Type { .. } => None,
            }));
        }
        Instruction::TextBuild { pieces, .. }
        | Instruction::TextAdd { pieces, .. }
        | Instruction::Print { pieces } => {
            used.extend(pieces.iter().filter_map(|piece| match piece {
                Piece::Value(value, _) | Piece::Rounded(value, ..) => Some(*value),
                Piece::Letters(_) | Piece::Text(_) | Piece::Parts(_) => None,
            }));
        }
        Instruction::Load { .. }
        | Instruction::FunctionValue { .. }
        | Instruction::StopWith { .. }
        | Instruction::IsShape { .. }
        | Instruction::SetShape { .. }
        | Instruction::MapMake { .. }
        | Instruction::Entry { .. }
        | Instruction::MapStore { .. }
        | Instruction::SetAdd { .. }
        | Instruction::SetRemove { .. }
        | Instruction::Constant { .. }
        | Instruction::IsThere { .. }
        | Instruction::SetThere { .. }
        | Instruction::Inside { .. }
        | Instruction::Apart { .. }
        | Instruction::FreeApart { .. }
        | Instruction::Equal { .. }
        | Instruction::IsIn { .. }
        | Instruction::Order { .. }
        | Instruction::NextLetter { .. }
        | Instruction::NextEntry { .. }
        | Instruction::TextLetters { .. }
        | Instruction::Field { .. }
        | Instruction::ListMake { .. }
        | Instruction::ListKnown { .. }
        | Instruction::ListCount { .. }
        | Instruction::ListAdd { .. }
        | Instruction::ListClose { .. }
        | Instruction::Copy { .. }
        | Instruction::Move { .. }
        | Instruction::Free { .. } => {}
    }
}

/// Goes through one block, and knows the ranges at each step.
struct Walk<'a> {
    shape: &'a Shape,
    slots: &'a [SlotInfo],
    types: &'a Types,
    results: &'a [Option<Range>],
    state: State,
    /// Values that only this block uses.
    here: HashMap<u32, Range>,
    /// Slots that still hold the same number as a value.
    same: Vec<(Value, Slot)>,
    /// What the conditions of this block compare.
    conditions: HashMap<u32, (Compare, Operand, Operand)>,
    /// The numbers that it asks about with `IsSmall`.
    small: HashMap<u32, Operand>,
    calls: Vec<(usize, Vec<Range>)>,
}

impl<'a> Walk<'a> {
    fn new(
        shape: &'a Shape,
        slots: &'a [SlotInfo],
        types: &'a Types,
        results: &'a [Option<Range>],
        state: State,
    ) -> Walk<'a> {
        Walk {
            shape,
            slots,
            types,
            results,
            state,
            here: HashMap::new(),
            same: Vec::new(),
            conditions: HashMap::new(),
            small: HashMap::new(),
            calls: Vec::new(),
        }
    }

    fn range(&self, operand: &Operand) -> Range {
        match operand {
            Operand::Whole(number) => Range::one(*number),
            Operand::Decimal(_) | Operand::Bool(_) => ANYTHING,
            Operand::Value(Value(value)) => match self.shape.values[*value as usize] {
                Some(place) => self.state[place],
                None => match self.here.get(value) {
                    Some(range) => *range,
                    None => self.shape.widest[*value as usize],
                },
            },
        }
    }

    fn set(&mut self, Value(value): Value, range: Range) {
        match self.shape.values[value as usize] {
            Some(place) => self.state[place] = range,
            None => {
                self.here.insert(value, range);
            }
        }
    }

    /// Sets a new value, if any of these numbers fits in its type.
    fn make(&mut self, to: Value, range: Option<Range>) -> bool {
        let widest = self.shape.widest[to.0 as usize];
        let range = range.and_then(|range| range.and(widest));
        if let Some(range) = range {
            self.set(to, range);
        }
        range.is_some()
    }

    fn store(&mut self, to: Slot, range: Range) {
        self.same.retain(|(_, slot)| *slot != to);
        if let Some(place) = self.shape.slots[to.0 as usize] {
            // Anything outside the type can't have been stored.
            let widest = self.shape.start[place];
            self.state[place] = range.and(widest).unwrap_or(widest);
        }
    }

    /// Something else wrote to the slot.
    fn forget(&mut self, slot: Slot) {
        self.store(slot, ANYTHING);
    }

    /// The number turned out to be in this range. So are the slots with the
    /// same number. Returns whether that is possible.
    fn learn(&mut self, operand: &Operand, range: Range) -> bool {
        let Some(range) = self.range(operand).and(range) else {
            return false;
        };
        let Operand::Value(value) = operand else {
            return true;
        };
        self.set(*value, range);
        for (_, slot) in self.same.iter().filter(|(same, _)| same == value) {
            if let Some(place) = self.shape.slots[slot.0 as usize] {
                let Some(range) = self.state[place].and(range) else {
                    return false;
                };
                self.state[place] = range;
            }
        }
        true
    }

    /// Goes on with what is known when a condition is `answer`. Returns
    /// whether it can be.
    fn learn_answer(&mut self, condition: &Operand, answer: bool) -> bool {
        let Operand::Value(Value(value)) = condition else {
            return !matches!(condition, Operand::Bool(known) if *known != answer);
        };
        // A no says nothing, so that the loop that comes after it works for
        // every number. That way it can also run when all of them are small.
        if let Some(number) = self.small.get(value).copied()
            && answer
        {
            return self.learn(&number, Range::new((-SMALL, SMALL)));
        }
        let Some((compare, left, right)) = self.conditions.get(value).copied() else {
            return true;
        };
        let compare = if answer { compare } else { opposite(compare) };
        match compared(compare, self.range(&left), self.range(&right)) {
            Some((for_left, for_right)) => {
                self.learn(&left, for_left) && self.learn(&right, for_right)
            }
            None => false,
        }
    }

    /// The state at the end of the block if the condition is `answer`.
    fn state_when(&mut self, condition: &Operand, answer: bool) -> Option<State> {
        let state = self.state.clone();
        let here = self.here.clone();
        let can_be = self.learn_answer(condition, answer);
        self.here = here;
        let learned = std::mem::replace(&mut self.state, state);
        can_be.then_some(learned)
    }

    /// Follows one instruction. Returns whether the program can go on after.
    fn step(&mut self, instruction: &Instruction) -> bool {
        match instruction {
            Instruction::Load { to, from } => {
                let place = self.shape.slots[from.0 as usize];
                let range = match place {
                    Some(place) => self.state[place],
                    None => Range::of(self.types, self.slots[from.0 as usize].ty),
                };
                self.set(*to, range);
                if place.is_some() {
                    self.same.push((*to, *from));
                }
                true
            }
            Instruction::Store { to, value } => {
                let range = self.range(value);
                self.store(*to, range);
                if let Operand::Value(value) = value {
                    self.same.push((*value, *to));
                }
                true
            }
            Instruction::WholeMath {
                to,
                math,
                left,
                right,
                ..
            } => {
                let range = Range::math(*math, self.range(left), self.range(right));
                self.make(*to, range)
            }
            Instruction::CountUp { to, from, .. } => {
                let range = Range::math(Math::Add, self.range(from), Range::one(1));
                self.make(*to, range)
            }
            Instruction::Convert { to, from, .. } => {
                // A decimal number can be rounded past the end of a range, so
                // this only holds between whole numbers.
                let is_whole = self.shape.widest[to.0 as usize] != ANYTHING;
                let range = match self.range(from) {
                    range if is_whole => range,
                    _ => ANYTHING,
                };
                self.make(*to, Some(range))
            }
            Instruction::Compare {
                to,
                compare,
                ty,
                left,
                right,
            } => {
                if self.types.is_whole(*ty) {
                    self.conditions.insert(to.0, (*compare, *left, *right));
                }
                true
            }
            Instruction::IsSmall { to, number, .. } => {
                self.small.insert(to.0, *number);
                true
            }
            Instruction::Not { to, from } => {
                if let Operand::Value(from) = from
                    && let Some((compare, left, right)) = self.conditions.get(&from.0).copied()
                {
                    let turned = (opposite(compare), left, right);
                    self.conditions.insert(to.0, turned);
                }
                true
            }
            Instruction::StopIf { condition, .. } => self.learn_answer(condition, false),
            Instruction::StopWith { .. } => false,
            Instruction::Item { position, .. } => {
                self.learn(position, Range::new((0, MOST_ITEMS - 1)))
            }
            Instruction::ListCount { to, .. } => self.make(*to, Some(Range::new((0, MOST_ITEMS)))),
            Instruction::Call {
                to,
                function,
                arguments,
                ..
            } => {
                let at = function.0 as usize;
                let ranges = arguments.iter().map(|argument| match argument {
                    Argument::Value(value, _) => self.range(value),
                    Argument::Place(_) | Argument::Type { .. } => ANYTHING,
                });
                let ranges = ranges.collect();
                self.calls.push((at, ranges));
                for slot in stores(instruction) {
                    self.forget(slot);
                }
                match to {
                    // Nothing if it never returned so far.
                    Some(to) => self.make(*to, self.results[at]),
                    None => true,
                }
            }
            Instruction::Parallel {
                function,
                first,
                last,
                arguments,
                added,
                ..
            } => {
                let (first, last) = (self.range(first), self.range(last));
                let mut ranges: Vec<Range> = (arguments.iter())
                    .map(|argument| match argument {
                        Argument::Value(value, _) => self.range(value),
                        Argument::Place(_) | Argument::Type { .. } => ANYTHING,
                    })
                    .collect();
                ranges.extend(added.iter().map(|_| ANYTHING));
                // Without a round nothing calls it.
                if first.low <= last.high {
                    ranges.push(Range::new((first.low, last.high)));
                    self.calls.push((function.0 as usize, ranges));
                }
                for slot in stores(instruction) {
                    self.forget(slot);
                }
                true
            }
            Instruction::FunctionValue { to, function, ty } => {
                // Nothing is known about the calls to it.
                let signature = self.types.function(*ty).expect("it is a function");
                let arguments = vec![ANYTHING; signature.parameters.len()];
                self.calls.push((function.0 as usize, arguments));
                self.make(*to, Some(ANYTHING))
            }
            Instruction::CallValue { to, result, .. } => {
                for slot in stores(instruction) {
                    self.forget(slot);
                }
                match to {
                    Some(to) => self.make(*to, Some(Range::of(self.types, *result))),
                    None => true,
                }
            }
            Instruction::CallC { to, .. } => {
                for slot in stores(instruction) {
                    self.forget(slot);
                }
                match to {
                    Some((to, ty)) => self.make(*to, Some(Range::of(self.types, *ty))),
                    None => true,
                }
            }
            Instruction::CallForeign {
                to: Some((to, ty)), ..
            } => self.make(*to, Some(Range::of(self.types, *ty))),
            Instruction::Copy { .. }
            | Instruction::Move { .. }
            | Instruction::NextLetter { .. }
            | Instruction::NextEntry { .. } => {
                for slot in stores(instruction) {
                    self.forget(slot);
                }
                true
            }
            Instruction::DecimalMath { .. }
            | Instruction::Negate { .. }
            | Instruction::Root { .. }
            | Instruction::IsShape { .. }
            | Instruction::SetShape { .. }
            | Instruction::MapMake { .. }
            | Instruction::Entry { .. }
            | Instruction::MapStore { .. }
            | Instruction::SetAdd { .. }
            | Instruction::SetRemove { .. }
            | Instruction::Constant { .. }
            | Instruction::IsThere { .. }
            | Instruction::SetThere { .. }
            | Instruction::Inside { .. }
            | Instruction::Apart { .. }
            | Instruction::FreeApart { .. }
            | Instruction::Equal { .. }
            | Instruction::IsIn { .. }
            | Instruction::Order { .. }
            | Instruction::CallForeign { to: None, .. }
            | Instruction::TextAdd { .. }
            | Instruction::TextLetters { .. }
            | Instruction::TextBuild { .. }
            | Instruction::Field { .. }
            | Instruction::ListMake { .. }
            | Instruction::ListKnown { .. }
            | Instruction::ListAdd { .. }
            | Instruction::ListClose { .. }
            | Instruction::Free { .. }
            | Instruction::Print { .. } => true,
        }
    }

    /// Removes the checks that can't fail with what is known before this
    /// instruction.
    fn remove_checks(&self, instruction: &mut Instruction) {
        match instruction {
            Instruction::WholeMath {
                math,
                ty,
                left,
                right,
                overflow,
                zero,
                never_negative,
                ..
            } => {
                let (left, right) = (self.range(left), self.range(right));
                let fits = Range::of(self.types, *ty);
                if Range::math(*math, left, right).is_some_and(|range| range.is_in(fits)) {
                    *overflow = None;
                }
                if !right.contains(0) {
                    *zero = None;
                }
                *never_negative = left.low >= 0 && right.low >= 0;
            }
            Instruction::Convert {
                ty,
                from,
                from_ty,
                too_large,
                ..
            } => {
                let is_whole = self.types.is_whole(*ty) && self.types.is_whole(*from_ty);
                if is_whole && self.range(from).is_in(Range::of(self.types, *ty)) {
                    *too_large = None;
                }
            }
            _ => {}
        }
    }
}
