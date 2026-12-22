//! The ownership checker (SPEC.md section 11).
//!
//! It rejects programs that store an existing text a second time, and works
//! out where each owned value is freed. Milestone 4 adds borrowing and giving.

use std::collections::HashMap;

use crate::diagnostic::{Code, Diagnostic};
use crate::source::Sources;
use crate::typed::*;
use crate::types::Types;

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
    };
    checker.block(&body.block, false, &[]);
    (checker.frees, checker.errors)
}

struct OpenBlock {
    is_loop: bool,
    owned: Vec<Local>,
}

struct Checker<'a> {
    body: &'a Body,
    types: &'a Types,
    sources: &'a Sources,
    frees: Frees,
    errors: Vec<Diagnostic>,
    open: Vec<OpenBlock>,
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
                if *creates {
                    self.own(*local);
                }
            }
            StatementKind::Print(_) | StatementKind::Call(_) => {}
            StatementKind::If {
                branches,
                otherwise,
                keeps,
            } => {
                for (_, body) in branches {
                    self.block(body, false, keeps);
                }
                if let Some(body) = otherwise {
                    self.block(body, false, keeps);
                }
                for local in keeps {
                    self.own(*local);
                }
            }
            StatementKind::For { body, .. } | StatementKind::While { body, .. } => {
                self.block(body, true, &[]);
            }
            StatementKind::Break(id) | StatementKind::Continue(id) => {
                self.frees.on_leave.insert(*id, self.owned(true));
            }
            StatementKind::Return(id, value) => {
                let mut owned = self.owned(false);
                if let Some(value) = value
                    && let ExpressionKind::Local(local) = value.kind
                {
                    // A returned value moves to the caller.
                    owned.retain(|other| *other != local);
                    self.check_return(local, value);
                }
                self.frees.on_leave.insert(*id, owned);
            }
        }
    }

    /// Arguments are borrowed, so they stay with the caller.
    fn check_return(&mut self, local: Local, value: &Expression) {
        if self.types.copies_freely(value.ty) || !self.body.parameters.contains(&local) {
            return;
        }
        let name = &self.body.local(local).name;
        let function = self.body.name.map_or("", |name| self.sources.text(name));
        let error = Diagnostic::new(
            Code::E0303,
            value.span,
            format!(
                "{name} belongs to whoever called {function}, so {function} can't give it away."
            ),
        );
        self.errors
            .push(error.fix(format!("write \"return copy of {name}\".")));
    }

    fn check_store(&mut self, into: Local, value: &Expression) {
        let ExpressionKind::Local(from) = value.kind else {
            return;
        };
        if self.types.copies_freely(value.ty) {
            return;
        }
        let into_name = &self.body.local(into).name;
        let from_name = &self.body.local(from).name;
        let error = if into == from {
            Diagnostic::new(
                Code::E0302,
                value.span,
                format!("This stores {into_name} in itself, which does nothing."),
            )
            .fix("remove this line.")
        } else {
            Diagnostic::new(
                Code::E0302,
                value.span,
                format!(
                    "Flowt doesn't copy {} unless you ask for it, so this can't store {from_name} in {into_name}.",
                    self.types.name(value.ty).to_lowercase()
                ),
            )
            .fix(format!(
                "write \"{into_name} = copy of {}\".",
                self.sources.text(value.span)
            ))
        };
        self.errors.push(error);
    }
}
