//! What the rounds of a `parallel for` do with names from outside of the loop.
//! They run at the same time, so they can only look at them, and add to lists
//! (SPEC.md section 22).

use std::collections::{BTreeMap, HashSet};

use crate::ast::Mode;
use crate::diagnostic::{Code, Diagnostic};
use crate::source::Span;
use crate::typed::*;
use crate::types::{Type, Types};

/// How a loop uses the names that exist outside of it.
pub struct Outside {
    /// Those it looks at, and where it does so first.
    pub looked: BTreeMap<Local, Span>,
    /// The lists it adds to.
    pub added: BTreeMap<Local, Span>,
    /// Those it changes, which isn't allowed.
    changed: Vec<Change>,
}

struct Change {
    local: Local,
    span: Span,
}

/// Looks through the body of a loop with these names of its own.
pub fn outside(names: &[Local], body: &Block, types: &Types) -> Outside {
    let mut walk = Walk {
        types,
        own: names.iter().copied().collect(),
        looked: Vec::new(),
        added: Vec::new(),
        changed: Vec::new(),
    };
    walk.block(body);
    let Walk { own, .. } = &walk;
    let first = |uses: &[(Local, Span)]| {
        let mut found = BTreeMap::new();
        for (local, span) in uses {
            if !own.contains(local) {
                found.entry(*local).or_insert(*span);
            }
        }
        found
    };
    let looked = first(&walk.looked);
    let added = first(&walk.added);
    let mut changed = walk.changed;
    changed.retain(|change| !walk.own.contains(&change.local));
    Outside {
        looked,
        added,
        changed,
    }
}

/// Reports what the parallel loops of a function can't do.
pub fn check(body: &Body, types: &Types) -> Vec<Diagnostic> {
    let mut errors = Vec::new();
    find(&body.block, &mut |names, block| {
        let outside = outside(names, block, types);
        let name = |local: Local| &body.local(local).name;
        for change in &outside.changed {
            let name = name(change.local);
            let message = format!(
                "This changes {name}, which every round of the \"parallel\" loop can see. They run at the same time, so none of them can change it."
            );
            let error = Diagnostic::new(Code::E0312, change.span, message);
            errors.push(error.fix(
                "add what each round finds to a list outside, and work with that list after the loop. Or leave out \"parallel\".",
            ));
        }
        for local in outside.added.keys() {
            let Some(span) = outside.looked.get(local) else {
                continue;
            };
            let name = name(*local);
            let message = format!(
                "The other rounds add to {name} at the same time, so a round can't look at what is in it."
            );
            let error = Diagnostic::new(Code::E0313, *span, message);
            errors.push(error.fix(format!(
                "look at {name} after the loop, or leave out \"parallel\"."
            )));
        }
    });
    // A loop inside another one finds the same mistakes.
    errors.sort_by_key(|error| (error.span.start, error.code.to_string()));
    errors.dedup_by_key(|error| (error.span.start, error.code.to_string()));
    errors
}

/// Calls `found` for each parallel loop, with its own names and its body.
fn find(block: &Block, found: &mut impl FnMut(&[Local], &Block)) {
    for statement in &block.statements {
        let (names, body) = match &statement.kind {
            StatementKind::For {
                local,
                body,
                is_parallel: true,
                ..
            } => (vec![*local], body),
            StatementKind::ForEach {
                at,
                item,
                body,
                is_parallel: true,
                ..
            } => (at.iter().chain(item).copied().collect(), body),
            _ => {
                each_block(&statement.kind, &mut |block| find(block, found));
                continue;
            }
        };
        found(&names, body);
        find(body, found);
    }
}

/// The blocks directly in a statement.
fn each_block(statement: &StatementKind, found: &mut impl FnMut(&Block)) {
    let mut under = |value: &Expression| {
        if let ExpressionKind::Otherwise(otherwise) = &value.kind
            && let Instead::Block(block) = &otherwise.instead
        {
            found(block);
        }
    };
    match statement {
        StatementKind::Store { value, .. }
        | StatementKind::StoreInto { value, .. }
        | StatementKind::StoreEntry { value, .. }
        | StatementKind::Add { value, .. }
        | StatementKind::Return(_, Some(value))
        | StatementKind::Call(value) => under(value.bare()),
        StatementKind::Print(pieces) => {
            for piece in pieces {
                if let Piece::Value(value) = piece {
                    under(value.bare());
                }
            }
        }
        StatementKind::If {
            branches,
            last_else,
            ..
        } => {
            branches.iter().for_each(|(_, block)| found(block));
            last_else.iter().for_each(found);
        }
        StatementKind::Block { body, .. }
        | StatementKind::For { body, .. }
        | StatementKind::ForEach { body, .. }
        | StatementKind::While { body, .. } => found(body),
        StatementKind::RemoveValue { .. }
        | StatementKind::SetConstant(..)
        | StatementKind::Return(_, None)
        | StatementKind::Fail(..)
        | StatementKind::Finish(..)
        | StatementKind::Untrue(..)
        | StatementKind::Break(_)
        | StatementKind::Continue(_) => {}
    }
}

struct Walk<'a> {
    types: &'a Types,
    /// The names that are created in the loop.
    own: HashSet<Local>,
    looked: Vec<(Local, Span)>,
    added: Vec<(Local, Span)>,
    changed: Vec<Change>,
}

impl Walk<'_> {
    fn block(&mut self, block: &Block) {
        for statement in &block.statements {
            self.statement(statement);
        }
    }

    fn statement(&mut self, statement: &Statement) {
        match &statement.kind {
            StatementKind::Store {
                local,
                creates,
                value,
                ..
            } => {
                self.value(value);
                if *creates {
                    self.own.insert(*local);
                } else {
                    self.changed.push(Change {
                        local: *local,
                        span: statement.span,
                    });
                }
            }
            StatementKind::StoreInto { place, value, .. } => {
                self.value(value);
                self.change(place, statement.span);
            }
            StatementKind::StoreEntry { map, key, value } => {
                self.value(key);
                self.value(value);
                self.change(map, statement.span);
            }
            StatementKind::RemoveValue { set, value } => {
                self.value(value);
                self.change(set, statement.span);
            }
            StatementKind::SetConstant(_, value) => self.value(value),
            StatementKind::Add { list, value } => {
                self.value(value);
                match list.kind {
                    ExpressionKind::Local(local)
                        if matches!(self.types.get(list.ty), Type::List(_)) =>
                    {
                        self.added.push((local, list.span));
                    }
                    _ => self.change(list, statement.span),
                }
            }
            StatementKind::Print(pieces) => self.pieces(pieces),
            StatementKind::If {
                branches,
                last_else,
                ..
            } => {
                for (condition, block) in branches {
                    self.value(condition);
                    self.block(block);
                }
                if let Some(block) = last_else {
                    self.block(block);
                }
            }
            StatementKind::Block {
                condition, body, ..
            }
            | StatementKind::While { condition, body } => {
                self.value(condition);
                self.block(body);
            }
            StatementKind::For {
                local,
                from,
                to,
                body,
                ..
            } => {
                self.value(from);
                self.value(to);
                self.own.insert(*local);
                self.block(body);
            }
            StatementKind::ForEach {
                at,
                item,
                holder,
                list,
                body,
                ..
            } => {
                if let Some((holder, value)) = holder {
                    self.value(value);
                    self.own.insert(*holder);
                }
                self.value(list);
                self.own.extend(at.iter().chain(item));
                self.block(body);
            }
            StatementKind::Return(_, value) => value.iter().for_each(|value| self.value(value)),
            StatementKind::Fail(_, value)
            | StatementKind::Finish(_, value)
            | StatementKind::Untrue(_, value)
            | StatementKind::Call(value) => self.value(value),
            StatementKind::Break(_) | StatementKind::Continue(_) => {}
        }
    }

    fn pieces(&mut self, pieces: &[Piece]) {
        for piece in pieces {
            if let Piece::Value(value) | Piece::Rounded(value, _) = piece {
                self.value(value);
            }
        }
    }

    /// Something happens to a place. Its positions are only looked at.
    fn change(&mut self, place: &Expression, span: Span) {
        match &place.kind {
            ExpressionKind::Local(local) => self.changed.push(Change {
                local: *local,
                span,
            }),
            ExpressionKind::Field(inner, _) | ExpressionKind::Inside(inner) => {
                self.change(inner, span);
            }
            ExpressionKind::Item(inner, position) | ExpressionKind::Entry(inner, position) => {
                self.value(position);
                self.change(inner, span);
            }
            _ => self.value(place),
        }
    }

    fn call(&mut self, arguments: &[Argument]) {
        for Argument { mode, value } in arguments {
            match mode {
                Mode::Change => self.change(value, value.span),
                Mode::Look | Mode::Take => self.value(value),
            }
        }
    }

    fn value(&mut self, value: &Expression) {
        use ExpressionKind::*;
        match &value.kind {
            Whole(_) | Decimal(_) | Bool(_) | Function(_) | IsTest(_) | Nothing | Unknown => {}
            Local(local) | HandOver(local) => self.looked.push((*local, value.span)),
            Text(pieces) => self.pieces(pieces),
            Convert(inner)
            | Negate(inner)
            | Not(inner)
            | Copy(inner)
            | BuiltIn(_, inner)
            | Field(inner, _)
            | There(inner)
            | Inside(inner)
            | IsThere(inner)
            | IsShape(inner, _) => self.value(inner),
            // The ownership checker lets no loop give away what is outside of it.
            Give(inner) => self.value(inner),
            Remove(inner) => self.change(inner, value.span),
            Math(_, left, right)
            | Compare(_, left, right)
            | IsIn(left, right)
            | And(left, right)
            | Or(left, right)
            | Item(left, right)
            | Entry(left, right) => {
                self.value(left);
                self.value(right);
            }
            List(items) | Set(items) => items.iter().for_each(|item| self.value(item)),
            Map(entries) => {
                for (key, value) in entries {
                    self.value(key);
                    self.value(value);
                }
            }
            Thing(fields) | Shape(_, fields) => {
                fields.iter().for_each(|(_, value)| self.value(value));
            }
            Call(_, arguments) => self.call(arguments),
            CallValue(function, arguments) => {
                self.value(function);
                self.call(arguments);
            }
            Otherwise(otherwise) => {
                self.value(&otherwise.value);
                self.own.extend(&otherwise.problem);
                match &otherwise.instead {
                    Instead::Value(_, value) => self.value(value),
                    Instead::Block(block) => self.block(block),
                }
            }
        }
    }
}
