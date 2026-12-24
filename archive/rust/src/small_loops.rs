//! Gives loops a second version for small numbers.
//!
//! `row * width + column` could be too large, so the program checks it in every
//! round. But if `row`, `width` and `column` are all below a billion it can't
//! be. So this copies the loop, and looks at the numbers once before it: the
//! copy runs when all of them are small, and the loop as it was runs when one
//! of them isn't. The range analysis then removes checks from the copy. A copy
//! that doesn't lose any goes away again.
//!
//! Both versions do the same, so nobody has to know about this.

use std::collections::{HashMap, HashSet};

use crate::ast::Mode;
use crate::ir::*;
use crate::ranges;
use crate::types::{Type, TypeId, Types};

/// Loops with more instructions than this aren't copied.
const MOST_IN_LOOP: usize = 400;
/// How many instructions a program can get from this.
const MOST_IN_PROGRAM: usize = 20_000;
/// How many numbers are looked at before a loop.
const MOST_NUMBERS: usize = 8;
/// First come the outermost loops, and then the ones inside those that didn't
/// get any better.
const MOST_ROUNDS: usize = 3;

/// The blocks of a loop. It starts with the first one.
type Loop = Vec<usize>;

struct Split {
    function: usize,
    /// Where the program looks at the numbers.
    tests: Vec<usize>,
    /// The loop, and its copy in the same order.
    blocks: Loop,
    copies: Loop,
}

/// Removes checks from the loops of a program, after those that can never fail.
pub fn split(program: &mut Program, types: &Types) {
    let mut room = MOST_IN_PROGRAM;
    // Where the loops start that had their turn, and the blocks of the copies
    // and of the loops that they are for.
    let mut tried = HashSet::new();
    let mut settled = HashSet::new();
    for _ in 0..MOST_ROUNDS {
        let has_checks = has_checks(program, types);
        let mut splits = Vec::new();
        let checked = (0..has_checks.len()).filter(|at| has_checks[*at]);
        for at in checked {
            let mut loops = loops(&program.functions[at]);
            loops.retain(|found| {
                !tried.contains(&(at, found[0])) && !settled.contains(&(at, found[0]))
            });
            let is_inside =
                |found: &Loop, other: &Loop| found[0] != other[0] && other.contains(&found[0]);
            for found in &loops {
                if loops.iter().any(|other| is_inside(found, other)) {
                    continue;
                }
                tried.insert((at, found[0]));
                let size = size_of(&program.functions[at], found);
                if size <= MOST_IN_LOOP.min(room)
                    && let Some(split) = split_loop(program, at, found, types)
                {
                    room -= size;
                    splits.push(split);
                }
            }
        }
        if splits.is_empty() {
            continue;
        }
        ranges::remove_checks(program, types);
        for split in splits {
            let checks = |blocks| checks_in(&program.functions[split.function], blocks, types);
            let is_better = checks(&split.copies) < checks(&split.blocks);
            if !is_better {
                undo(program, &split);
            }
            let kept = split.blocks.iter().filter(|_| is_better);
            let blocks = split.copies.iter().chain(kept);
            settled.extend(blocks.map(|block| (split.function, *block)));
        }
    }
}

/// Whether each function, or one that it calls, has a check that could go.
pub fn has_checks(program: &Program, types: &Types) -> Vec<bool> {
    let functions = &program.functions;
    let steps = |at: usize| {
        functions[at]
            .blocks
            .iter()
            .flat_map(|block| &block.instructions)
    };
    let mut has: Vec<bool> = (0..functions.len())
        .map(|at| steps(at).any(|step| is_check(step, types)))
        .collect();
    loop {
        let more: Vec<usize> = (0..functions.len())
            .filter(|at| !has[*at])
            .filter(|at| {
                steps(*at).any(|step| {
                    matches!(step, Instruction::Call { function, .. } if has[function.0 as usize])
                })
            })
            .collect();
        if more.is_empty() {
            return has;
        }
        more.into_iter().for_each(|at| has[at] = true);
    }
}

/// Whether it can stop the program because a whole number is too large.
fn is_check(instruction: &Instruction, types: &Types) -> bool {
    match instruction {
        Instruction::WholeMath { overflow, .. } => overflow.is_some(),
        Instruction::Convert {
            from_ty, too_large, ..
        } => too_large.is_some() && types.is_whole(*from_ty),
        _ => false,
    }
}

/// A parallel loop has things of its own in the code that it becomes.
pub fn can_be_copied(instruction: &Instruction) -> bool {
    !matches!(instruction, Instruction::Parallel { .. })
}

pub fn size_of(function: &Function, blocks: &[usize]) -> usize {
    let sizes = blocks.iter().map(|block| &function.blocks[*block]);
    sizes.map(|block| block.instructions.len()).sum()
}

/// Every loop of a function. One can be inside another.
pub fn loops(function: &Function) -> Vec<Loop> {
    let order = ranges::in_order(function.blocks.len(), |block| ranges::next(function, block));
    let mut position = vec![usize::MAX; function.blocks.len()];
    let mut before = vec![Vec::new(); function.blocks.len()];
    for (at, block) in order.iter().enumerate() {
        position[*block] = at;
        for to in ranges::next(function, *block) {
            before[to].push(*block);
        }
    }
    let mut loops = Vec::new();
    for &start in &order {
        let leads_back = |block: &&usize| position[**block] >= position[start];
        let mut open: Vec<usize> = before[start].iter().filter(leads_back).copied().collect();
        if open.is_empty() {
            continue;
        }
        let mut found = vec![start];
        while let Some(block) = open.pop() {
            if !found.contains(&block) {
                found.push(block);
                open.extend(&before[block]);
            }
        }
        // Only a loop that is entered at its start can have something before
        // it.
        let is_whole = found[1..]
            .iter()
            .all(|block| before[*block].iter().all(|before| found.contains(before)));
        if is_whole {
            loops.push(found);
        }
    }
    loops
}

/// A number that a loop starts with.
enum Number {
    Value(Value),
    Slot(Slot),
    /// A field of a thing, or how many items a list has, if the loop doesn't
    /// change that.
    Kept(Kept),
}

/// Something that a loop reads again and again, and that stays the same.
struct Kept {
    /// How to get there, each one a `Field`, and then what reads it.
    steps: Vec<Instruction>,
    /// All the values in the loop that it is read into.
    values: Vec<Value>,
}

/// Puts a copy of a loop beside it, if there are numbers to look at first.
fn split_loop(program: &mut Program, at: usize, blocks: &Loop, types: &Types) -> Option<Split> {
    let function = &program.functions[at];
    let mut steps = blocks
        .iter()
        .flat_map(|block| &function.blocks[*block].instructions);
    // Blocks that lead to the first one of a function don't show up here.
    if blocks.contains(&0) || !steps.all(can_be_copied) {
        return None;
    }
    let inside = Inside::new(function, blocks)?;
    let numbers = numbers_before(program, at, blocks, &inside, types)?;

    let Program {
        functions, stops, ..
    } = program;
    let function = &mut functions[at];
    // The copy doesn't read again what was looked at.
    let mut values = HashMap::new();
    let mut looked_at = Vec::new();
    for (number, _) in &numbers {
        let new = Value(function.values);
        if let Number::Value(value) = number {
            looked_at.push(*value);
            continue;
        }
        function.values += 1;
        looked_at.push(new);
        if let Number::Kept(kept) = number {
            values.extend(kept.values.iter().map(|value| (value.0, new)));
        }
    }
    let mut slots = HashMap::new();
    let first_copy = function.blocks.len();
    let copied = |BlockId(to): BlockId| match blocks.iter().position(|at| *at == to as usize) {
        Some(at) => BlockId((first_copy + at) as u32),
        None => BlockId(to),
    };
    for &block in blocks {
        let mut copy = function.blocks[block].clone();
        copy.instructions.retain(|step| match step {
            Instruction::Load { to, .. } | Instruction::ListCount { to, .. } => {
                !values.contains_key(&to.0)
            }
            _ => true,
        });
        for instruction in &mut copy.instructions {
            instruction.names(&mut |name| match name {
                Name::Made(value) => {
                    let new = Value(function.values);
                    function.values += 1;
                    values.insert(value.0, new);
                    *value = new;
                }
                Name::Found(slot) => {
                    let new = Slot(function.slots.len() as u32);
                    function.slots.push(function.slots[slot.0 as usize]);
                    slots.insert(slot.0, new);
                    *slot = new;
                }
                Name::Stop(stop) => *stop = copy_of_stop(stops, *stop),
                Name::Used(_) | Name::Place(_) => {}
            });
        }
        copy.end = match copy.end {
            End::Jump(to) => End::Jump(copied(to)),
            End::Branch { condition, yes, no } => End::Branch {
                condition,
                yes: copied(yes),
                no: copied(no),
            },
            end @ (End::Return(_) | End::Unreachable) => end,
        };
        function.blocks.push(copy);
    }
    // Only now all the new names are there. A block can come before the one
    // that it gets a value from.
    let rename = |operand: &mut Operand| {
        if let Operand::Value(value) = operand {
            *value = *values.get(&value.0).unwrap_or(value);
        }
    };
    for block in &mut function.blocks[first_copy..] {
        for instruction in &mut block.instructions {
            instruction.names(&mut |name| match name {
                Name::Used(operand) => rename(operand),
                Name::Place(slot) => *slot = *slots.get(&slot.0).unwrap_or(slot),
                Name::Made(_) | Name::Found(_) | Name::Stop(_) => {}
            });
        }
        match &mut block.end {
            End::Branch { condition, .. } => rename(condition),
            End::Return(Some(value)) => rename(value),
            End::Return(None) | End::Jump(_) | End::Unreachable => {}
        }
    }

    let first_test = function.blocks.len();
    let start = BlockId(blocks[0] as u32);
    let count = numbers.len();
    for (place, (number, ty)) in numbers.into_iter().enumerate() {
        let looked_at = looked_at[place];
        let mut instructions = match number {
            Number::Value(_) => Vec::new(),
            Number::Slot(from) => vec![Instruction::Load {
                to: looked_at,
                from,
            }],
            Number::Kept(kept) => {
                let mut steps = kept.steps;
                let mut new_slots: HashMap<u32, Slot> = HashMap::new();
                for step in &mut steps {
                    step.names(&mut |name| match name {
                        Name::Made(value) => *value = looked_at,
                        Name::Found(slot) => {
                            let new = Slot(function.slots.len() as u32);
                            function.slots.push(function.slots[slot.0 as usize]);
                            new_slots.insert(slot.0, new);
                            *slot = new;
                        }
                        Name::Place(slot) => *slot = *new_slots.get(&slot.0).unwrap_or(slot),
                        Name::Used(_) | Name::Stop(_) => {}
                    });
                }
                steps
            }
        };
        let to = Value(function.values);
        function.values += 1;
        instructions.push(Instruction::IsSmall {
            to,
            ty,
            number: Operand::Value(looked_at),
        });
        let is_last = place + 1 == count;
        let yes = if is_last {
            first_copy
        } else {
            first_test + place + 1
        };
        function.blocks.push(Block {
            instructions,
            end: End::Branch {
                condition: Operand::Value(to),
                yes: BlockId(yes as u32),
                no: start,
            },
        });
    }
    for (at, block) in function.blocks[..first_copy].iter_mut().enumerate() {
        if blocks.contains(&at) {
            continue;
        }
        let lead = |to: &mut BlockId| {
            if *to == start {
                *to = BlockId(first_test as u32);
            }
        };
        match &mut block.end {
            End::Jump(to) => lead(to),
            End::Branch { yes, no, .. } => {
                lead(yes);
                lead(no);
            }
            End::Return(_) | End::Unreachable => {}
        }
    }
    Some(Split {
        function: at,
        tests: (first_test..function.blocks.len()).collect(),
        blocks: blocks.clone(),
        copies: (first_copy..first_test).collect(),
    })
}

/// Each function writes the message of a stop itself, so none can share one.
pub fn copy_of_stop(stops: &mut Vec<Stop>, stop: StopId) -> StopId {
    stops.push(stops[stop.0 as usize]);
    StopId(stops.len() as u32 - 1)
}

/// The values that the blocks of a loop make.
struct Inside {
    values: HashSet<u32>,
}

impl Inside {
    /// Nothing if something after the loop uses what only one of the two
    /// versions would have made.
    fn new(function: &Function, blocks: &Loop) -> Option<Inside> {
        let mut values = HashSet::new();
        let mut views = HashSet::new();
        let mut used = HashSet::new();
        let mut places = HashSet::new();
        for (at, block) in function.blocks.iter().enumerate() {
            let is_inside = blocks.contains(&at);
            for instruction in &block.instructions {
                instruction.clone().names(&mut |name| match name {
                    Name::Made(value) if is_inside => {
                        values.insert(value.0);
                    }
                    Name::Found(slot) if is_inside => {
                        views.insert(slot.0);
                    }
                    Name::Used(Operand::Value(value)) if !is_inside => {
                        used.insert(value.0);
                    }
                    Name::Place(slot) if !is_inside => {
                        places.insert(slot.0);
                    }
                    _ => {}
                });
            }
            if let End::Branch {
                condition: Operand::Value(value),
                ..
            }
            | End::Return(Some(Operand::Value(value))) = &block.end
                && !is_inside
            {
                used.insert(value.0);
            }
        }
        let stays = values.is_disjoint(&used) && views.is_disjoint(&places);
        stays.then_some(Inside { values })
    }
}

/// The numbers that decide how large the ones in some checks can get.
#[derive(Default)]
struct Needed {
    values: HashSet<u32>,
    slots: HashSet<u32>,
}

impl Needed {
    fn has(&self, operand: &Operand) -> bool {
        matches!(operand, Operand::Value(value) if self.values.contains(&value.0))
    }

    fn add(&mut self, operands: &[Operand]) {
        for operand in operands {
            if let Operand::Value(value) = operand {
                self.values.insert(value.0);
            }
        }
    }

    /// Adds what one instruction says about them. A number is needed if it
    /// goes into a check, into another number that is needed, or if one is
    /// compared with it.
    fn look_at(&mut self, step: &Instruction, types: &Types) {
        let is_needed = |to: &Value| self.values.contains(&to.0);
        match step {
            Instruction::WholeMath {
                to, left, right, ..
            } if is_check(step, types) || is_needed(to) => self.add(&[*left, *right]),
            Instruction::Convert { to, from, .. } if is_check(step, types) || is_needed(to) => {
                self.add(&[*from]);
            }
            Instruction::CountUp { to, from, .. } if is_needed(to) => self.add(&[*from]),
            Instruction::Load { to, from } if is_needed(to) => {
                self.slots.insert(from.0);
            }
            Instruction::Store { to, value } if self.slots.contains(&to.0) => self.add(&[*value]),
            Instruction::Compare { left, right, .. } if self.has(left) || self.has(right) => {
                self.add(&[*left, *right]);
            }
            Instruction::Call {
                to: Some(to),
                arguments,
                ..
            } if is_needed(to) => {
                for argument in arguments {
                    if let Argument::Value(value, _) = argument {
                        self.add(&[*value]);
                    }
                }
            }
            _ => {}
        }
    }
}

/// The numbers to look at before a loop. Nothing if there are none, or too
/// many.
fn numbers_before(
    program: &Program,
    at: usize,
    blocks: &Loop,
    inside: &Inside,
    types: &Types,
) -> Option<Vec<(Number, TypeId)>> {
    let function = &program.functions[at];
    let steps = || {
        blocks
            .iter()
            .flat_map(|block| &function.blocks[*block].instructions)
    };
    let mut needed = Needed::default();
    loop {
        let before = needed.values.len() + needed.slots.len();
        steps().for_each(|step| needed.look_at(step, types));
        if needed.values.len() + needed.slots.len() == before {
            break;
        }
    }
    // Smaller types have checks of their own that this wouldn't help.
    let is_large = |ty: TypeId| {
        types
            .range(ty)
            .is_some_and(|(_, high)| high >= i64::MAX.into())
    };
    let mut numbers = Vec::new();
    for step in function.blocks.iter().flat_map(|block| &block.instructions) {
        if let Some((value, ty)) = ranges::made(step, function, &program.functions)
            && needed.values.contains(&value.0)
            && !inside.values.contains(&value.0)
            && is_large(ty)
        {
            numbers.push((Number::Value(value), ty));
        }
    }
    for (slot, info) in function.slots.iter().enumerate() {
        let slot = Slot(slot as u32);
        let is_number = !info.is_view && is_large(info.ty);
        if is_number
            && needed.slots.contains(&slot.0)
            && is_read_after(function, blocks[0], slot)
            && has_value(function, blocks, slot, stores_number)
        {
            numbers.push((Number::Slot(slot), info.ty));
        }
    }
    let steps: Vec<&Instruction> = steps().collect();
    for (kept, ty) in kept_numbers(program, function, blocks, &steps, &needed, types) {
        if is_large(ty) {
            numbers.push((Number::Kept(kept), ty));
        }
    }
    (1..=MOST_NUMBERS)
        .contains(&numbers.len())
        .then_some(numbers)
}

/// What an instruction does with a slot. Nothing if it has no part in it.
type Effect = fn(&Instruction, Slot) -> Option<bool>;

/// Whether a slot surely has a number after this.
fn stores_number(step: &Instruction, slot: Slot) -> Option<bool> {
    match step {
        Instruction::Store { to, .. }
        | Instruction::Copy { to, .. }
        | Instruction::Move { to, .. }
            if *to == slot =>
        {
            Some(true)
        }
        Instruction::Load { from, .. } if *from == slot => Some(true),
        // A call that fails leaves no result.
        _ => is_named(step, slot).map(|_| false),
    }
}

fn is_named(step: &Instruction, slot: Slot) -> Option<bool> {
    let mut found = None;
    step.clone().names(&mut |name| {
        if matches!(name, Name::Place(place) if *place == slot) {
            found = Some(true);
        }
    });
    found
}

/// Whether a slot has a value on every way to the start of a loop.
fn has_value(function: &Function, blocks: &Loop, slot: Slot, effect: Effect) -> bool {
    let is_given = function.slots[slot.0 as usize].is_view
        || function.parameters.iter().any(|(given, _)| *given == slot);
    let mut before = vec![Vec::new(); function.blocks.len()];
    for block in 0..function.blocks.len() {
        for to in ranges::next(function, block) {
            before[to].push(block);
        }
    }
    let ways_in = before[blocks[0]].iter().copied();
    let mut open: Vec<usize> = ways_in.filter(|block| !blocks.contains(block)).collect();
    let mut seen = HashSet::new();
    while let Some(block) = open.pop() {
        if !seen.insert(block) {
            continue;
        }
        let mut steps = function.blocks[block].instructions.iter().rev();
        match steps.find_map(|step| effect(step, slot)) {
            Some(true) => {}
            Some(false) => return false,
            None if block == 0 && !is_given => return false,
            None => open.extend(&before[block]),
        }
    }
    true
}

/// Whether something can read what is in a slot when this block starts.
fn is_read_after(function: &Function, start: usize, slot: Slot) -> bool {
    let mut open = vec![start];
    let mut seen = HashSet::new();
    let mut is_read = false;
    while let Some(block) = open.pop() {
        if !seen.insert(block) {
            continue;
        }
        let mut is_new = false;
        for step in &function.blocks[block].instructions {
            match step {
                Instruction::Load { from, .. } if *from == slot => is_read = true,
                Instruction::Store { to, .. } if *to == slot => is_new = true,
                Instruction::Load { .. } | Instruction::Store { .. } => {}
                _ => step.clone().names(&mut |name| {
                    if let Name::Place(place) = name
                        && *place == slot
                    {
                        // Something may get its first number here.
                        is_new = true;
                    }
                }),
            }
            if is_read {
                return true;
            }
            if is_new {
                break;
            }
        }
        if !is_new {
            open.extend(ranges::next(function, block));
        }
    }
    false
}

/// The fields and the counts of lists that are needed in a loop and that it
/// doesn't change. The `steps` are all those of the loop.
fn kept_numbers(
    program: &Program,
    function: &Function,
    blocks: &Loop,
    steps: &[&Instruction],
    needed: &Needed,
    types: &Types,
) -> Vec<(Kept, TypeId)> {
    let all = || function.blocks.iter().flat_map(|block| &block.instructions);
    // What is found in each place, and how.
    let mut found: HashMap<u32, (&Instruction, Slot)> = HashMap::new();
    for step in all() {
        let (mut views, mut places) = (Vec::new(), Vec::new());
        step.clone().names(&mut |name| match name {
            Name::Found(slot) => views.push(*slot),
            Name::Place(slot) => places.push(*slot),
            _ => {}
        });
        for view in views {
            // The place that has the others in it comes first.
            found.insert(view.0, (step, *places.first().unwrap_or(&view)));
        }
    }
    // The name that a place is a part of.
    let whole = |slot: Slot| {
        let mut at = slot;
        while let Some((_, place)) = found.get(&at.0).filter(|(_, place)| *place != at) {
            at = *place;
        }
        at
    };
    let mut changed = HashSet::new();
    for step in steps {
        for slot in changes(step, program) {
            changed.insert(whole(slot).0);
        }
    }

    let mut kept: Vec<(Slot, Vec<u32>, bool, Kept, TypeId)> = Vec::new();
    for step in steps {
        let (value, place, is_count) = match step {
            Instruction::Load { to, from } => (*to, *from, false),
            Instruction::ListCount { to, list } => (*to, *list, true),
            _ => continue,
        };
        if !needed.values.contains(&value.0) {
            continue;
        }
        let ty = match is_count {
            true => Types::INT,
            false => function.slots[place.0 as usize].ty,
        };
        // Only fields of things lead there, because an item of a list may not
        // be there, or a value that can be missing.
        let mut path = Vec::new();
        let mut way = vec![(*step).clone()];
        let mut at = place;
        while let Some((step, thing)) = found.get(&at.0) {
            let Instruction::Field { field, .. } = step else {
                break;
            };
            if types.get(function.slots[thing.0 as usize].ty) != Type::Thing {
                break;
            }
            path.push(*field);
            way.push((*step).clone());
            at = *thing;
        }
        let is_name = !found.contains_key(&at.0);
        // Numbers in names are looked at as they are.
        if !is_name || changed.contains(&at.0) || (path.is_empty() && !is_count) {
            continue;
        }
        if !has_value(function, blocks, at, is_named) {
            continue;
        }
        let same = kept
            .iter_mut()
            .find(|(name, other, count, ..)| *name == at && *other == path && *count == is_count);
        if let Some((_, _, _, kept, _)) = same {
            kept.values.push(value);
            continue;
        }
        way.reverse();
        let new = Kept {
            steps: way,
            values: vec![value],
        };
        kept.push((at, path, is_count, new, ty));
    }
    kept.into_iter().map(|(.., kept, ty)| (kept, ty)).collect()
}

/// The places that an instruction can change, or move something out of.
fn changes(step: &Instruction, program: &Program) -> Vec<Slot> {
    match step {
        Instruction::Load { .. }
        | Instruction::Field { .. }
        | Instruction::Inside { .. }
        | Instruction::IsThere { .. }
        | Instruction::IsShape { .. }
        | Instruction::Item { .. }
        | Instruction::ListCount { .. }
        | Instruction::Equal { .. }
        | Instruction::Order { .. }
        | Instruction::IsIn { .. }
        | Instruction::Entry { .. }
        | Instruction::Print { .. } => Vec::new(),
        Instruction::Store { to, .. }
        | Instruction::Copy { to, .. }
        | Instruction::TextBuild { to, .. }
        | Instruction::TextAdd { to, .. } => vec![*to],
        Instruction::NextLetter { at, letter, .. } => vec![*at, *letter],
        Instruction::NextEntry { at, .. } => vec![*at],
        Instruction::Call {
            into,
            function,
            arguments,
            ..
        } => {
            let parameters = &program.functions[function.0 as usize].parameters;
            let given = arguments.iter().zip(parameters);
            let given = given.filter_map(|(argument, (_, mode))| match argument {
                Argument::Place(slot) if *mode != Mode::Look => Some(*slot),
                _ => None,
            });
            given.chain(into.iter().copied()).collect()
        }
        _ => {
            let mut all = Vec::new();
            step.clone().names(&mut |name| {
                if let Name::Place(slot) = name {
                    all.push(*slot);
                }
            });
            all
        }
    }
}

/// How many checks these blocks have.
fn checks_in(function: &Function, blocks: &[usize], types: &Types) -> usize {
    let steps = blocks
        .iter()
        .flat_map(|block| &function.blocks[*block].instructions);
    steps.filter(|step| is_check(step, types)).count()
}

/// Goes back to only the loop as it was. Its checks are right without the
/// copy, because it counts on nothing that the tests found out.
fn undo(program: &mut Program, split: &Split) {
    let blocks = &mut program.functions[split.function].blocks;
    for block in split.tests.iter().chain(&split.copies) {
        blocks[*block].instructions.clear();
        blocks[*block].end = End::Unreachable;
    }
    blocks[split.tests[0]].end = End::Jump(BlockId(split.blocks[0] as u32));
}
