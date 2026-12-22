//! Turns the typed tree into the optimizer IR.

use std::collections::HashMap;

use crate::ast::{Compare, Math};
use crate::ir::*;
use crate::ownership::Frees;
use crate::source::Span;
use crate::typed::{self, Body, ExpressionKind, Local, StatementKind};
use crate::types::{TypeId, Types};

pub fn lower(body: &Body, frees: &Frees, types: &Types) -> Program {
    let mut lowering = Lowering {
        types,
        frees,
        letters: Vec::new(),
        known_letters: HashMap::new(),
        stops: Vec::new(),
        // Every local has its own slot, with the same number.
        slots: body.locals.iter().map(|local| local.ty).collect(),
        values: 0,
        blocks: vec![Open::default()],
        current: BlockId(0),
        loops: Vec::new(),
    };
    lowering.block(&body.block);
    lowering.end(End::Return);
    let blocks = lowering
        .blocks
        .into_iter()
        .map(|block| Block {
            instructions: block.instructions,
            end: block.end.unwrap_or(End::Return),
        })
        .collect();
    Program {
        functions: vec![Function {
            name: "main".into(),
            slots: lowering.slots,
            values: lowering.values,
            blocks,
        }],
        letters: lowering.letters,
        stops: lowering.stops,
    }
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

/// A text that is being used once.
struct TextUse {
    slot: Slot,
    /// Nothing else owns it, so it is freed after the use.
    fresh: bool,
}

struct Lowering<'a> {
    types: &'a Types,
    frees: &'a Frees,
    letters: Vec<String>,
    known_letters: HashMap<String, Letters>,
    stops: Vec<Stop>,
    slots: Vec<TypeId>,
    values: u32,
    blocks: Vec<Open>,
    current: BlockId,
    loops: Vec<Loop>,
}

fn slot_of(local: Local) -> Slot {
    Slot(local.0)
}

impl Lowering<'_> {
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

    fn new_slot(&mut self, ty: TypeId) -> Slot {
        self.slots.push(ty);
        Slot(self.slots.len() as u32 - 1)
    }

    fn letters(&mut self, letters: &str) -> Letters {
        if let Some(known) = self.known_letters.get(letters) {
            return *known;
        }
        let id = Letters(self.letters.len() as u32);
        self.letters.push(letters.to_string());
        self.known_letters.insert(letters.to_string(), id);
        id
    }

    fn stop(&mut self, reason: StopReason, span: Span) -> StopId {
        self.stops.push(Stop { reason, span });
        StopId(self.stops.len() as u32 - 1)
    }

    // Statements

    fn block(&mut self, block: &typed::Block) {
        for statement in &block.statements {
            self.statement(&statement.kind);
        }
        self.free(&self.frees.at_end[&block.id]);
    }

    fn free(&mut self, locals: &[Local]) {
        for local in locals {
            self.push(Instruction::Free {
                slot: slot_of(*local),
            });
        }
    }

    fn statement(&mut self, statement: &StatementKind) {
        match statement {
            StatementKind::Store {
                local,
                creates,
                value,
            } => self.store(slot_of(*local), *creates, value),
            StatementKind::Print(pieces) => {
                let (pieces, fresh) = self.pieces(pieces);
                self.push(Instruction::Print { pieces });
                self.free_fresh(fresh);
            }
            StatementKind::If {
                branches,
                otherwise,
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
                if let Some(body) = otherwise {
                    self.block(body);
                }
                self.end(End::Jump(after));
                self.current = after;
            }
            StatementKind::For {
                local,
                from,
                to,
                body,
            } => self.for_loop(slot_of(*local), from, to, body),
            StatementKind::While { condition, body } => {
                let check = self.new_block();
                let inside = self.new_block();
                let after = self.new_block();
                self.end(End::Jump(check));
                self.current = check;
                self.branch(condition, inside, after);
                self.current = inside;
                self.loop_body(body, check, after);
                self.end(End::Jump(check));
                self.current = after;
            }
            StatementKind::Break(id) => {
                let target = self.loops.last().expect("inside a loop").after;
                self.leave(*id, target);
            }
            StatementKind::Continue(id) => {
                let target = self.loops.last().expect("inside a loop").next;
                self.leave(*id, target);
            }
        }
    }

    fn leave(&mut self, id: typed::LeaveId, target: BlockId) {
        self.free(&self.frees.on_leave[&id]);
        self.end(End::Jump(target));
        // Anything after this can't run, but it still needs somewhere to go.
        self.current = self.new_block();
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
        let after = self.new_block();

        self.push(Instruction::Store {
            to: counter,
            value: first,
        });
        let condition = self.compare(Compare::LessEqual, ty, first, last);
        self.end(End::Branch {
            condition,
            yes: inside,
            no: after,
        });

        self.current = inside;
        self.loop_body(body, next, after);
        self.end(End::Jump(next));

        self.current = next;
        let now = self.load(counter);
        let condition = self.compare(Compare::Is, ty, now, last);
        self.end(End::Branch {
            condition,
            yes: after,
            no: count,
        });

        self.current = count;
        let to = self.value();
        self.push(Instruction::CountUp { to, ty, from: now });
        self.push(Instruction::Store {
            to: counter,
            value: Operand::Value(to),
        });
        self.end(End::Jump(inside));
        self.current = after;
    }

    fn store(&mut self, slot: Slot, creates: bool, value: &typed::Expression) {
        if self.types.copies_freely(value.ty) {
            let value = self.expression(value);
            self.push(Instruction::Store { to: slot, value });
        } else if creates {
            self.text_into(slot, value);
        } else {
            // The new value may use the old one, so build it before freeing.
            let fresh = self.new_slot(value.ty);
            self.text_into(fresh, value);
            self.push(Instruction::Free { slot });
            self.push(Instruction::Move {
                to: slot,
                from: fresh,
            });
        }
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

    /// A number or a `Bool`.
    fn expression(&mut self, expression: &typed::Expression) -> Operand {
        let ty = expression.ty;
        match &expression.kind {
            ExpressionKind::Whole(n) => Operand::Whole(*n),
            ExpressionKind::Decimal(n) => Operand::Decimal(*n),
            ExpressionKind::Bool(value) => Operand::Bool(*value),
            ExpressionKind::Local(local) => self.load(slot_of(*local)),
            ExpressionKind::Copy(value) => self.expression(value),
            ExpressionKind::ToDecimal(value) => {
                let from = self.expression(value);
                let to = self.value();
                self.push(Instruction::ToDecimal {
                    to,
                    ty,
                    from,
                    from_ty: value.ty,
                });
                Operand::Value(to)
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
                let to = self.value();
                self.push(Instruction::Not { to, from });
                Operand::Value(to)
            }
            ExpressionKind::Math(math, left, right) => {
                let left = self.expression(left);
                let right = self.expression(right);
                if self.types.is_whole(ty) {
                    return self.whole_math(*math, ty, left, right, expression.span);
                }
                let to = self.value();
                self.push(Instruction::DecimalMath {
                    to,
                    math: *math,
                    ty,
                    left,
                    right,
                });
                Operand::Value(to)
            }
            ExpressionKind::Compare(compare, left, right) => {
                if self.types.copies_freely(left.ty) {
                    let ty = left.ty;
                    let left = self.expression(left);
                    let right = self.expression(right);
                    return self.compare(*compare, ty, left, right);
                }
                self.compare_text(*compare, left, right)
            }
            ExpressionKind::And(left, right) => self.either_side(left, right, false),
            ExpressionKind::Or(left, right) => self.either_side(left, right, true),
            ExpressionKind::Text(_) | ExpressionKind::Unknown => {
                unreachable!("text and errors never reach here")
            }
        }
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
            overflow,
            zero,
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
        let result = self.new_slot(Types::BOOL);
        let more = self.new_block();
        let after = self.new_block();
        let left = self.expression(left);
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
        self.load(result)
    }

    // Text

    fn compare_text(
        &mut self,
        compare: Compare,
        left: &typed::Expression,
        right: &typed::Expression,
    ) -> Operand {
        let left = self.text_use(left);
        let right = self.text_use(right);
        let equal = self.value();
        self.push(Instruction::TextEqual {
            to: equal,
            left: left.slot,
            right: right.slot,
        });
        self.free_fresh([left, right]);
        if compare == Compare::Is {
            return Operand::Value(equal);
        }
        let to = self.value();
        self.push(Instruction::Not {
            to,
            from: Operand::Value(equal),
        });
        Operand::Value(to)
    }

    fn text_use(&mut self, value: &typed::Expression) -> TextUse {
        if let ExpressionKind::Local(local) = value.kind {
            return TextUse {
                slot: slot_of(local),
                fresh: false,
            };
        }
        let slot = self.new_slot(value.ty);
        self.text_into(slot, value);
        TextUse { slot, fresh: true }
    }

    fn free_fresh(&mut self, texts: impl IntoIterator<Item = TextUse>) {
        for text in texts {
            if text.fresh {
                self.push(Instruction::Free { slot: text.slot });
            }
        }
    }

    /// Makes a new text in an empty slot.
    fn text_into(&mut self, to: Slot, value: &typed::Expression) {
        match &value.kind {
            ExpressionKind::Text(pieces) => {
                let letters: Option<String> = pieces
                    .iter()
                    .map(|piece| match piece {
                        typed::Piece::Letters(letters) => Some(letters.as_str()),
                        typed::Piece::Value(_) => None,
                    })
                    .collect();
                if let Some(letters) = letters {
                    let letters = self.letters(&letters);
                    self.push(Instruction::TextLetters { to, letters });
                    return;
                }
                let (pieces, fresh) = self.pieces(pieces);
                self.push(Instruction::TextBuild { to, pieces });
                self.free_fresh(fresh);
            }
            ExpressionKind::Copy(value) => {
                if let ExpressionKind::Local(local) = value.kind {
                    self.push(Instruction::TextCopy {
                        to,
                        from: slot_of(local),
                    });
                } else {
                    // A new value needs no copy.
                    self.text_into(to, value);
                }
            }
            _ => unreachable!("the ownership checker allows only new values here"),
        }
    }

    /// Works out every piece before any of them is written, so a line that
    /// stops the program prints nothing.
    fn pieces(&mut self, pieces: &[typed::Piece]) -> (Vec<Piece>, Vec<TextUse>) {
        let mut lowered = Vec::new();
        let mut fresh = Vec::new();
        for piece in pieces {
            lowered.push(match piece {
                typed::Piece::Letters(letters) => Piece::Letters(self.letters(letters)),
                typed::Piece::Value(value) if self.types.copies_freely(value.ty) => {
                    Piece::Value(self.expression(value), value.ty)
                }
                typed::Piece::Value(value) => {
                    let text = self.text_use(value);
                    let slot = text.slot;
                    fresh.push(text);
                    Piece::Text(slot)
                }
            });
        }
        (lowered, fresh)
    }
}
