//! Puts small functions into the loops that call them, if they have checks
//! for numbers that are too large. There the compiler knows more about their
//! numbers, and [`crate::small_loops`] can remove the checks.

use crate::ir::*;
use crate::small_loops::{can_be_copied, copy_of_stop, has_checks, loops, size_of};
use crate::types::Types;

/// Functions with more instructions than this stay functions.
const MOST_IN_FUNCTION: usize = 60;
/// How many instructions a program can get from this.
const MOST_IN_PROGRAM: usize = 20_000;
/// A function that is now in a loop can call another one, and so on.
const MOST_DEPTH: usize = 4;

/// Returns whether that changed anything.
pub fn inline(program: &mut Program, types: &Types) -> bool {
    let mut room = MOST_IN_PROGRAM;
    let mut changed = false;
    for _ in 0..MOST_DEPTH {
        let has_checks = has_checks(program, types);
        let functions = program.functions.iter().zip(has_checks);
        let small: Vec<Option<Function>> = functions
            .map(|(function, has)| (has && is_small(function)).then(|| function.clone()))
            .collect();
        let mut is_done = true;
        for at in 0..program.functions.len() {
            let mut open: Vec<usize> = loops(&program.functions[at]).concat();
            open.sort_unstable();
            open.dedup();
            while let Some(block) = open.pop() {
                let steps = &program.functions[at].blocks[block].instructions;
                let found = steps.iter().enumerate().find_map(|(step, instruction)| {
                    let Instruction::Call { function, .. } = instruction else {
                        return None;
                    };
                    let called = function.0 as usize;
                    let small = small[called].as_ref().filter(|_| called != at);
                    small.map(|function| (step, function))
                });
                let Some((step, called)) = found else {
                    continue;
                };
                let size = size_of(called, &all_blocks(called));
                if size > room {
                    return changed;
                }
                room -= size;
                open.push(put(program, at, (block, step), called));
                (changed, is_done) = (true, false);
            }
        }
        if is_done {
            break;
        }
    }
    changed
}

fn all_blocks(function: &Function) -> Vec<usize> {
    (0..function.blocks.len()).collect()
}

fn is_small(function: &Function) -> bool {
    let mut steps = function.blocks.iter().flat_map(|block| &block.instructions);
    function.checks_room.is_none()
        && size_of(function, &all_blocks(function)) <= MOST_IN_FUNCTION
        && steps.all(can_be_copied)
        && loops(function).is_empty()
}

/// Replaces a call by the function itself. Returns the block that has what came
/// after the call.
fn put(
    program: &mut Program,
    at: usize,
    (block, step): (usize, usize),
    called: &Function,
) -> usize {
    let Program {
        functions, stops, ..
    } = program;
    let function = &mut functions[at];
    let after = function.blocks.len();
    let first = after + 1;

    let mut rest = function.blocks[block].instructions.split_off(step);
    let Instruction::Call {
        to,
        into,
        arguments,
        ..
    } = rest.remove(0)
    else {
        unreachable!("there is a call here");
    };
    let mut slots = Vec::new();
    for info in &called.slots {
        slots.push(Slot(function.slots.len() as u32));
        function.slots.push(*info);
    }
    for (slot, place) in called.result_slots.iter().zip(into) {
        slots[slot.0 as usize] = place;
    }
    let before = &mut function.blocks[block].instructions;
    for ((slot, _), argument) in called.parameters.iter().zip(arguments) {
        let slot = &mut slots[slot.0 as usize];
        match argument {
            Argument::Value(value, _) => before.push(Instruction::Store { to: *slot, value }),
            Argument::Place(place) => *slot = place,
            Argument::Type { .. } => unreachable!("only functions in C get types"),
        }
    }
    let result = to.map(|to| {
        let from = Slot(function.slots.len() as u32);
        function.slots.push(SlotInfo {
            ty: called.result,
            is_view: false,
        });
        rest.insert(0, Instruction::Load { to, from });
        from
    });
    let end = std::mem::replace(
        &mut function.blocks[block].end,
        End::Jump(BlockId(first as u32)),
    );
    function.blocks.push(Block {
        instructions: rest,
        end,
    });

    let values = function.values;
    function.values += called.values;
    let rename = |operand: &mut Operand| {
        if let Operand::Value(value) = operand {
            value.0 += values;
        }
    };
    let moved = |BlockId(to): BlockId| BlockId(first as u32 + to);
    for block in &called.blocks {
        let mut block = block.clone();
        for instruction in &mut block.instructions {
            instruction.names(&mut |name| match name {
                Name::Made(value) => value.0 += values,
                Name::Used(operand) => rename(operand),
                Name::Found(slot) | Name::Place(slot) => *slot = slots[slot.0 as usize],
                Name::Stop(stop) => *stop = copy_of_stop(stops, *stop),
            });
        }
        block.end = match block.end {
            End::Jump(to) => End::Jump(moved(to)),
            End::Branch {
                mut condition,
                yes,
                no,
            } => {
                rename(&mut condition);
                End::Branch {
                    condition,
                    yes: moved(yes),
                    no: moved(no),
                }
            }
            End::Return(value) => {
                if let (Some(to), Some(mut value)) = (result, value) {
                    rename(&mut value);
                    block.instructions.push(Instruction::Store { to, value });
                }
                End::Jump(BlockId(after as u32))
            }
            End::Unreachable => End::Unreachable,
        };
        function.blocks.push(block);
    }
    after
}
