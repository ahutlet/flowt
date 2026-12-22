//! The ownership checker (SPEC.md section 11).
//!
//! It rejects programs that store an existing value a second time, or change a
//! list while a loop goes through it, and works out where each owned value is
//! freed. Milestone 4 adds `changing` and `give`.

use std::collections::HashMap;

use crate::diagnostic::{Code, Diagnostic};
use crate::source::{Sources, Span};
use crate::typed::*;
use crate::types::{Type, TypeId, Types};

/// Which values to free in one body, newest first.
#[derive(Default)]
pub struct Frees {
    /// When a block reaches its end.
    pub at_end: HashMap<BlockId, Vec<Local>>,
    /// When `break`, `continue` or `return` leaves the blocks it is in.
    pub on_leave: HashMap<LeaveId, Vec<Local>>,
}

/// Checks one function, or the top level.
pub fn check(body: &Body, types: &Types, sources: &Sources) -> (Frees, Vec<Diagnostic>) {
    let mut checker = Checker {
        body,
        types,
        sources,
        frees: Frees::default(),
        errors: Vec::new(),
        open: Vec::new(),
        loops: Vec::new(),
    };
    checker.block(&body.block, false, &[]);
    (checker.frees, checker.errors)
}

struct OpenBlock {
    is_loop: bool,
    owned: Vec<Local>,
}

/// A loop over a list that is going on.
struct ListLoop {
    /// Its variable, which borrows from the list.
    variable: Local,
    list: Place,
    span: Span,
}

/// A name, or a part of what it holds.
struct Place {
    local: Local,
    steps: Vec<Step>,
}

/// One step into a value. Which item it is can't be known here, so every item
/// of a list counts as the same one.
#[derive(Clone, Copy, PartialEq)]
enum Step {
    Field(u32),
    Item,
}

impl Place {
    /// Nothing if the value isn't in a name.
    fn of(value: &Expression) -> Option<Place> {
        let mut steps = Vec::new();
        let mut value = value;
        loop {
            value = match &value.kind {
                ExpressionKind::Local(local) => {
                    steps.reverse();
                    return Some(Place {
                        local: *local,
                        steps,
                    });
                }
                ExpressionKind::Field(inner, field) => {
                    steps.push(Step::Field(*field));
                    inner
                }
                ExpressionKind::Item(inner, _) => {
                    steps.push(Step::Item);
                    inner
                }
                _ => return None,
            };
        }
    }

    /// Whether one of them is inside the other, or they are the same.
    fn overlaps(&self, other: &Place) -> bool {
        self.local == other.local && self.steps.iter().zip(&other.steps).all(|(a, b)| a == b)
    }
}

struct Checker<'a> {
    body: &'a Body,
    types: &'a Types,
    sources: &'a Sources,
    frees: Frees,
    errors: Vec<Diagnostic>,
    open: Vec<OpenBlock>,
    loops: Vec<ListLoop>,
}

impl Checker<'_> {
    /// `keeps` are the names that move to the block around this one.
    fn block(&mut self, block: &Block, is_loop: bool, keeps: &[Local]) {
        self.open.push(OpenBlock {
            is_loop,
            owned: Vec::new(),
        });
        for statement in &block.statements {
            self.statement(statement);
        }
        let mut owned = self.open.pop().expect("pushed above").owned;
        owned.retain(|local| !keeps.contains(local));
        owned.reverse();
        self.frees.at_end.insert(block.id, owned);
    }

    fn own(&mut self, local: Local) {
        if !self.types.copies_freely(self.body.local(local).ty) {
            let block = self.open.last_mut().expect("a block is open");
            block.owned.push(local);
        }
    }

    /// Everything owned in the open blocks, or only in those inside the
    /// innermost loop.
    fn owned(&self, only_loop: bool) -> Vec<Local> {
        let mut owned = Vec::new();
        for block in self.open.iter().rev() {
            owned.extend(block.owned.iter().rev());
            if block.is_loop && only_loop {
                break;
            }
        }
        owned
    }

    fn statement(&mut self, statement: &Statement) {
        match &statement.kind {
            StatementKind::Store {
                local,
                creates,
                value,
            } => {
                self.check_store(*local, value);
                self.look(value);
                match creates {
                    true => self.own(*local),
                    false => {
                        let place = Place {
                            local: *local,
                            steps: Vec::new(),
                        };
                        self.check_change(&place, statement.span);
                    }
                }
            }
            StatementKind::StoreInto { place, value } => {
                self.look(place);
                self.keep(value, false);
                self.check_change_of(place);
            }
            StatementKind::Add { list, value } => {
                self.keep(value, true);
                self.look(list);
                self.check_change_of(list);
            }
            StatementKind::Print(pieces) => self.look_at_pieces(pieces),
            StatementKind::Call(call) => self.look(call),
            StatementKind::If {
                branches,
                otherwise,
                keeps,
            } => {
                for (condition, body) in branches {
                    self.look(condition);
                    self.block(body, false, keeps);
                }
                if let Some(body) = otherwise {
                    self.block(body, false, keeps);
                }
                for local in keeps {
                    self.own(*local);
                }
            }
            StatementKind::For { from, to, body, .. } => {
                self.look(from);
                self.look(to);
                self.block(body, true, &[]);
            }
            StatementKind::ForEach {
                local,
                holder,
                list,
                body,
            } => {
                // The holder belongs to the loop, but `continue` keeps it.
                self.open.push(OpenBlock {
                    is_loop: false,
                    owned: Vec::new(),
                });
                if let Some((holder, value)) = holder {
                    self.look(value);
                    self.own(*holder);
                }
                self.look(list);
                if let Some(place) = Place::of(list) {
                    self.loops.push(ListLoop {
                        variable: *local,
                        list: place,
                        span: list.span,
                    });
                    self.block(body, true, &[]);
                    self.loops.pop();
                }
                self.open.pop();
            }
            StatementKind::While { condition, body } => {
                self.look(condition);
                self.block(body, true, &[]);
            }
            StatementKind::Break(id) | StatementKind::Continue(id) => {
                self.frees.on_leave.insert(*id, self.owned(true));
            }
            StatementKind::Return(id, value) => {
                let mut owned = self.owned(false);
                if let Some(value) = value {
                    self.look(value);
                    self.check_return(value);
                    if let ExpressionKind::Local(local) = value.kind {
                        // A returned value moves to the caller.
                        owned.retain(|other| *other != local);
                    }
                }
                self.frees.on_leave.insert(*id, owned);
            }
        }
    }

    // Values

    /// Checks a value that is only looked at.
    fn look(&mut self, value: &Expression) {
        match &value.kind {
            ExpressionKind::Whole(_)
            | ExpressionKind::Decimal(_)
            | ExpressionKind::Bool(_)
            | ExpressionKind::Local(_)
            | ExpressionKind::Unknown => {}
            ExpressionKind::Text(pieces) => self.look_at_pieces(pieces),
            ExpressionKind::Convert(inner)
            | ExpressionKind::Negate(inner)
            | ExpressionKind::Not(inner)
            | ExpressionKind::Copy(inner)
            | ExpressionKind::BuiltIn(_, inner)
            | ExpressionKind::Field(inner, _) => self.look(inner),
            ExpressionKind::Math(_, left, right)
            | ExpressionKind::Compare(_, left, right)
            | ExpressionKind::And(left, right)
            | ExpressionKind::Or(left, right)
            | ExpressionKind::Item(left, right) => {
                self.look(left);
                self.look(right);
            }
            ExpressionKind::Call(_, arguments) => {
                for argument in arguments {
                    self.look(argument);
                }
            }
            ExpressionKind::List(items) => {
                for item in items {
                    self.keep(item, false);
                }
            }
            ExpressionKind::Thing(fields) => {
                for (_, value) in fields {
                    self.keep(value, false);
                }
            }
        }
    }

    fn look_at_pieces(&mut self, pieces: &[Piece]) {
        for piece in pieces {
            match piece {
                Piece::Letters(_) => {}
                Piece::Value(value) | Piece::Rounded(value, _) => self.look(value),
            }
        }
    }

    /// Checks a value that is put in a list or thing, which then owns it.
    fn keep(&mut self, value: &Expression, in_call: bool) {
        self.look(value);
        if !value.is_place() || self.types.copies_freely(value.ty) {
            return;
        }
        let source = self.sources.text(value.span);
        let copy = match in_call {
            true => format!("(copy of {source})"),
            false => format!("copy of {source}"),
        };
        let error = Diagnostic::new(
            Code::E0302,
            value.span,
            format!(
                "Flowt doesn't copy {} unless you ask for it, so {source} can't go in here.",
                self.kind_of(value.ty)
            ),
        );
        self.errors.push(error.fix(format!("write \"{copy}\".")));
    }

    fn check_store(&mut self, into: Local, value: &Expression) {
        if !value.is_place() || self.types.copies_freely(value.ty) {
            return;
        }
        let name = &self.body.local(into).name;
        let source = self.sources.text(value.span);
        let error = if matches!(value.kind, ExpressionKind::Local(from) if from == into) {
            Diagnostic::new(
                Code::E0302,
                value.span,
                format!("This stores {name} in itself, which does nothing."),
            )
            .fix("remove this line.")
        } else {
            Diagnostic::new(
                Code::E0302,
                value.span,
                format!(
                    "Flowt doesn't copy {} unless you ask for it, so this can't store {source} in {name}.",
                    self.kind_of(value.ty)
                ),
            )
            .fix(format!("write \"{name} = copy of {source}\"."))
        };
        self.errors.push(error);
    }

    /// What a value is called in a sentence about all values like it.
    fn kind_of(&self, ty: TypeId) -> &'static str {
        match self.types.get(ty) {
            Type::List(_) => "lists",
            Type::Thing => "things that hold text or lists",
            _ => "text",
        }
    }

    /// A function can only give away what is completely its own.
    fn check_return(&mut self, value: &Expression) {
        if !value.is_place() || self.types.copies_freely(value.ty) {
            return;
        }
        let source = self.sources.text(value.span);
        let place = Place::of(value);
        let local = place.as_ref().map(|place| place.local);
        let name = local.map_or("", |local| &self.body.local(local).name);
        let is_whole = place.is_some_and(|place| place.steps.is_empty());
        let error = if local.is_some_and(|local| self.body.parameters.contains(&local)) {
            let function = self.body.name.map_or("", |name| self.sources.text(name));
            Diagnostic::new(
                Code::E0303,
                value.span,
                format!(
                    "{name} belongs to whoever called {function}, so {function} can't give {} away.",
                    if is_whole { "it" } else { "part of it" }
                ),
            )
        } else if self.loops.iter().any(|list| Some(list.variable) == local) {
            Diagnostic::new(
                Code::E0304,
                value.span,
                format!("{name} is part of a list, and part of a list can't be given away."),
            )
        } else if is_whole {
            return;
        } else {
            Diagnostic::new(
                Code::E0304,
                value.span,
                format!(
                    "{source} is part of something larger, and only a whole value can be given away."
                ),
            )
        };
        self.errors
            .push(error.fix(format!("write \"return copy of {source}\".")));
    }

    // Changes

    fn check_change_of(&mut self, place: &Expression) {
        if let Some(changed) = Place::of(place) {
            self.check_change(&changed, place.span);
        }
    }

    /// A list has to stay as it is while a loop goes through it.
    fn check_change(&mut self, place: &Place, span: Span) {
        let Some(list) = self.loops.iter().find(|open| open.list.overlaps(place)) else {
            return;
        };
        let source = self.sources.text(list.span);
        let error = Diagnostic::new(
            Code::E0305,
            span,
            format!(
                "The loop on line {} is still going through {source}, so it can't change here.",
                self.sources.line(list.span)
            ),
        );
        self.errors.push(error.fix(format!(
            "make the changes in another list, or go through the positions: \"for i in 0 to count of {source} - 1\"."
        )));
    }
}
