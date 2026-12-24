//! Turns the typed tree into the optimizer IR.

use std::collections::HashMap;

use crate::ast::{BuiltIn, Compare, Math, Mode};
use crate::ir::*;
use crate::ownership::{self, Frees};
use crate::parallel;
use crate::source::Span;
use crate::typed::{self, Body, ExpressionKind, Local, StatementKind};
use crate::types::{Type, TypeId, Types};

/// `frees` belongs to the top level first, and then to each function.
pub fn lower(program: &typed::Program, frees: &[Frees], types: &Types) -> Program {
    let mut shared = Shared::default();
    let used = &program.functions[..program.called];
    shared.first_round = used.len() + 1;
    let mut functions: Vec<Function> = std::iter::once(&program.main)
        .chain(used)
        .zip(frees)
        .map(|(body, frees)| function(body, frees, types, &mut shared))
        .collect();
    let rounds = shared.rounds.into_iter();
    functions.extend(rounds.map(|round| round.expect("each one was lowered")));
    let mut lowered = Program {
        functions,
        letters: shared.letters,
        stops: shared.stops,
        constants: program.constants.clone(),
        exports: program.exports.iter().copied().map(function_of).collect(),
        gives_functions: false,
    };
    check_room(&mut lowered, used, types);
    lowered
}

/// Every local has its own slot, with the same number.
fn slots_for(body: &Body) -> Vec<SlotInfo> {
    let locals = body.locals.iter();
    locals
        .map(|local| SlotInfo {
            ty: local.ty,
            is_view: false,
        })
        .collect()
}

fn function(body: &Body, frees: &Frees, types: &Types, shared: &mut Shared) -> Function {
    let mut slots = slots_for(body);
    for parameter in &body.parameters {
        let slot = &mut slots[parameter.local.0 as usize];
        slot.is_view = parameter.mode == Mode::Change || !types.is_single(slot.ty);
    }
    for (local, _) in &body.constants {
        slots[local.0 as usize].is_view = true;
    }
    let mut lowering = Lowering::new(body, frees, types, shared, slots);
    lowering.can_fail = body.can_fail;
    let is_value = !body.can_fail && types.is_single(body.result);
    if body.result != Types::NOTHING && !is_value {
        let slot = lowering.view(body.result);
        lowering.result_slots.push(slot);
    }
    if body.can_fail {
        let slot = lowering.view(Types::TEXT);
        lowering.result_slots.push(slot);
    }
    for (local, constant) in &body.constants {
        let to = Slot(local.0);
        let constant = *constant;
        lowering.push(Instruction::Constant { to, constant });
    }
    if let Some(foreign) = &body.foreign {
        lowering.foreign(foreign, body);
    } else {
        lowering.block(&body.block);
        // The type checker made sure that a function with a result never gets
        // here.
        lowering.end(match body.result {
            Types::NOTHING => End::Return(body.can_fail.then_some(Operand::Bool(false))),
            _ => End::Unreachable,
        });
    }
    let parameters = body.parameters.iter();
    let parameters = parameters
        .map(|parameter| (Slot(parameter.local.0), parameter.mode))
        .collect();
    let result = match is_value {
        true => body.result,
        false if body.can_fail => Types::BOOL,
        false => Types::NOTHING,
    };
    lowering.finished(parameters, result)
}

/// Finds a function in every cycle of calls and makes it check for room.
fn check_room(program: &mut Program, bodies: &[Body], types: &Types) {
    fn instructions(function: &Function) -> impl Iterator<Item = &Instruction> {
        function.blocks.iter().flat_map(|block| &block.instructions)
    }
    // A call to a function in a value can go to any one of its type.
    let mut values: HashMap<TypeId, Vec<usize>> = HashMap::new();
    for instruction in program.functions.iter().flat_map(instructions) {
        if let Instruction::FunctionValue { function, ty, .. } = instruction {
            values.entry(*ty).or_default().push(function.0 as usize);
        }
    }
    // C can call what it is given, right away or during a later call.
    let given = |arguments: &[Argument]| -> Vec<usize> {
        let given = arguments.iter().filter_map(|argument| match argument {
            Argument::Value(_, ty) if types.get(*ty) == Type::Function => values.get(ty),
            _ => None,
        });
        given.flatten().copied().collect()
    };
    let given_to_c: Vec<usize> = (program.functions.iter().flat_map(instructions))
        .flat_map(|instruction| match instruction {
            Instruction::CallC { arguments, .. } => given(arguments),
            _ => Vec::new(),
        })
        .collect();
    program.gives_functions = !given_to_c.is_empty();
    let calls: Vec<Vec<usize>> = program
        .functions
        .iter()
        .map(|function| {
            instructions(function)
                .flat_map(|instruction| match instruction {
                    Instruction::Call { function, .. } | Instruction::Parallel { function, .. } => {
                        vec![function.0 as usize]
                    }
                    Instruction::CallValue { ty, .. } => {
                        values.get(ty).cloned().unwrap_or_default()
                    }
                    Instruction::CallForeign { arguments, .. } => given(arguments),
                    Instruction::CallC { .. } => given_to_c.clone(),
                    _ => Vec::new(),
                })
                .collect()
        })
        .collect();

    let mut calls = calls;
    let exports = program.exports.iter().map(|function| function.0 as usize);
    calls[0].extend(exports);

    // Walk the calls from the top level. A call to a function that is still
    // being walked closes a cycle, and every cycle has one.
    //
    // `earliest` is the first function of the walk that each one leads back to,
    // as far as is known. One that only leads back to itself comes first in its
    // cycle, and the rest of that are the `waiting` ones after it.
    let mut number = vec![usize::MAX; calls.len()];
    let mut earliest = vec![usize::MAX; calls.len()];
    let mut waiting = vec![0];
    let mut count = 1;
    (number[0], earliest[0]) = (0, 0);
    #[derive(Clone, Copy, PartialEq)]
    enum Walk {
        New,
        Open,
        Done,
    }
    let mut state = vec![Walk::New; calls.len()];
    let mut path = vec![(0, 0)];
    state[0] = Walk::Open;
    while let Some((function, next)) = path.last_mut() {
        let function = *function;
        let Some(&called) = calls[function].get(*next) else {
            state[function] = Walk::Done;
            path.pop();
            if let Some((caller, _)) = path.last() {
                earliest[*caller] = earliest[*caller].min(earliest[function]);
            }
            if earliest[function] == number[function] {
                let start = waiting.iter().rposition(|at| *at == function);
                for at in waiting.split_off(start.expect("it still waits")) {
                    program.functions[at].cycle = function as u32;
                    // Calls to it from now on are not part of this cycle.
                    number[at] = usize::MAX;
                }
            }
            continue;
        };
        *next += 1;
        earliest[function] = earliest[function].min(number[called]);
        match state[called] {
            Walk::New => {
                state[called] = Walk::Open;
                (number[called], earliest[called]) = (count, count);
                count += 1;
                waiting.push(called);
                path.push((called, 0));
            }
            Walk::Open if program.functions[called].checks_room.is_none() => {
                // This is never the body of a parallel loop. Only the function
                // around it calls that, and so comes first.
                let span = bodies[called - 1].name.expect("functions have names");
                program.stops.push(Stop {
                    reason: StopReason::NoRoom,
                    span,
                });
                let stop = StopId(program.stops.len() as u32 - 1);
                program.functions[called].checks_room = Some(stop);
            }
            Walk::Open | Walk::Done => {}
        }
    }
}

/// What all functions of a program have in common.
#[derive(Default)]
struct Shared {
    /// The bodies of parallel loops. They come after the other functions, from
    /// this number on. One is missing while the loops inside it are lowered.
    rounds: Vec<Option<Function>>,
    first_round: usize,
    letters: Vec<String>,
    known_letters: HashMap<String, Letters>,
    stops: Vec<Stop>,
}

#[derive(Default)]
struct Open {
    instructions: Vec<Instruction>,
    end: Option<End>,
}

struct Loop {
    /// Where `continue` goes.
    next: BlockId,
    /// Where `break` goes.
    after: BlockId,
}

/// What the rounds of a parallel loop go through.
#[derive(Clone, Copy)]
enum Rounds {
    /// Numbers, which this name gets.
    Count(Local),
    /// The items of a list, with names for the position and the item.
    Items(Slot, Option<Local>, Local),
}

/// A step into a value whose position, if it has one, is worked out.
enum Step {
    Field(u32),
    /// What is in a place that may have nothing.
    Inside,
    /// The value with this key in a map.
    Entry(Slot),
    Item {
        position: Operand,
        position_ty: TypeId,
        span: Span,
    },
}

/// A value that is only needed for a moment.
struct Temporary {
    slot: Slot,
    /// The slot that says whether the value is a new one. If it isn't, it still
    /// belongs to a name. Without this slot it always is.
    is_new: Option<Slot>,
}

/// How a value gets to its slot.
#[derive(Clone, Copy)]
enum How {
    /// As a new value. What is in a name is copied.
    New,
    /// What is in a name moves out of it.
    Move,
    /// What is in a name still belongs to it. This slot says whether the value
    /// is a new one instead.
    Lend(Slot),
    /// As a new value that nothing needs, so it goes right away.
    Drop,
}

struct Lowering<'a> {
    body: &'a Body,
    types: &'a Types,
    frees: &'a Frees,
    shared: &'a mut Shared,
    slots: Vec<SlotInfo>,
    /// The slot of each local. A loop over a list points its variable at the
    /// items.
    places: Vec<Slot>,
    /// Temporary slots that are free to use again.
    spare: Vec<Slot>,
    result_slots: Vec<Slot>,
    can_fail: bool,
    values: u32,
    blocks: Vec<Open>,
    current: BlockId,
    loops: Vec<Loop>,
    /// A place in a map that is needed again, and where it was found.
    needed: Option<*const typed::Expression>,
    found: Option<(Slot, BlockId)>,
}

impl<'a> Lowering<'a> {
    fn new(
        body: &'a Body,
        frees: &'a Frees,
        types: &'a Types,
        shared: &'a mut Shared,
        slots: Vec<SlotInfo>,
    ) -> Lowering<'a> {
        Lowering {
            body,
            types,
            frees,
            shared,
            slots,
            places: (0..body.locals.len() as u32).map(Slot).collect(),
            spare: Vec::new(),
            result_slots: Vec::new(),
            can_fail: false,
            values: 0,
            blocks: vec![Open::default()],
            current: BlockId(0),
            loops: Vec::new(),
            needed: None,
            found: None,
        }
    }

    fn finished(self, parameters: Vec<(Slot, Mode)>, result: TypeId) -> Function {
        let blocks = self.blocks.into_iter();
        Function {
            name: self.body.name_text.clone(),
            parameters,
            result,
            result_slots: self.result_slots,
            slots: self.slots,
            values: self.values,
            blocks: blocks
                .map(|block| Block {
                    instructions: block.instructions,
                    end: block.end.unwrap_or(End::Unreachable),
                })
                .collect(),
            checks_room: None,
            cycle: 0,
        }
    }

    fn push(&mut self, instruction: Instruction) {
        self.blocks[self.current.0 as usize]
            .instructions
            .push(instruction);
    }

    fn new_block(&mut self) -> BlockId {
        self.blocks.push(Open::default());
        BlockId(self.blocks.len() as u32 - 1)
    }

    /// Ends the current block, unless it already ended.
    fn end(&mut self, end: End) {
        let block = &mut self.blocks[self.current.0 as usize];
        block.end.get_or_insert(end);
    }

    fn value(&mut self) -> Value {
        self.values += 1;
        Value(self.values - 1)
    }

    fn slot_of(&self, local: Local) -> Slot {
        self.places[local.0 as usize]
    }

    fn slot(&mut self, ty: TypeId, is_view: bool) -> Slot {
        self.slots.push(SlotInfo { ty, is_view });
        Slot(self.slots.len() as u32 - 1)
    }

    /// A slot for a place that the next instruction finds.
    fn view(&mut self, ty: TypeId) -> Slot {
        self.slot(ty, true)
    }

    /// A slot for a value that is needed for a moment. Give it back with
    /// `done` or `moved_out`.
    fn temporary(&mut self, ty: TypeId) -> Slot {
        let fits = |slot: &Slot| self.slots[slot.0 as usize].ty == ty;
        match self.spare.iter().rposition(fits) {
            Some(at) => self.spare.swap_remove(at),
            None => self.slot(ty, false),
        }
    }

    /// Frees temporary values after their use.
    fn done(&mut self, temporaries: Vec<Temporary>) {
        for Temporary { slot, is_new } in temporaries {
            match is_new {
                Some(is_new) => {
                    let yes = self.new_block();
                    let after = self.new_block();
                    let condition = self.load(is_new);
                    self.end(End::Branch {
                        condition,
                        yes,
                        no: after,
                    });
                    self.current = yes;
                    self.free(slot);
                    self.end(End::Jump(after));
                    self.current = after;
                    self.moved_out(is_new);
                }
                None => self.free(slot),
            }
            self.moved_out(slot);
        }
    }

    /// The value in this temporary slot has a new place, or was only a number.
    fn moved_out(&mut self, slot: Slot) {
        self.spare.push(slot);
    }

    fn letters(&mut self, letters: &str) -> Letters {
        let shared = &mut *self.shared;
        if let Some(known) = shared.known_letters.get(letters) {
            return *known;
        }
        let id = Letters(shared.letters.len() as u32);
        shared.letters.push(letters.to_string());
        shared.known_letters.insert(letters.to_string(), id);
        id
    }

    fn stop(&mut self, reason: StopReason, span: Span) -> StopId {
        self.shared.stops.push(Stop { reason, span });
        StopId(self.shared.stops.len() as u32 - 1)
    }

    // Statements

    fn block(&mut self, block: &typed::Block) {
        for statement in &block.statements {
            self.statement(statement);
        }
        self.free_places(&self.frees.at_end[&block.id]);
    }

    fn free(&mut self, slot: Slot) {
        if !self.types.copies_freely(self.slots[slot.0 as usize].ty) {
            self.push(Instruction::Free { slot });
        }
    }

    fn free_places(&mut self, places: &[ownership::Place]) {
        for place in places {
            let mut slot = self.slot_of(place.local);
            let mut after = None;
            let mut steps = place.steps.iter().peekable();
            let mut is_free = false;
            while let Some(step) = steps.next() {
                let ownership::Step::Field(field) = step else {
                    unreachable!("an item is only freed with its list");
                };
                if self.types.inside(self.type_of(slot)).is_some() {
                    // What isn't there has no parts to free.
                    let after = *after.get_or_insert_with(|| self.new_block());
                    self.when_there(slot, after);
                    slot = self.inside(slot);
                }
                if let Some(shape) = self.types.shape_with(self.type_of(slot), *field) {
                    // Other shapes don't have this field.
                    let after = *after.get_or_insert_with(|| self.new_block());
                    let condition = self.is_shape(slot, vec![shape]);
                    self.goes_on_if(condition, after);
                }
                if steps.peek() == Some(&&ownership::Step::Memory) {
                    let (slot, _) = self.place_of_field(slot, *field);
                    self.push(Instruction::FreeApart { slot });
                    is_free = true;
                    break;
                }
                slot = self.field(slot, *field);
            }
            if !is_free {
                self.free(slot);
            }
            if let Some(after) = after {
                self.end(End::Jump(after));
                self.current = after;
            }
        }
    }

    /// A function that only calls one in C.
    fn foreign(&mut self, foreign: &typed::Foreign, body: &Body) {
        let mut arguments = Vec::new();
        for parameter in &body.parameters {
            let slot = self.slot_of(parameter.local);
            // A value of any type is always where C can look at it.
            let is_place = self.slots[slot.0 as usize].is_view || writes_any(foreign);
            arguments.push(match is_place {
                true => Argument::Place(slot),
                false => Argument::Value(self.load(slot), self.type_of(slot)),
            });
        }
        let function = match foreign {
            typed::Foreign::Library(function) => function,
            typed::Foreign::Any(function) => {
                let is_value = self.types.is_single(body.result);
                let to = is_value.then(|| (self.value(), body.result));
                self.push(Instruction::CallC {
                    to,
                    into: self.result_slots.first().copied(),
                    function: function.clone(),
                    arguments,
                });
                self.end(End::Return(to.map(|(value, _)| Operand::Value(value))));
                return;
            }
        };
        let any = body.any.iter();
        arguments.extend(any.map(|&(ty, compares)| Argument::Type { ty, compares }));
        let ty = match body.can_fail {
            true => Types::BOOL,
            false => body.result,
        };
        let has_value = body.can_fail || (self.types.is_single(ty) && ty != Types::NOTHING);
        let to = has_value.then(|| (self.value(), ty));
        self.push(Instruction::CallForeign {
            to,
            into: self.result_slots.clone(),
            function: function.into(),
            arguments,
        });
        self.end(End::Return(to.map(|(value, _)| Operand::Value(value))));
    }

    fn type_of(&self, slot: Slot) -> TypeId {
        self.slots[slot.0 as usize].ty
    }

    /// Goes on only if there is a value in the slot, and to `missing` if not.
    fn when_there(&mut self, maybe: Slot, missing: BlockId) {
        let condition = self.is_there(maybe);
        self.goes_on_if(condition, missing);
    }

    fn goes_on_if(&mut self, condition: Operand, other: BlockId) {
        let yes = self.new_block();
        self.end(End::Branch {
            condition,
            yes,
            no: other,
        });
        self.current = yes;
    }

    fn is_shape(&mut self, choice: Slot, shapes: Vec<u32>) -> Operand {
        let to = self.value();
        self.push(Instruction::IsShape { to, choice, shapes });
        Operand::Value(to)
    }

    fn statement(&mut self, statement: &typed::Statement) {
        match &statement.kind {
            StatementKind::Store {
                local,
                creates: true,
                value,
                ..
            } => {
                // An earlier loop may have used the name for its items.
                self.places[local.0 as usize] = Slot(local.0);
                self.build(self.slot_of(*local), value);
            }
            StatementKind::Store {
                id, local, value, ..
            } => {
                let slot = self.slot_of(*local);
                let place = typed::Expression {
                    kind: ExpressionKind::Local(*local),
                    ty: value.ty,
                    span: value.span,
                };
                if let Some(added) = value.added_to(&place) {
                    // Copying the whole text each time would take ever longer.
                    let mut temporaries = Vec::new();
                    let pieces = self.pieces(added, &mut temporaries);
                    self.push(Instruction::TextAdd { to: slot, pieces });
                    self.done(temporaries);
                    return;
                }
                self.replace(*id, value, |_| slot);
            }
            StatementKind::StoreInto { id, place, value } => {
                let mut temporaries = Vec::new();
                let (slot, steps) = self.steps(place, &mut temporaries);
                if let Some(added) = value.added_to(place) {
                    let pieces = self.pieces(added, &mut temporaries);
                    let to = self.reach(slot, steps);
                    self.push(Instruction::TextAdd { to, pieces });
                } else {
                    self.replace(*id, value, |lowering| lowering.reach(slot, steps));
                }
                self.done(temporaries);
            }
            StatementKind::StoreEntry { map, key, value } => {
                // The place of a number that is there already can be used again.
                let is_there = matches!(value.kind, ExpressionKind::There(_));
                self.found = None;
                self.needed = match is_there && self.types.copies_freely(value.ty) {
                    true => value.looks_up(map, key).map(std::ptr::from_ref),
                    false => None,
                };
                let start = self.current;
                let mut temporaries = Vec::new();
                let (slot, steps) = self.steps(map, &mut temporaries);
                let new = match &value.kind {
                    ExpressionKind::There(inner) => inner,
                    _ => value,
                };
                // A call can change the name that has the key.
                let may_change = matches!(
                    new.kind,
                    ExpressionKind::Call(..)
                        | ExpressionKind::CallValue(..)
                        | ExpressionKind::Otherwise(_)
                        | ExpressionKind::Remove(_)
                );
                let key = match may_change {
                    true => self.new_value(key, &mut temporaries),
                    false => self.key(key, &mut temporaries),
                };
                let from = self.temporary(value.ty);
                self.build(from, value);
                self.needed = None;
                let found = self.found.take().filter(|(_, block)| *block == start);
                let after = found.map(|(to, _)| {
                    let (missing, after) = (self.new_block(), self.new_block());
                    self.when_there(to, missing);
                    self.push(Instruction::Copy { to, from });
                    self.end(End::Jump(after));
                    self.current = missing;
                    after
                });
                let map = self.reach(slot, steps);
                let value = from;
                self.push(Instruction::MapStore { map, key, value });
                if let Some(after) = after {
                    self.end(End::Jump(after));
                    self.current = after;
                }
                self.moved_out(from);
                self.done(temporaries);
            }
            StatementKind::RemoveValue { set, value } => {
                let mut temporaries = Vec::new();
                let item = self.key(value, &mut temporaries);
                let (slot, steps) = self.steps(set, &mut temporaries);
                let set = self.reach(slot, steps);
                self.push(Instruction::SetRemove { set, item });
                self.done(temporaries);
            }
            StatementKind::SetConstant(constant, value) => {
                let to = self.view(value.ty);
                let constant = *constant;
                self.push(Instruction::Constant { to, constant });
                self.build(to, value);
            }
            StatementKind::Add { list, value } => self.add(list, value),
            StatementKind::Print(pieces) => {
                let mut temporaries = Vec::new();
                let pieces = self.pieces(pieces, &mut temporaries);
                self.push(Instruction::Print { pieces });
                self.done(temporaries);
            }
            StatementKind::If {
                branches,
                last_else,
                ..
            } => {
                let after = self.new_block();
                for (condition, body) in branches {
                    let yes = self.new_block();
                    let no = self.new_block();
                    self.branch(condition, yes, no);
                    self.current = yes;
                    self.block(body);
                    self.end(End::Jump(after));
                    self.current = no;
                }
                match last_else {
                    Some(body) => self.block(body),
                    None => self.free_places(&self.frees.at_skip[&branches[0].1.id]),
                }
                self.end(End::Jump(after));
                self.current = after;
            }
            StatementKind::Block {
                condition, body, ..
            } => {
                self.expression(condition);
                self.block(body);
            }
            StatementKind::For {
                local,
                from,
                to,
                body,
                is_parallel: true,
            } => {
                let first = self.expression(from);
                let last = self.expression(to);
                self.parallel([first, last], from.ty, Rounds::Count(*local), body);
            }
            StatementKind::For {
                local,
                from,
                to,
                body,
                is_parallel: false,
            } => self.for_loop(self.slot_of(*local), from, to, body),
            StatementKind::ForEach {
                at,
                item,
                holder,
                list,
                body,
                is_parallel,
            } => {
                if let Some((holder, value)) = holder {
                    self.build(self.slot_of(*holder), value);
                }
                if *is_parallel {
                    let mut temporaries = Vec::new();
                    let list = self.borrow(list, &mut temporaries);
                    let count = self.value();
                    self.push(Instruction::ListCount { to: count, list });
                    // Below one item there are no rounds.
                    let ends = [Operand::Whole(1), Operand::Value(count)];
                    let item = item.expect("lists have items");
                    let rounds = Rounds::Items(list, *at, item);
                    self.parallel(ends, Types::INT, rounds, body);
                    self.done(temporaries);
                } else {
                    self.for_each(*at, *item, list, body);
                }
                if let Some((holder, _)) = holder {
                    self.free(self.slot_of(*holder));
                }
            }
            StatementKind::While { condition, body } => {
                let check = self.new_block();
                let inside = self.new_block();
                let after = self.new_block();
                let done = self.new_block();
                self.end(End::Jump(check));
                self.current = check;
                self.branch(condition, inside, done);
                self.current = inside;
                self.loop_body(body, check, after);
                self.end(End::Jump(check));
                self.loop_done(body, done, after);
            }
            StatementKind::Break(id) => {
                let target = self.loops.last().expect("inside a loop").after;
                self.leave(*id, target);
            }
            StatementKind::Continue(id) => {
                let target = self.loops.last().expect("inside a loop").next;
                self.leave(*id, target);
            }
            StatementKind::Return(id, value) => {
                let result = value.as_ref().and_then(|value| self.returned(value));
                let result = result.or(self.can_fail.then_some(Operand::Bool(false)));
                self.free_places(&self.frees.on_leave[id]);
                self.end(End::Return(result));
                self.current = self.new_block();
            }
            StatementKind::Fail(id, reason)
            | StatementKind::Finish(id, reason)
            | StatementKind::Untrue(id, reason) => {
                // Only the top level has nobody to tell.
                let caller = match self.can_fail {
                    true => self.result_slots.last().copied(),
                    false => None,
                };
                let slot = caller.unwrap_or_else(|| self.temporary(Types::TEXT));
                self.put(slot, reason, How::Move);
                self.free_places(&self.frees.on_leave[id]);
                if caller.is_some() {
                    self.end(End::Return(Some(Operand::Bool(true))));
                } else {
                    let why = match statement.kind {
                        StatementKind::Untrue(..) => StopReason::Untrue,
                        StatementKind::Finish(..) => StopReason::Finished,
                        _ => StopReason::Failed,
                    };
                    let stop = self.stop(why, statement.span);
                    self.push(Instruction::StopWith { stop, reason: slot });
                    self.end(End::Unreachable);
                    self.moved_out(slot);
                }
                self.current = self.new_block();
            }
            StatementKind::Call(call) => match &call.kind {
                ExpressionKind::Otherwise(otherwise) if otherwise.value.ty != Types::NOTHING => {
                    // Nothing needs what it returns.
                    let slot = self.temporary(otherwise.value.ty);
                    self.otherwise(Some(slot), otherwise, How::Drop);
                    self.moved_out(slot);
                }
                ExpressionKind::Otherwise(otherwise) => self.otherwise(None, otherwise, How::New),
                ExpressionKind::Remove(item) => {
                    let mut temporaries = Vec::new();
                    let (list, item) = self.found(item, &mut temporaries);
                    self.free(item);
                    self.push(Instruction::ListClose { list, item });
                    self.done(temporaries);
                }
                _ if call.ty != Types::NOTHING && !self.types.is_single(call.ty) => {
                    let slot = self.temporary(call.ty);
                    self.call(call, vec![slot], false);
                    self.free(slot);
                    self.moved_out(slot);
                }
                _ => {
                    self.call(call, Vec::new(), false);
                }
            },
        }
    }

    /// Puts the result of the function where the caller expects it.
    fn returned(&mut self, value: &typed::Expression) -> Option<Operand> {
        let Some(to) = self.result_slots.first() else {
            return Some(self.expression(value));
        };
        self.put(*to, value, How::Move);
        None
    }

    /// Moves a value out of a name, or a field of what a name holds.
    fn move_out(&mut self, to: Slot, value: &typed::Expression) {
        let from = self.given(value);
        self.push(Instruction::Move { to, from });
    }

    fn given(&mut self, value: &typed::Expression) -> Slot {
        let mut temporaries = Vec::new();
        let slot = self.borrow(value, &mut temporaries);
        assert!(
            temporaries.is_empty(),
            "only a name or a field can be given away"
        );
        slot
    }

    fn leave(&mut self, id: typed::LeaveId, target: BlockId) {
        self.free_places(&self.frees.on_leave[&id]);
        self.end(End::Jump(target));
        // Anything after this can't run, but it still needs somewhere to go.
        self.current = self.new_block();
    }

    /// The way out of a loop that isn't a `break`.
    fn loop_done(&mut self, body: &typed::Block, done: BlockId, after: BlockId) {
        self.current = done;
        self.free_places(&self.frees.at_done[&body.id]);
        self.end(End::Jump(after));
        self.current = after;
    }

    fn loop_body(&mut self, body: &typed::Block, next: BlockId, after: BlockId) {
        self.loops.push(Loop { next, after });
        self.block(body);
        self.loops.pop();
    }

    /// Counts up to and including `to`. The end is checked before counting, so
    /// a loop that ends on the largest number doesn't overflow.
    fn for_loop(
        &mut self,
        counter: Slot,
        from: &typed::Expression,
        to: &typed::Expression,
        body: &typed::Block,
    ) {
        let ty = from.ty;
        let first = self.expression(from);
        let last = self.expression(to);
        let inside = self.new_block();
        let next = self.new_block();
        let count = self.new_block();
        let done = self.new_block();
        let after = self.new_block();

        self.push(Instruction::Store {
            to: counter,
            value: first,
        });
        let condition = self.compare(Compare::LessEqual, ty, first, last);
        self.end(End::Branch {
            condition,
            yes: inside,
            no: done,
        });

        self.current = inside;
        self.loop_body(body, next, after);
        self.end(End::Jump(next));

        self.current = next;
        let now = self.load(counter);
        let condition = self.compare(Compare::Less, ty, now, last);
        self.end(End::Branch {
            condition,
            yes: count,
            no: done,
        });

        self.current = count;
        self.count_up(counter, ty, now);
        self.end(End::Jump(inside));
        self.loop_done(body, done, after);
    }

    fn count_up(&mut self, counter: Slot, ty: TypeId, from: Operand) {
        let to = self.value();
        self.push(Instruction::CountUp { to, ty, from });
        self.push(Instruction::Store {
            to: counter,
            value: Operand::Value(to),
        });
    }

    /// Makes a function of the body of a parallel loop, and calls it for every
    /// number between two ends.
    fn parallel(
        &mut self,
        [first, last]: [Operand; 2],
        ty: TypeId,
        rounds: Rounds,
        block: &typed::Block,
    ) {
        let names = match rounds {
            Rounds::Count(local) => vec![local],
            Rounds::Items(_, at, item) => at.into_iter().chain([item]).collect(),
        };
        let outside = parallel::outside(&names, block, self.types);
        // Loops inside this one get the numbers after it.
        let number = self.shared.rounds.len();
        self.shared.rounds.push(None);

        let mut slots = slots_for(self.body);
        let mut arguments = Vec::new();
        let mut parameters = Vec::new();
        for &local in outside.looked.keys() {
            let (from, to) = (self.slot_of(local), Slot(local.0));
            let ty = self.type_of(from);
            parameters.push((to, Mode::Look));
            if self.types.is_single(ty) {
                arguments.push(Argument::Value(self.load(from), ty));
            } else {
                slots[to.0 as usize].is_view = true;
                arguments.push(Argument::Place(from));
            }
        }
        if let Rounds::Items(list, ..) = rounds {
            slots.push(SlotInfo {
                ty: self.type_of(list),
                is_view: true,
            });
            parameters.push((Slot(slots.len() as u32 - 1), Mode::Look));
            arguments.push(Argument::Place(list));
        }
        let mut added = Vec::new();
        for &local in outside.added.keys() {
            added.push(self.slot_of(local));
            slots[local.0 as usize].is_view = true;
            parameters.push((Slot(local.0), Mode::Change));
        }
        let round = match rounds {
            Rounds::Count(local) => Slot(local.0),
            Rounds::Items(..) => {
                let is_view = false;
                slots.push(SlotInfo { ty, is_view });
                Slot(slots.len() as u32 - 1)
            }
        };
        parameters.push((round, Mode::Look));

        let mut inner = Lowering::new(self.body, self.frees, self.types, self.shared, slots);
        if let Rounds::Items(_, at, item) = rounds {
            let list = Slot(round.0 - 1);
            inner.round_of(list, round, at, item);
        }
        let next = inner.new_block();
        let after = inner.new_block();
        inner.loop_body(block, next, after);
        inner.end(End::Jump(next));
        inner.current = next;
        inner.end(End::Return(None));
        let function = inner.finished(parameters, Types::NOTHING);

        self.shared.rounds[number] = Some(function);
        self.push(Instruction::Parallel {
            number: number as u32,
            function: FunctionId((self.shared.first_round + number) as u32),
            first,
            last,
            ty,
            arguments,
            added,
        });
    }

    /// Finds the item for a round, whose numbers start at 1.
    fn round_of(&mut self, list: Slot, round: Slot, at: Option<Local>, item: Local) {
        let number = self.load(round);
        let to = self.value();
        self.push(Instruction::WholeMath {
            to,
            math: Math::Subtract,
            ty: Types::INT,
            left: number,
            right: Operand::Whole(1),
            overflow: None,
            zero: None,
            never_negative: false,
        });
        let position = Operand::Value(to);
        if let Some(at) = at {
            let to = self.slot_of(at);
            self.push(Instruction::Store {
                to,
                value: position,
            });
        }
        let slot = self.item(list, position, Types::INT, None);
        self.name_item(item, slot);
    }

    /// `for temp in temps`, or `for i, temp in temps`
    fn for_each(
        &mut self,
        at: Option<Local>,
        item: Option<Local>,
        list: &typed::Expression,
        body: &typed::Block,
    ) {
        let mut temporaries = Vec::new();
        let list = self.borrow(list, &mut temporaries);
        let next = self.new_block();
        let done = self.new_block();
        let after = self.new_block();
        if self.types.key(self.type_of(list)).is_some() {
            self.each_entry(at, item, list, body, [next, done, after]);
            self.loop_done(body, done, after);
            self.done(temporaries);
            return;
        }
        let local = item.expect("lists and texts have items");
        if self.type_of(list) == Types::TEXT {
            self.each_letter(at, local, list, body, [next, done, after]);
            self.loop_done(body, done, after);
            self.done(temporaries);
            return;
        }
        self.each_item(list, 0, next, done, |lowering, item, position| {
            if let Some(at) = at {
                let to = lowering.slot_of(at);
                let value = position;
                lowering.push(Instruction::Store { to, value });
            }
            lowering.name_item(local, item);
            lowering.loop_body(body, next, after);
        });
        self.loop_done(body, done, after);
        self.done(temporaries);
    }

    /// `for letter in word`, with blocks for the next round, for the end of the
    /// text, and for after the loop.
    fn each_letter(
        &mut self,
        counts: Option<Local>,
        local: Local,
        text: Slot,
        body: &typed::Block,
        [next, done, after]: [BlockId; 3],
    ) {
        let at = self.temporary(Types::INT);
        self.push(Instruction::Store {
            to: at,
            value: Operand::Whole(0),
        });
        let counter = counts.map(|counts| (counts, self.temporary(Types::INT)));
        if let Some((_, counter)) = counter {
            let value = Operand::Whole(0);
            self.push(Instruction::Store { to: counter, value });
        }
        let letter = self.temporary(Types::TEXT);
        self.places[local.0 as usize] = letter;
        let inside = self.new_block();
        self.end(End::Jump(next));

        self.current = next;
        let to = self.value();
        self.push(Instruction::NextLetter {
            to,
            text,
            at,
            letter,
        });
        self.end(End::Branch {
            condition: Operand::Value(to),
            yes: inside,
            no: done,
        });

        self.current = inside;
        if let Some((counts, counter)) = counter {
            let value = self.load(counter);
            let to = self.slot_of(counts);
            self.push(Instruction::Store { to, value });
            self.count_up(counter, Types::INT, value);
        }
        self.loop_body(body, next, after);
        self.end(End::Jump(next));
        self.current = done;
        if let Some((_, counter)) = counter {
            self.moved_out(counter);
        }
        self.moved_out(letter);
        self.moved_out(at);
    }

    /// `for name, price in prices`, or a loop over a set.
    fn each_entry(
        &mut self,
        at: Option<Local>,
        item: Option<Local>,
        map: Slot,
        body: &typed::Block,
        [next, done, after]: [BlockId; 3],
    ) {
        let is_map = matches!(self.types.get(self.type_of(map)), Type::Map(..));
        let key_type = self.types.key(self.type_of(map)).expect("it has keys");
        let (key_name, value_name) = match is_map {
            true => (at, item),
            false => (item, None),
        };
        let place = self.temporary(Types::INT);
        let value = Operand::Whole(0);
        self.push(Instruction::Store { to: place, value });
        // Two names for a set are for the position and the value.
        let counts = at.filter(|_| !is_map);
        let counter = counts.map(|counts| (counts, self.temporary(Types::INT)));
        if let Some((_, counter)) = counter {
            self.push(Instruction::Store { to: counter, value });
        }
        let inside = self.new_block();
        self.end(End::Jump(next));

        self.current = next;
        let key = self.view(key_type);
        let value = value_name.map(|name| {
            let Type::Map(_, value) = self.types.get(self.type_of(map)) else {
                unreachable!("only maps have values");
            };
            (name, self.view(value))
        });
        let to = self.value();
        self.push(Instruction::NextEntry {
            to,
            map,
            at: place,
            key,
            value: value.map(|(_, slot)| slot),
        });
        self.end(End::Branch {
            condition: Operand::Value(to),
            yes: inside,
            no: done,
        });

        self.current = inside;
        if let Some((counts, counter)) = counter {
            let value = self.load(counter);
            let to = self.slot_of(counts);
            self.push(Instruction::Store { to, value });
            self.count_up(counter, Types::INT, value);
        }
        for (name, slot) in key_name.map(|name| (name, key)).into_iter().chain(value) {
            self.name_item(name, slot);
        }
        self.loop_body(body, next, after);
        self.end(End::Jump(next));
        self.current = done;
        if let Some((_, counter)) = counter {
            self.moved_out(counter);
        }
        self.moved_out(place);
    }

    /// Gives a loop's name what is in this place. What goes through a list or a
    /// map can't change it, so nothing in it moves.
    fn name_item(&mut self, name: Local, item: Slot) {
        if self.types.is_single(self.type_of(item)) {
            let value = self.load(item);
            let to = self.slot_of(name);
            self.push(Instruction::Store { to, value });
        } else {
            self.places[name.0 as usize] = item;
        }
    }

    /// Runs `inner` with each item of a list from position `first` on. It can
    /// jump to `next` or `after`.
    fn each_item(
        &mut self,
        list: Slot,
        first: i128,
        next: BlockId,
        after: BlockId,
        inner: impl FnOnce(&mut Self, Slot, Operand),
    ) {
        let count = self.count(list);
        let counter = self.temporary(Types::INT);
        self.push(Instruction::Store {
            to: counter,
            value: Operand::Whole(first),
        });
        let check = self.new_block();
        let inside = self.new_block();
        self.end(End::Jump(check));

        self.current = check;
        let position = self.load(counter);
        let condition = self.compare(Compare::Less, Types::INT, position, count);
        self.end(End::Branch {
            condition,
            yes: inside,
            no: after,
        });

        self.current = inside;
        let item = self.item(list, position, Types::INT, None);
        inner(self, item, position);
        self.end(End::Jump(next));

        self.current = next;
        let position = self.load(counter);
        self.count_up(counter, Types::INT, position);
        self.end(End::Jump(check));
        self.current = after;
        self.moved_out(counter);
    }

    /// Puts a new value in a place that may have an old one. The new value may
    /// use it, so that is complete before the old one goes.
    fn replace(
        &mut self,
        store: typed::StoreId,
        value: &typed::Expression,
        place: impl FnOnce(&mut Self) -> Slot,
    ) {
        if self.types.is_single(value.ty) {
            let value = self.expression(value);
            let to = place(self);
            self.push(Instruction::Store { to, value });
            return;
        }
        let from = self.temporary(value.ty);
        self.build(from, value);
        let to = place(self);
        match self.frees.before_store.get(&store) {
            Some(left) => self.free_places(left),
            None => self.free(to),
        }
        self.push(Instruction::Move { to, from });
        self.moved_out(from);
    }

    fn add(&mut self, list: &typed::Expression, value: &typed::Expression) {
        if self.types.key(list.ty).is_some() {
            let item = self.temporary(value.ty);
            match self.types.is_single(value.ty) {
                true => {
                    let value = self.expression(value);
                    self.push(Instruction::Store { to: item, value });
                }
                false => self.build(item, value),
            }
            let mut temporaries = Vec::new();
            let (slot, steps) = self.steps(list, &mut temporaries);
            let set = self.reach(slot, steps);
            self.push(Instruction::SetAdd { set, item });
            self.moved_out(item);
            self.done(temporaries);
            return;
        }
        let single = self.types.is_single(value.ty);
        let item = match single {
            true => Ok(self.expression(value)),
            false => {
                // Growing can move the items, and the value may use one.
                let slot = self.temporary(value.ty);
                self.build(slot, value);
                Err(slot)
            }
        };
        let mut temporaries = Vec::new();
        let (slot, steps) = self.steps(list, &mut temporaries);
        let list = self.reach(slot, steps);
        let to = self.view(value.ty);
        self.push(Instruction::ListAdd { to, list });
        match item {
            Ok(value) => self.push(Instruction::Store { to, value }),
            Err(from) => {
                self.push(Instruction::Move { to, from });
                self.moved_out(from);
            }
        }
        self.done(temporaries);
    }

    /// The list that an item is taken out of, and where the item is.
    fn found(
        &mut self,
        item: &typed::Expression,
        temporaries: &mut Vec<Temporary>,
    ) -> (Slot, Slot) {
        let (slot, mut steps) = self.steps(item, temporaries);
        let at = steps.pop();
        let list = self.reach(slot, steps);
        let item = self.reach(list, at.into_iter().collect());
        (list, item)
    }

    // Places

    fn is_there(&mut self, maybe: Slot) -> Operand {
        let to = self.value();
        self.push(Instruction::IsThere { to, maybe });
        Operand::Value(to)
    }

    fn inside(&mut self, maybe: Slot) -> Slot {
        let ty = self.types.inside(self.type_of(maybe));
        let to = self.view(ty.expect("only this may be missing"));
        self.push(Instruction::Inside { to, maybe });
        to
    }

    /// Where a value of type `ty` goes in a slot that has none yet. The slot can
    /// be for a value of that type that may be missing.
    fn room_for(&mut self, ty: TypeId, slot: Slot) -> Slot {
        if self.types.inside(self.type_of(slot)) != Some(ty) {
            return slot;
        }
        self.push(Instruction::SetThere {
            maybe: slot,
            there: true,
        });
        self.inside(slot)
    }

    fn field(&mut self, thing: Slot, field: u32) -> Slot {
        self.found_field(thing, field, false)
    }

    /// Where the value of a field goes in a thing that is being made.
    fn new_field(&mut self, thing: Slot, field: u32) -> Slot {
        self.found_field(thing, field, true)
    }

    fn found_field(&mut self, thing: Slot, field: u32, is_new: bool) -> Slot {
        let (from, apart) = self.place_of_field(thing, field);
        let Some(ty) = apart else {
            return from;
        };
        let to = self.view(ty);
        self.push(Instruction::Apart { to, from, is_new });
        to
    }

    /// What is in the thing itself for a field, and the type of its value if that
    /// is apart.
    fn place_of_field(&mut self, thing: Slot, field: u32) -> (Slot, Option<TypeId>) {
        let info = &self.types.fields(self.slots[thing.0 as usize].ty)[field as usize];
        let to = self.view(info.kept());
        self.push(Instruction::Field { to, thing, field });
        (to, info.apart.map(|_| info.ty))
    }

    fn item(
        &mut self,
        list: Slot,
        position: Operand,
        position_ty: TypeId,
        outside: Option<StopId>,
    ) -> Slot {
        let ty = self.types.item(self.slots[list.0 as usize].ty);
        let to = self.view(ty.expect("only lists have items"));
        self.push(Instruction::Item {
            to,
            list,
            position,
            position_ty,
            outside,
        });
        to
    }

    fn checked_item(
        &mut self,
        list: Slot,
        position: Operand,
        position_ty: TypeId,
        span: Span,
    ) -> Slot {
        let outside = self.stop(StopReason::NotInList, span);
        self.item(list, position, position_ty, Some(outside))
    }

    fn count(&mut self, list: Slot) -> Operand {
        let to = self.value();
        self.push(Instruction::ListCount { to, list });
        Operand::Value(to)
    }

    /// Works out the positions in a place that will change. Finding the place
    /// waits until the new value is ready.
    fn steps(
        &mut self,
        place: &typed::Expression,
        temporaries: &mut Vec<Temporary>,
    ) -> (Slot, Vec<Step>) {
        match &place.kind {
            ExpressionKind::Local(local) => (self.slot_of(*local), Vec::new()),
            ExpressionKind::Field(inner, field) => {
                let (slot, mut steps) = self.steps(inner, temporaries);
                steps.push(Step::Field(*field));
                (slot, steps)
            }
            ExpressionKind::Inside(inner) => {
                let (slot, mut steps) = self.steps(inner, temporaries);
                steps.push(Step::Inside);
                (slot, steps)
            }
            ExpressionKind::Item(inner, position) => {
                let (slot, mut steps) = self.steps(inner, temporaries);
                steps.push(Step::Item {
                    position: self.expression(position),
                    position_ty: position.ty,
                    span: place.span,
                });
                (slot, steps)
            }
            ExpressionKind::Entry(inner, key) => {
                let (slot, mut steps) = self.steps(inner, temporaries);
                steps.push(Step::Entry(self.key(key, temporaries)));
                (slot, steps)
            }
            _ => unreachable!("the type checker allows only names and parts of them"),
        }
    }

    fn reach(&mut self, slot: Slot, steps: Vec<Step>) -> Slot {
        steps.into_iter().fold(slot, |slot, step| match step {
            Step::Field(field) => self.field(slot, field),
            Step::Inside => self.inside(slot),
            Step::Entry(key) => self.entry(slot, key),
            Step::Item {
                position,
                position_ty,
                span,
            } => self.checked_item(slot, position, position_ty, span),
        })
    }

    /// Where a value is, to look at it. A new value goes in one of the
    /// `temporaries`, which are freed after the use.
    fn borrow(&mut self, value: &typed::Expression, temporaries: &mut Vec<Temporary>) -> Slot {
        match &value.kind {
            ExpressionKind::Local(local) => self.slot_of(*local),
            ExpressionKind::Field(thing, field) => {
                let thing = self.borrow(thing, temporaries);
                self.field(thing, *field)
            }
            ExpressionKind::Item(list, position) => {
                let list = self.borrow(list, temporaries);
                let at = self.expression(position);
                self.checked_item(list, at, position.ty, value.span)
            }
            ExpressionKind::Entry(map, key) => {
                let map = self.borrow(map, temporaries);
                // Once the entry is found, nothing needs the key.
                let mut own = Vec::new();
                let key = self.key(key, &mut own);
                let entry = self.entry(map, key);
                self.done(own);
                if self.needed == Some(std::ptr::from_ref(value)) {
                    self.found = Some((entry, self.current));
                }
                entry
            }
            ExpressionKind::Inside(maybe) => {
                let maybe = self.borrow(maybe, temporaries);
                self.inside(maybe)
            }
            ExpressionKind::There(_) | ExpressionKind::Otherwise(_)
                if !self.types.copies_freely(value.ty) =>
            {
                let slot = self.temporary(value.ty);
                let is_new = self.temporary(Types::BOOL);
                self.put(slot, value, How::Lend(is_new));
                temporaries.push(Temporary {
                    slot,
                    is_new: Some(is_new),
                });
                slot
            }
            _ => self.new_value(value, temporaries),
        }
    }

    fn new_value(&mut self, value: &typed::Expression, temporaries: &mut Vec<Temporary>) -> Slot {
        let slot = self.temporary(value.ty);
        if self.types.is_single(value.ty) {
            let value = self.expression(value);
            self.push(Instruction::Store { to: slot, value });
        } else {
            self.build(slot, value);
        }
        temporaries.push(Temporary { slot, is_new: None });
        slot
    }

    /// A value to look something up with, which has to be in a slot.
    fn key(&mut self, value: &typed::Expression, temporaries: &mut Vec<Temporary>) -> Slot {
        match self.types.is_single(value.ty) {
            true => self.new_value(value, temporaries),
            false => self.borrow(value, temporaries),
        }
    }

    fn entry(&mut self, map: Slot, key: Slot) -> Slot {
        let Type::Map(_, value) = self.types.get(self.type_of(map)) else {
            unreachable!("only maps have entries");
        };
        let ty = self.types.known_maybe(value);
        let to = self.view(ty);
        self.push(Instruction::Entry { to, map, key });
        to
    }

    // Values

    fn branch(&mut self, condition: &typed::Expression, yes: BlockId, no: BlockId) {
        let condition = self.expression(condition);
        self.end(End::Branch { condition, yes, no });
    }

    fn load(&mut self, from: Slot) -> Operand {
        let to = self.value();
        self.push(Instruction::Load { to, from });
        Operand::Value(to)
    }

    fn compare(&mut self, compare: Compare, ty: TypeId, left: Operand, right: Operand) -> Operand {
        let to = self.value();
        self.push(Instruction::Compare {
            to,
            compare,
            ty,
            left,
            right,
        });
        Operand::Value(to)
    }

    fn decimal_math(&mut self, math: Math, ty: TypeId, left: Operand, right: Operand) -> Operand {
        let to = self.value();
        self.push(Instruction::DecimalMath {
            to,
            math,
            ty,
            left,
            right,
        });
        Operand::Value(to)
    }

    /// A number or a `Bool`.
    fn expression(&mut self, expression: &typed::Expression) -> Operand {
        let ty = expression.ty;
        match &expression.kind {
            ExpressionKind::Whole(n) => Operand::Whole(*n),
            ExpressionKind::Decimal(n) => Operand::Decimal(*n),
            ExpressionKind::Bool(value) => Operand::Bool(*value),
            ExpressionKind::Local(_)
            | ExpressionKind::Field(..)
            | ExpressionKind::Item(..)
            | ExpressionKind::Entry(..)
            | ExpressionKind::Inside(_) => {
                let mut temporaries = Vec::new();
                let slot = self.borrow(expression, &mut temporaries);
                let value = self.load(slot);
                self.done(temporaries);
                value
            }
            ExpressionKind::Copy(value) | ExpressionKind::Give(value) => self.expression(value),
            ExpressionKind::Convert(value) => {
                let from = self.expression(value);
                self.convert(from, value.ty, ty, expression.span)
            }
            ExpressionKind::Negate(value) => {
                let from = self.expression(value);
                if self.types.is_whole(ty) {
                    return self.whole_math(
                        Math::Subtract,
                        ty,
                        Operand::Whole(0),
                        from,
                        expression.span,
                    );
                }
                let to = self.value();
                self.push(Instruction::Negate { to, ty, from });
                Operand::Value(to)
            }
            ExpressionKind::Not(value) => {
                let from = self.expression(value);
                self.not(from)
            }
            ExpressionKind::Math(math, left, right) => {
                let left = self.expression(left);
                let right = self.expression(right);
                match self.types.is_whole(ty) {
                    true => self.whole_math(*math, ty, left, right, expression.span),
                    false => self.decimal_math(*math, ty, left, right),
                }
            }
            ExpressionKind::Compare(compare, left, right) => {
                if self.types.is_single(left.ty) {
                    let ty = left.ty;
                    let left = self.expression(left);
                    let right = self.expression(right);
                    return self.compare(*compare, ty, left, right);
                }
                self.compare_parts(*compare, left, right)
            }
            ExpressionKind::IsIn(wanted, within) => {
                let mut temporaries = Vec::new();
                let wanted = self.key(wanted, &mut temporaries);
                let within = self.borrow(within, &mut temporaries);
                let to = self.value();
                self.push(Instruction::IsIn { to, wanted, within });
                self.done(temporaries);
                Operand::Value(to)
            }
            ExpressionKind::And(left, right) => self.either_side(left, right, false),
            ExpressionKind::Or(left, right) => self.either_side(left, right, true),
            ExpressionKind::BuiltIn(BuiltIn::Root, value) => {
                let from = self.expression(value);
                let to = self.value();
                self.push(Instruction::Root { to, ty, from });
                Operand::Value(to)
            }
            ExpressionKind::BuiltIn(function, list) if is_written_out(list) => {
                self.over_items(*function, list, ty, expression.span)
            }
            ExpressionKind::BuiltIn(function, list) => {
                let mut temporaries = Vec::new();
                let slot = self.borrow(list, &mut temporaries);
                let result = self.over_list(*function, slot, ty, expression.span);
                self.done(temporaries);
                result
            }
            ExpressionKind::Remove(item) => {
                let mut temporaries = Vec::new();
                let (list, item) = self.found(item, &mut temporaries);
                let value = self.load(item);
                self.push(Instruction::ListClose { list, item });
                self.done(temporaries);
                value
            }
            ExpressionKind::Call(..) | ExpressionKind::CallValue(..) => self
                .call(expression, Vec::new(), false)
                .expect("the type checker made sure there is a result"),
            ExpressionKind::Otherwise(otherwise) => {
                let slot = self.temporary(ty);
                self.otherwise(Some(slot), otherwise, How::New);
                let value = self.load(slot);
                self.moved_out(slot);
                value
            }
            ExpressionKind::Function(instance) => {
                let to = self.value();
                let function = function_of(*instance);
                self.push(Instruction::FunctionValue { to, function, ty });
                Operand::Value(to)
            }
            ExpressionKind::IsTest(number) => {
                let to = self.value();
                let number = Operand::Whole(i128::from(*number));
                self.push(Instruction::CallForeign {
                    to: Some((to, Types::BOOL)),
                    into: Vec::new(),
                    function: "flowt_is_test".into(),
                    arguments: vec![Argument::Value(number, Types::INT)],
                });
                Operand::Value(to)
            }
            ExpressionKind::IsShape(value, shapes) => {
                let mut temporaries = Vec::new();
                let slot = self.borrow(value, &mut temporaries);
                let is_shape = self.is_shape(slot, shapes.clone());
                self.done(temporaries);
                is_shape
            }
            ExpressionKind::IsThere(value) if self.types.is_single(value.ty) => {
                self.expression(value);
                Operand::Bool(true)
            }
            ExpressionKind::IsThere(value) => {
                let mut temporaries = Vec::new();
                let slot = self.borrow(value, &mut temporaries);
                // The same code can run with a value that is always there.
                let is_there = match self.types.inside(value.ty) {
                    Some(_) => self.is_there(slot),
                    None => Operand::Bool(true),
                };
                self.done(temporaries);
                is_there
            }
            ExpressionKind::Text(_)
            | ExpressionKind::Nothing
            | ExpressionKind::There(_)
            | ExpressionKind::HandOver(_)
            | ExpressionKind::List(_)
            | ExpressionKind::Map(_)
            | ExpressionKind::Set(_)
            | ExpressionKind::Thing(_)
            | ExpressionKind::Shape(..)
            | ExpressionKind::Unknown => {
                unreachable!("values made of parts and errors never reach here")
            }
        }
    }

    fn not(&mut self, from: Operand) -> Operand {
        let to = self.value();
        self.push(Instruction::Not { to, from });
        Operand::Value(to)
    }

    fn convert(&mut self, from: Operand, from_ty: TypeId, ty: TypeId, span: Span) -> Operand {
        let always_fits = match (self.types.range(from_ty), self.types.range(ty)) {
            (Some(from), Some(to)) => to.0 <= from.0 && from.1 <= to.1,
            (None, Some(_)) => false,
            (Some(_), None) => true,
            (None, None) => ty == Types::FLOAT,
        };
        let too_large = (!always_fits).then(|| self.stop(StopReason::DoesNotFit(ty), span));
        let to = self.value();
        self.push(Instruction::Convert {
            to,
            ty,
            from,
            from_ty,
            too_large,
        });
        Operand::Value(to)
    }

    /// `value otherwise instead`, in a slot unless there is no value.
    fn otherwise(&mut self, to: Option<Slot>, otherwise: &typed::Otherwise, how: How) {
        let value = &otherwise.value;
        let missing = self.new_block();
        let after = self.new_block();
        if let Some(problem) = otherwise.problem {
            let mut into: Vec<Slot> = to.into_iter().collect();
            if let Some(slot) = into.first_mut() {
                *slot = self.room_for(value.ty, *slot);
            }
            into.push(self.slot_of(problem));
            let failed = self.call(value, into, true);
            let there = self.new_block();
            self.end(End::Branch {
                condition: failed.expect("it says whether it failed"),
                yes: missing,
                no: there,
            });
            self.current = there;
            self.lent(how, false);
            if let (How::Drop, Some(slot)) = (how, to) {
                self.free(slot);
            }
        } else {
            let to = to.expect("a value that may be missing has a place to go");
            let inner = self.types.present(value.ty);
            let is_name = value.is_place() && root(value).is_some();
            let (from, temporary) = match &value.kind {
                ExpressionKind::Give(given) => (self.given(given), None),
                _ if is_name => (self.given(value), None),
                _ => {
                    let slot = self.temporary(value.ty);
                    self.put(slot, value, how);
                    (slot, Some(slot))
                }
            };
            self.when_there(from, missing);
            if temporary.is_none() {
                self.lent(how, is_name);
            }
            let from = self.inside(from);
            let to = self.room_for(inner, to);
            self.push(match how {
                How::New if is_name => Instruction::Copy { to, from },
                _ => Instruction::Move { to, from },
            });
            temporary.into_iter().for_each(|slot| self.moved_out(slot));
        }
        let (typed::Instead::Value(id, _) | typed::Instead::Block(typed::Block { id, .. })) =
            &otherwise.instead;
        self.free_places(&self.frees.at_skip[id]);
        self.end(End::Jump(after));

        self.current = missing;
        match &otherwise.instead {
            typed::Instead::Value(id, value) => {
                self.put(to.expect("there is a value"), value, how);
                self.free_places(&self.frees.at_end[id]);
            }
            typed::Instead::Block(block) => self.block(block),
        }
        self.end(End::Jump(after));
        self.current = after;
    }

    /// Remembers whether a value that is lent still belongs to a name.
    fn lent(&mut self, how: How, is_name: bool) {
        if let How::Lend(is_new) = how {
            self.push(Instruction::Store {
                to: is_new,
                value: Operand::Bool(!is_name),
            });
        }
    }

    /// Calls a function. What it doesn't return as a value goes `into` slots.
    fn call(
        &mut self,
        call: &typed::Expression,
        into: Vec<Slot>,
        can_fail: bool,
    ) -> Option<Operand> {
        let (function, arguments) = match &call.kind {
            ExpressionKind::Call(instance, arguments) => (Err(*instance), arguments),
            ExpressionKind::CallValue(function, arguments) => {
                (Ok((self.expression(function), function.ty)), arguments)
            }
            _ => unreachable!("only calls are passed here"),
        };
        let changed: Vec<Local> = arguments
            .iter()
            .filter(|argument| argument.mode == Mode::Change)
            .filter_map(|argument| root(&argument.value))
            .collect();
        let mut lowered = Vec::new();
        let mut temporaries = Vec::new();
        let mut taken = Vec::new();
        for typed::Argument { mode, value } in arguments {
            if *mode != Mode::Change && self.types.is_single(value.ty) {
                lowered.push(Argument::Value(self.expression(value), value.ty));
                continue;
            }
            lowered.push(Argument::Place(match (mode, &value.kind) {
                (Mode::Take, ExpressionKind::Give(given)) => self.given(given),
                (Mode::Take, _) => {
                    let slot = self.temporary(value.ty);
                    self.build(slot, value);
                    taken.push(slot);
                    slot
                }
                // What is copied freely has to stay the same while the
                // original changes.
                (Mode::Look, _)
                    if value.is_place()
                        && self.types.copies_freely(value.ty)
                        && root(value).is_some_and(|root| changed.contains(&root)) =>
                {
                    let slot = self.temporary(value.ty);
                    self.build(slot, value);
                    temporaries.push(Temporary { slot, is_new: None });
                    slot
                }
                _ => self.borrow(value, &mut temporaries),
            }));
        }
        let has_value = can_fail || (into.is_empty() && call.ty != Types::NOTHING);
        let to = has_value.then(|| self.value());
        let arguments = lowered;
        self.push(match function {
            Err(instance) => Instruction::Call {
                to,
                into,
                function: function_of(instance),
                arguments,
            },
            Ok((function, ty)) => Instruction::CallValue {
                to,
                into,
                function,
                ty,
                result: match has_value {
                    true if can_fail => Types::BOOL,
                    true => call.ty,
                    false => Types::NOTHING,
                },
                arguments,
            },
        });
        self.done(temporaries);
        self.spare.extend(taken);
        to.map(Operand::Value)
    }

    fn whole_math(
        &mut self,
        math: Math,
        ty: TypeId,
        left: Operand,
        right: Operand,
        span: Span,
    ) -> Operand {
        let overflow = self.stop(StopReason::Overflow(ty), span);
        let zero = matches!(math, Math::WholeDivide | Math::Remainder)
            .then(|| self.stop(StopReason::DivideByZero(math), span));
        let to = self.value();
        self.push(Instruction::WholeMath {
            to,
            math,
            ty,
            left,
            right,
            overflow: Some(overflow),
            zero,
            never_negative: false,
        });
        Operand::Value(to)
    }

    /// `and` and `or`: the right side only runs if the left side isn't already
    /// the answer.
    fn either_side(
        &mut self,
        left: &typed::Expression,
        right: &typed::Expression,
        answer: bool,
    ) -> Operand {
        let more = self.new_block();
        let after = self.new_block();
        let left = self.expression(left);
        let result = self.temporary(Types::BOOL);
        self.push(Instruction::Store {
            to: result,
            value: left,
        });
        let (yes, no) = match answer {
            true => (after, more),
            false => (more, after),
        };
        self.end(End::Branch {
            condition: left,
            yes,
            no,
        });
        self.current = more;
        let right = self.expression(right);
        self.push(Instruction::Store {
            to: result,
            value: right,
        });
        self.end(End::Jump(after));
        self.current = after;
        let value = self.load(result);
        self.moved_out(result);
        value
    }

    // Built-in functions on lists

    /// The same as `over_list` for a list that is written out, such as
    /// `smallest of [a, b]`. That needs no list.
    fn over_items(
        &mut self,
        function: BuiltIn,
        list: &typed::Expression,
        ty: TypeId,
        span: Span,
    ) -> Operand {
        let ExpressionKind::List(items) = &list.kind else {
            unreachable!("the caller checked");
        };
        let item_ty = items[0].ty;
        // All of them are worked out before the math starts, as in a list.
        let mut slots = Vec::new();
        for item in items {
            let value = self.expression(item);
            let to = self.temporary(item_ty);
            self.push(Instruction::Store { to, value });
            slots.push(to);
        }
        let count = Operand::Whole(items.len() as i128);
        if function == BuiltIn::Count {
            slots.into_iter().for_each(|slot| self.moved_out(slot));
            return count;
        }
        let adds = matches!(function, BuiltIn::Sum | BuiltIn::Average);
        let result = self.temporary(ty);
        let mut first = self.load(slots[0]);
        if adds && item_ty != ty {
            first = self.convert(first, item_ty, ty, span);
        }
        if adds && self.types.is_decimal(ty) {
            // The sum of a list starts at 0.0, which matters for -0.0.
            first = self.decimal_math(Math::Add, ty, Operand::Decimal(0.0), first);
        }
        let to = result;
        self.push(Instruction::Store { to, value: first });
        for slot in &slots[1..] {
            let mut value = self.load(*slot);
            let so_far = self.load(result);
            let next = self.new_block();
            if adds {
                if item_ty != ty {
                    value = self.convert(value, item_ty, ty, span);
                }
                value = match self.types.is_whole(ty) {
                    true => self.whole_math(Math::Add, ty, so_far, value, span),
                    false => self.decimal_math(Math::Add, ty, so_far, value),
                };
            } else {
                self.keep_better(function, ty, so_far, value, next);
            }
            self.push(Instruction::Store { to, value });
            self.end(End::Jump(next));
            self.current = next;
        }
        let mut value = self.load(result);
        self.moved_out(result);
        slots.into_iter().for_each(|slot| self.moved_out(slot));
        if function == BuiltIn::Average {
            let count = self.convert(count, Types::INT, ty, span);
            value = self.decimal_math(Math::Divide, ty, value, count);
        }
        value
    }

    fn over_list(&mut self, function: BuiltIn, list: Slot, ty: TypeId, span: Span) -> Operand {
        let count = self.count(list);
        if function == BuiltIn::Count {
            return count;
        }
        if function != BuiltIn::Sum {
            let condition = self.compare(Compare::Is, Types::INT, count, Operand::Whole(0));
            let stop = self.stop(StopReason::EmptyList(function), span);
            self.push(Instruction::StopIf { condition, stop });
        }
        let result = self.temporary(ty);
        let adds = matches!(function, BuiltIn::Sum | BuiltIn::Average);
        let start = match adds {
            true if self.types.is_whole(ty) => Operand::Whole(0),
            true => Operand::Decimal(0.0),
            // The first item is the best one so far.
            false => {
                let first = self.item(list, Operand::Whole(0), Types::INT, None);
                self.load(first)
            }
        };
        self.push(Instruction::Store {
            to: result,
            value: start,
        });
        let next = self.new_block();
        let after = self.new_block();
        self.each_item(list, i128::from(!adds), next, after, |lowering, item, _| {
            let item_ty = lowering.slots[item.0 as usize].ty;
            let mut value = lowering.load(item);
            let so_far = lowering.load(result);
            if adds {
                if item_ty != ty {
                    value = lowering.convert(value, item_ty, ty, span);
                }
                value = match lowering.types.is_whole(ty) {
                    true => lowering.whole_math(Math::Add, ty, so_far, value, span),
                    false => lowering.decimal_math(Math::Add, ty, so_far, value),
                };
            } else {
                lowering.keep_better(function, ty, so_far, value, next);
            }
            lowering.push(Instruction::Store { to: result, value });
        });
        let mut value = self.load(result);
        self.moved_out(result);
        if function == BuiltIn::Average {
            let count = self.convert(count, Types::INT, ty, span);
            value = self.decimal_math(Math::Divide, ty, value, count);
        }
        value
    }

    /// Goes on only if `value` takes the place of `so_far`, and to `next` if
    /// not. A `nan` always does, and nothing takes its place, because no
    /// comparison with it is true.
    fn keep_better(
        &mut self,
        function: BuiltIn,
        ty: TypeId,
        so_far: Operand,
        value: Operand,
        next: BlockId,
    ) {
        let take = self.new_block();
        if self.types.is_decimal(ty) {
            let number = self.new_block();
            let condition = self.compare(Compare::Is, ty, value, value);
            self.end(End::Branch {
                condition,
                yes: number,
                no: take,
            });
            self.current = number;
        }
        let compare = match function {
            BuiltIn::Smallest => Compare::Less,
            _ => Compare::Greater,
        };
        let condition = self.compare(compare, ty, value, so_far);
        self.end(End::Branch {
            condition,
            yes: take,
            no: next,
        });
        self.current = take;
    }

    // Values made of parts: text, lists and things

    fn compare_parts(
        &mut self,
        compare: Compare,
        left: &typed::Expression,
        right: &typed::Expression,
    ) -> Operand {
        let mut temporaries = Vec::new();
        let left = self.borrow(left, &mut temporaries);
        let right = self.borrow(right, &mut temporaries);
        let to = self.value();
        if !matches!(compare, Compare::Is | Compare::IsNot) {
            self.push(Instruction::Order { to, left, right });
            self.done(temporaries);
            return self.compare(compare, Types::INT, Operand::Value(to), Operand::Whole(0));
        }
        self.push(Instruction::Equal { to, left, right });
        self.done(temporaries);
        match compare {
            Compare::Is => Operand::Value(to),
            _ => self.not(Operand::Value(to)),
        }
    }

    /// Brings a value to a slot that has none yet.
    fn put(&mut self, to: Slot, value: &typed::Expression, how: How) {
        let is_name =
            value.is_place() && root(value).is_some() && !self.types.copies_freely(value.ty);
        match (&value.kind, how) {
            (ExpressionKind::There(inner), _) => {
                let to = self.room_for(inner.ty, to);
                self.put(to, inner, how);
            }
            (ExpressionKind::Otherwise(otherwise), _) => self.otherwise(Some(to), otherwise, how),
            (_, How::Move | How::Lend(_)) if is_name => {
                self.move_out(to, value);
                self.lent(how, true);
            }
            _ => {
                self.build(to, value);
                self.lent(how, false);
            }
        }
    }

    /// Makes a value in a slot that has none yet.
    fn build(&mut self, to: Slot, value: &typed::Expression) {
        if self.types.is_single(value.ty) {
            let value = self.expression(value);
            self.push(Instruction::Store { to, value });
            return;
        }
        match &value.kind {
            ExpressionKind::Text(pieces) => self.text(to, pieces),
            // A new value needs no copy.
            ExpressionKind::Copy(value) => self.build(to, value),
            ExpressionKind::Give(given) => self.move_out(to, given),
            ExpressionKind::HandOver(local) => {
                let from = self.slot_of(*local);
                self.push(Instruction::Move { to, from });
            }
            ExpressionKind::Nothing => self.push(Instruction::SetThere {
                maybe: to,
                there: false,
            }),
            ExpressionKind::There(_) | ExpressionKind::Otherwise(_) => {
                self.put(to, value, How::New);
            }
            ExpressionKind::Local(_)
            | ExpressionKind::Field(..)
            | ExpressionKind::Item(..)
            | ExpressionKind::Entry(..)
            | ExpressionKind::Inside(_) => {
                let mut temporaries = Vec::new();
                let from = self.borrow(value, &mut temporaries);
                self.push(Instruction::Copy { to, from });
                self.done(temporaries);
            }
            ExpressionKind::Call(..) | ExpressionKind::CallValue(..) => {
                self.call(value, vec![to], false);
            }
            ExpressionKind::Remove(item) => {
                let mut temporaries = Vec::new();
                let (list, from) = self.found(item, &mut temporaries);
                self.push(Instruction::Move { to, from });
                self.push(Instruction::ListClose { list, item: from });
                self.done(temporaries);
            }
            ExpressionKind::List(items) => {
                if let Some(items) = self.known_items(items) {
                    self.push(Instruction::ListKnown { to, items });
                    return;
                }
                let count = items.len();
                self.push(Instruction::ListMake { to, count });
                for (position, item) in (0..).zip(items) {
                    let slot = self.item(to, Operand::Whole(position), Types::INT, None);
                    self.build(slot, item);
                }
            }
            ExpressionKind::Thing(fields) => {
                for (field, value) in fields {
                    let slot = self.new_field(to, *field);
                    self.build(slot, value);
                }
            }
            ExpressionKind::Map(entries) => {
                self.push(Instruction::MapMake { to });
                for (key, value) in entries {
                    let mut temporaries = Vec::new();
                    let key = self.key(key, &mut temporaries);
                    let from = self.temporary(self.types.known_maybe(value.ty));
                    let place = self.room_for(value.ty, from);
                    match self.types.is_single(value.ty) {
                        true => {
                            let value = self.expression(value);
                            self.push(Instruction::Store { to: place, value });
                        }
                        false => self.build(place, value),
                    }
                    let map = to;
                    let value = from;
                    self.push(Instruction::MapStore { map, key, value });
                    self.moved_out(from);
                    self.done(temporaries);
                }
            }
            ExpressionKind::Set(items) => {
                self.push(Instruction::MapMake { to });
                for item in items {
                    let mut own = Vec::new();
                    let item = self.new_value(item, &mut own);
                    self.push(Instruction::SetAdd { set: to, item });
                    self.moved_out(item);
                }
            }
            ExpressionKind::Shape(shape, fields) => {
                let shape = *shape;
                self.push(Instruction::SetShape { choice: to, shape });
                for (field, value) in fields {
                    let slot = self.new_field(to, *field);
                    self.build(slot, value);
                }
            }
            _ => unreachable!("everything else is a single value"),
        }
    }

    /// The items of a long list, if all of them are written out. Storing each one
    /// would be a step of its own.
    fn known_items(&mut self, items: &[typed::Expression]) -> Option<Vec<Known>> {
        let is_known = |item: &typed::Expression| match &item.kind {
            ExpressionKind::Whole(_) | ExpressionKind::Decimal(_) | ExpressionKind::Bool(_) => true,
            ExpressionKind::Text(pieces) => only_letters(pieces).is_some(),
            _ => false,
        };
        if items.len() <= FEW_ITEMS || !items.iter().all(is_known) {
            return None;
        }
        let known = items.iter().map(|item| match &item.kind {
            ExpressionKind::Text(pieces) => {
                Known::Letters(self.letters(&only_letters(pieces).expect("just checked")))
            }
            _ => Known::Value(self.expression(item)),
        });
        Some(known.collect())
    }

    fn text(&mut self, to: Slot, pieces: &[typed::Piece]) {
        if let Some(letters) = only_letters(pieces) {
            let letters = self.letters(&letters);
            self.push(Instruction::TextLetters { to, letters });
            return;
        }
        let mut temporaries = Vec::new();
        let pieces = self.pieces(pieces, &mut temporaries);
        self.push(Instruction::TextBuild { to, pieces });
        self.done(temporaries);
    }

    /// Works out every piece before any of them is written, so a line that
    /// stops the program prints nothing.
    fn pieces(&mut self, pieces: &[typed::Piece], temporaries: &mut Vec<Temporary>) -> Vec<Piece> {
        let mut lowered = Vec::new();
        for piece in pieces {
            let last = match piece {
                typed::Piece::Letters(letters) => Piece::Letters(self.letters(letters)),
                typed::Piece::Rounded(value, decimals) if self.types.is_whole(value.ty) => {
                    lowered.push(Piece::Value(self.expression(value), value.ty));
                    let point = if *decimals == 0 { "" } else { "." };
                    let zeros = "0".repeat(usize::from(*decimals));
                    Piece::Letters(self.letters(&format!("{point}{zeros}")))
                }
                typed::Piece::Rounded(value, decimals) => {
                    Piece::Rounded(self.expression(value), value.ty, *decimals)
                }
                typed::Piece::Value(value) if self.types.is_pointer(value.ty) => {
                    // What it does can't be shown, so this says what it is.
                    self.expression(value);
                    let name = self.types.name(value.ty).to_string();
                    Piece::Letters(self.letters(&name))
                }
                typed::Piece::Value(value) if self.types.is_single(value.ty) => {
                    Piece::Value(self.expression(value), value.ty)
                }
                typed::Piece::Value(value) if value.ty == Types::TEXT => {
                    Piece::Text(self.borrow(value, temporaries))
                }
                typed::Piece::Value(value) => {
                    let parts = Piece::Parts(self.borrow(value, temporaries));
                    let to = self.temporary(Types::TEXT);
                    let pieces = vec![parts];
                    self.push(Instruction::TextBuild { to, pieces });
                    temporaries.push(Temporary {
                        slot: to,
                        is_new: None,
                    });
                    Piece::Text(to)
                }
            };
            lowered.push(last);
        }
        lowered
    }
}

/// The top level is function 0.
fn function_of(instance: typed::Instance) -> FunctionId {
    FunctionId(instance.0 + 1)
}

/// The name that a place is in, if it is in one.
fn root(value: &typed::Expression) -> Option<Local> {
    match &value.kind {
        ExpressionKind::Local(local) => Some(*local),
        ExpressionKind::Field(inner, _)
        | ExpressionKind::Item(inner, _)
        | ExpressionKind::Entry(inner, _)
        | ExpressionKind::Inside(inner) => root(inner),
        _ => None,
    }
}

/// A list that is written out with no more items than this is a short one.
const FEW_ITEMS: usize = 8;

/// Whether this is a list of numbers that are all written out, and not many.
fn is_written_out(list: &typed::Expression) -> bool {
    matches!(&list.kind, ExpressionKind::List(items) if (1..=FEW_ITEMS).contains(&items.len()))
}

/// The whole text, if it has no values in it.
fn only_letters(pieces: &[typed::Piece]) -> Option<String> {
    let letters = pieces.iter().map(|piece| match piece {
        typed::Piece::Letters(letters) => Some(letters.as_str()),
        typed::Piece::Value(_) | typed::Piece::Rounded(..) => None,
    });
    letters.collect()
}

/// Whether this is a function that looks at a value of any type. The others only
/// get such a value to change it, and then it has a place anyway.
fn writes_any(foreign: &typed::Foreign) -> bool {
    let typed::Foreign::Library(function) = foreign else {
        return false;
    };
    matches!(
        &function[..],
        "flowt_json_write" | "flowt_database_run_with" | "flowt_database_read_with"
    )
}
