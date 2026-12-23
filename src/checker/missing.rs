//! Checks values that may be missing, and calls that can fail (SPEC.md
//! section 17).
//!
//! A check such as `found is nothing` says something about what runs after it.
//! The checker carries that along as facts about names and their fields. Every
//! path starts with the facts from before it, and where paths meet, only what
//! holds on all of them is left.

use std::collections::BTreeMap;

use super::*;
use crate::types::Type;

/// The name of the reason after an `otherwise`. It is a reserved word, so no
/// other name is the same.
const PROBLEM: &str = "problem";

/// What the line with a call deals with.
#[derive(Clone, Copy, Default)]
pub(super) struct Handles {
    /// It has an `otherwise`.
    pub failure: bool,
    /// It needs no value from the call.
    pub no_value: bool,
}

/// A step from a name into what it holds.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) enum Step {
    Field(u32),
    /// The item at this position.
    Item(i128),
    /// The item at the position that a name holds.
    ItemAt(Local),
    /// An item at a position that takes some math.
    AnyItem,
}

impl Step {
    /// Whether two steps from the same place can lead to the same one.
    fn may_be(self, other: Step) -> bool {
        match (self, other) {
            (Step::Field(a), Step::Field(b)) => a == b,
            (Step::Item(a), Step::Item(b)) => a == b,
            (Step::Field(_), _) | (_, Step::Field(_)) => false,
            _ => true,
        }
    }
}

/// A name, or a part of what it holds, whose value may be missing.
type Key = (Local, Vec<Step>);

#[derive(Clone, Copy)]
pub(super) struct Fact {
    is_there: bool,
    /// The check or the store that settled it.
    since: Span,
}

pub(super) type Facts = BTreeMap<Key, Fact>;

/// The checks that no longer count.
pub(super) type Losses = HashMap<Key, Lost>;

/// A check that no longer counts.
#[derive(Clone, Copy)]
pub(super) struct Lost {
    check: Span,
    change: Span,
}

/// What is known after a value turned out to be true, and to be false.
pub(super) struct Outcomes {
    yes: Facts,
    no: Facts,
}

/// What holds on both of two paths. A path that can't happen is missing.
pub(super) fn meet(a: Option<Facts>, b: Option<Facts>) -> Option<Facts> {
    match (a, b) {
        (Some(mut a), Some(b)) => {
            let agrees = |fact: &Fact, other: &Fact| fact.is_there == other.is_there;
            a.retain(|key, fact| b.get(key).is_some_and(|other| agrees(fact, other)));
            Some(a)
        }
        (a, b) => a.or(b),
    }
}

/// Forgets what is in a place that changes, and with `whole` also whether
/// there is anything in the place itself. If the place holds a position, that
/// now means another item.
fn forget(facts: &mut Facts, lost: &mut Losses, (local, path): &Key, whole: bool, change: Span) {
    facts.retain(|key, fact| {
        let (other, steps) = key;
        let may_be = |(a, b): (&Step, &Step)| a.may_be(*b);
        let is_part =
            other == local && steps.len() >= path.len() && steps.iter().zip(path).all(may_be);
        let is_moved = path.is_empty() && steps.contains(&Step::ItemAt(*local));
        let is_forgotten = is_moved || is_part && (whole || steps.len() > path.len());
        if is_forgotten && fact.is_there {
            let check = fact.since;
            lost.insert(key.clone(), Lost { check, change });
        }
        !is_forgotten
    });
}

/// Where a value is kept, if it has a place.
fn place_of(value: &Expression) -> Option<Key> {
    let (inner, step) = match &value.kind {
        ExpressionKind::Local(local) => return Some((*local, Vec::new())),
        ExpressionKind::Inside(inner) => return place_of(inner),
        ExpressionKind::Field(inner, field) => (inner, Step::Field(*field)),
        ExpressionKind::Item(list, position) => (list, step_to(position)),
        _ => return None,
    };
    let (local, mut steps) = place_of(inner)?;
    steps.push(step);
    Some((local, steps))
}

fn step_to(position: &Expression) -> Step {
    match &position.kind {
        ExpressionKind::Whole(n) => Step::Item(*n),
        ExpressionKind::Local(local) => Step::ItemAt(*local),
        ExpressionKind::Convert(inner) | ExpressionKind::Inside(inner) => step_to(inner),
        _ => Step::AnyItem,
    }
}

/// The place of a value, if facts about it can be remembered.
fn key(value: &Expression) -> Option<Key> {
    place_of(value).filter(|(_, steps)| !steps.contains(&Step::AnyItem))
}

/// Whether it is a name or a field, whose type is written somewhere.
fn has_name(value: &Expression) -> bool {
    let is_field = |step: &Step| matches!(step, Step::Field(_));
    place_of(value).is_some_and(|(_, steps)| steps.iter().all(is_field))
}

/// Something that a loop changes.
struct Change {
    place: Key,
    /// Whether the value itself can become `nothing`, and not only what is in
    /// it.
    whole: bool,
    span: Span,
}

impl<'a> Checker<'a> {
    // Facts

    /// A place that may have nothing, as the value in it if that is known to
    /// be there.
    pub(super) fn narrowed(&self, value: Expression) -> Expression {
        let Some(ty) = self.types.inside(value.ty) else {
            return value;
        };
        let fact = key(&value).and_then(|key| self.frame.facts.get(&key));
        if !fact.is_some_and(|fact| fact.is_there) {
            return value;
        }
        Expression {
            ty,
            span: value.span,
            kind: ExpressionKind::Inside(Box::new(value)),
        }
    }

    /// The place itself again, which may have nothing, or a copy of it.
    pub(super) fn whole_place(value: Expression) -> Expression {
        let of = |inner: Box<Expression>, whole: fn(Box<Expression>) -> ExpressionKind| {
            let inner = Self::whole_place(*inner);
            Expression {
                ty: inner.ty,
                kind: whole(Box::new(inner)),
                span: value.span,
            }
        };
        match value.kind {
            ExpressionKind::Inside(place) => *place,
            ExpressionKind::Copy(inner) => of(inner, ExpressionKind::Copy),
            ExpressionKind::Give(inner) => of(inner, ExpressionKind::Give),
            _ => value,
        }
    }

    fn learn(&mut self, facts: &mut Facts, place: &Expression, is_there: bool, since: Span) {
        if let Some(key) = key(place) {
            self.frame.lost.remove(&key);
            facts.insert(key, Fact { is_there, since });
        }
    }

    /// A place got this value, so what was known about it is over.
    pub(super) fn stored(&mut self, place: &Expression, value: &Expression) {
        let mut facts = std::mem::take(&mut self.frame.facts);
        if let Some(place_of) = place_of(place) {
            forget(
                &mut facts,
                &mut self.frame.lost,
                &place_of,
                true,
                place.span,
            );
        }
        if self.types.inside(place.ty).is_some() {
            match value.kind {
                ExpressionKind::There(_) => self.learn(&mut facts, place, true, place.span),
                ExpressionKind::Nothing => self.learn(&mut facts, place, false, place.span),
                _ => {}
            }
        }
        self.frame.facts = facts;
    }

    /// Reports an error if working out a value emptied the place it goes into.
    pub(super) fn still_there(&mut self, place: &Expression) {
        match &place.kind {
            ExpressionKind::Inside(inner) if !self.is_there(inner) => {
                let source = self.sources.text(inner.span);
                let error = Diagnostic::new(
                    Code::E0246,
                    inner.span,
                    format!("Once the value on this line is worked out, {source} may be nothing."),
                );
                self.error(error.fix(format!(
                    "store the value in a name first, and then check {source} again."
                )));
            }
            ExpressionKind::Inside(inner)
            | ExpressionKind::Field(inner, _)
            | ExpressionKind::Item(inner, _) => self.still_there(inner),
            _ => {}
        }
    }

    /// A call may have changed this place.
    pub(super) fn changed(&mut self, place: &Expression) {
        let whole = !matches!(place.kind, ExpressionKind::Inside(_));
        if let Some(place_of) = place_of(place) {
            let Frame { facts, lost, .. } = &mut self.frame;
            forget(facts, lost, &place_of, whole, place.span);
        }
    }

    /// Nothing is known yet about a name that starts here.
    pub(super) fn starts(&mut self, local: Local) {
        let has_no =
            |(other, steps): &Key| *other != local && !steps.contains(&Step::ItemAt(local));
        self.frame.facts.retain(|key, _| has_no(key));
        self.frame.lost.retain(|key, _| has_no(key));
    }

    /// Each round of a loop starts with what holds on every round, so
    /// everything the loop changes is forgotten before it.
    pub(super) fn before_loop(&mut self, body: &'a ast::Block) {
        if self.frame.facts.is_empty() {
            return;
        }
        let mut changes = Vec::new();
        self.changes(body, &mut changes);
        let Frame { facts, lost, .. } = &mut self.frame;
        for Change { place, whole, span } in changes {
            forget(facts, lost, &place, whole, span);
        }
    }

    /// The key of a place that isn't checked yet, and its type. Names that
    /// don't exist yet have none.
    fn written_key(&self, place: &ast::Expression) -> Option<(Key, TypeId)> {
        match &place.kind {
            ast::ExpressionKind::Name(name) => {
                let binding = self.binding(name)?;
                Some(((binding.local, Vec::new()), binding.ty))
            }
            ast::ExpressionKind::Field(inner, name) => {
                let ((local, mut steps), ty) = self.written_key(inner)?;
                let fields = self.types.fields(self.types.present(ty));
                let at = fields.iter().position(|field| field.name == name.text)?;
                steps.push(Step::Field(at as u32));
                Some(((local, steps), fields[at].ty))
            }
            ast::ExpressionKind::Item(list, position) => {
                let ((local, mut steps), ty) = self.written_key(list)?;
                let item = self.types.item(self.types.present(ty))?;
                steps.push(self.written_step(position));
                Some(((local, steps), item))
            }
            _ => None,
        }
    }

    fn written_step(&self, position: &ast::Expression) -> Step {
        match &position.kind {
            ast::ExpressionKind::Whole(n) => Step::Item(*n),
            ast::ExpressionKind::Name(name) => self
                .binding(name)
                .map_or(Step::AnyItem, |binding| Step::ItemAt(binding.local)),
            _ => Step::AnyItem,
        }
    }

    fn add_change(&self, place: &ast::Expression, whole: bool, found: &mut Vec<Change>) {
        found.extend(self.written_key(place).map(|(key, _)| Change {
            place: key,
            whole,
            span: place.span,
        }));
    }

    fn changes(&self, block: &ast::Block, found: &mut Vec<Change>) {
        use ast::StatementKind as Ast;
        for statement in &block.statements {
            match &statement.kind {
                Ast::Store { name, value, .. } => {
                    self.changes_in(value, found);
                    found.extend(self.binding(&name.text).map(|binding| Change {
                        place: (binding.local, Vec::new()),
                        whole: true,
                        span: name.span,
                    }));
                }
                Ast::StoreInto { place, value } => {
                    self.changes_in(value, found);
                    self.add_change(place, true, found);
                }
                Ast::Print(value) | Ast::Call(value) => self.changes_in(value, found),
                Ast::Return(value) | Ast::Fail(value) => {
                    if let Some(value) = value {
                        self.changes_in(value, found);
                    }
                }
                Ast::If {
                    branches,
                    last_else,
                } => {
                    for branch in branches {
                        self.changes(&branch.body, found);
                    }
                    if let Some(last) = last_else {
                        self.changes(&last.body, found);
                    }
                }
                Ast::For { body, .. } | Ast::ForEach { body, .. } | Ast::While { body, .. } => {
                    self.changes(body, found);
                }
                Ast::Break | Ast::Continue | Ast::Foreign(_) => {}
            }
        }
    }

    /// A call only changes something as a whole line, or right before an
    /// `otherwise`. The ownership checker rejects all others.
    fn changes_in(&self, value: &ast::Expression, found: &mut Vec<Change>) {
        match &value.kind {
            ast::ExpressionKind::Otherwise(otherwise) => {
                self.changes_in(&otherwise.value, found);
                match &otherwise.instead {
                    ast::Instead::Value(value) => self.changes_in(value, found),
                    ast::Instead::Block(block) => self.changes(block, found),
                }
            }
            ast::ExpressionKind::Call {
                function,
                arguments,
            } => match function {
                Function::Defined(id) => {
                    let parameters = &self.headers.defined(*id).parameters;
                    let types = &self.signatures[id.0 as usize].parameters;
                    for ((place, parameter), ty) in arguments.iter().zip(parameters).zip(types) {
                        if parameter.mode == Mode::Change {
                            // Without a written type it could be either.
                            let whole = ty.is_none_or(|ty| self.types.inside(ty).is_some());
                            self.add_change(place, whole, found);
                        }
                    }
                }
                Function::Remove => self.add_change(&arguments[1], false, found),
                // The other items stay where they are.
                Function::Add => {}
                Function::Copy | Function::BuiltIn(_) | Function::Broken => {}
            },
            _ => {}
        }
    }

    /// Checks `if` and `while` conditions, and both sides of `and` and `or`.
    /// What is known if it is true, and if it is false, comes with it.
    pub(super) fn condition(
        &mut self,
        value: &'a ast::Expression,
        word: &str,
        code: Code,
    ) -> (Expression, Facts, Facts) {
        let (value, Outcomes { yes, no }) = self.reasoned(value);
        (self.true_or_false(value, word, code), yes, no)
    }

    fn true_or_false(&mut self, value: Expression, word: &str, code: Code) -> Expression {
        let value = self.present(value);
        if value.ty != Types::BOOL && value.ty != Types::UNKNOWN {
            let described = self.types.described(value.ty);
            let message = match code {
                Code::E0209 => {
                    format!("\"{word}\" needs something true or false, but this is {described}.")
                }
                _ => format!("\"{word}\" works on true and false, but this is {described}."),
            };
            let error = self.suggest_comparison(Diagnostic::new(code, value.span, message), &value);
            self.error(error);
        }
        value
    }

    /// Checks a value, following what its parts say about each other.
    pub(super) fn reasoned(&mut self, value: &'a ast::Expression) -> (Expression, Outcomes) {
        let whole = |kind| Expression {
            kind,
            ty: Types::BOOL,
            span: value.span,
        };
        match &value.kind {
            ast::ExpressionKind::Not(inner) => {
                let (inner, yes, no) = self.condition(inner, "not", Code::E0210);
                let kind = ExpressionKind::Not(Box::new(inner));
                (whole(kind), Outcomes { yes: no, no: yes })
            }
            ast::ExpressionKind::Binary {
                operator: operator @ (Operator::And | Operator::Or),
                left,
                right,
            } => {
                let is_and = *operator == Operator::And;
                let word = if is_and { "and" } else { "or" };
                let (left, Outcomes { yes, no }) = self.reasoned(left);
                let inner = self.types.inside(left.ty);
                if !is_and && inner.is_some_and(|inner| inner != Types::BOOL) {
                    // Other languages use "or" for this.
                    let error = Diagnostic::new(
                        Code::E0210,
                        left.span,
                        "\"or\" works on true and false, and doesn't replace what is missing.",
                    );
                    self.error(error.fix("write \"otherwise\" in place of \"or\"."));
                    self.expression(right);
                    return (self.unknown(value.span), Outcomes { yes, no });
                }
                let left = self.true_or_false(left, word, Code::E0210);
                // The right side only runs if the left one isn't the answer.
                let (more, answered) = if is_and { (yes, no) } else { (no, yes) };
                let before = std::mem::replace(&mut self.frame.facts, more);
                let (right, yes, no) = self.condition(right, word, Code::E0210);
                self.frame.facts = before;
                let (left, right) = (Box::new(left), Box::new(right));
                let either = |facts| meet(Some(answered), Some(facts)).unwrap_or_default();
                match is_and {
                    true => {
                        let no = either(no);
                        (
                            whole(ExpressionKind::And(left, right)),
                            Outcomes { yes, no },
                        )
                    }
                    false => {
                        let yes = either(yes);
                        (whole(ExpressionKind::Or(left, right)), Outcomes { yes, no })
                    }
                }
            }
            _ => {
                let value = self.expression(value);
                let outcomes = self.outcomes(&value);
                (value, outcomes)
            }
        }
    }

    /// What a comparison says about a place that may have nothing.
    fn outcomes(&mut self, value: &Expression) -> Outcomes {
        let mut yes = self.frame.facts.clone();
        let mut no = yes.clone();
        match &value.kind {
            ExpressionKind::IsThere(place) if self.types.inside(place.ty).is_some() => {
                self.learn(&mut yes, place, true, value.span);
                self.learn(&mut no, place, false, value.span);
            }
            ExpressionKind::Not(inner) => {
                let Outcomes { yes, no } = self.outcomes(inner);
                return Outcomes { yes: no, no: yes };
            }
            // What equals a value is there.
            ExpressionKind::Compare(compare @ (Compare::Is | Compare::IsNot), left, right)
                if self.types.inside(left.ty).is_some() =>
            {
                let place = match (self.is_there(left), self.is_there(right)) {
                    (false, true) => left,
                    (true, false) => right,
                    _ => return Outcomes { yes, no },
                };
                let equal = match compare {
                    Compare::Is => &mut yes,
                    _ => &mut no,
                };
                self.learn(equal, place, true, value.span);
            }
            _ => {}
        }
        Outcomes { yes, no }
    }

    /// Whether a value of a type that may be missing is known to be there.
    fn is_there(&self, value: &Expression) -> bool {
        let fact = || self.frame.facts.get(&key(value)?);
        matches!(value.kind, ExpressionKind::There(_)) || fact().is_some_and(|fact| fact.is_there)
    }

    // Values that may be missing

    /// Checks `value is nothing` and `value is not nothing`.
    pub(super) fn check_for_nothing(
        &mut self,
        span: Span,
        compare: Compare,
        value: &'a ast::Expression,
    ) -> Expression {
        let value = Self::whole_place(self.expression(value));
        // The same code may also run with a value that can be missing.
        let is_always_there = self.types.inside(value.ty).is_none() && value.ty != Types::UNKNOWN;
        if is_always_there && self.types_are_written() {
            let source = self.sources.text(value.span);
            let is_name = has_name(&value);
            let error = match value.ty {
                Types::NOTHING => {
                    Diagnostic::new(Code::E0247, span, "This compares nothing with itself.")
                }
                _ => {
                    let what = if is_name { source } else { "this" };
                    let message = format!(
                        "{what} is {}, so it is never nothing.",
                        self.types.described(value.ty)
                    );
                    let error = Diagnostic::new(Code::E0247, span, message);
                    match is_name {
                        true => error,
                        false => values::capitalized(error),
                    }
                }
            };
            let name = self.types.name(value.ty);
            self.error(match is_name {
                true => error.fix(format!(
                    "leave out this check, or write \"{name} or nothing\" where {source} gets its type."
                )),
                false => error.fix("leave out this check."),
            });
        }
        let is_there = Expression {
            kind: ExpressionKind::IsThere(Box::new(value)),
            ty: Types::BOOL,
            span,
        };
        match compare {
            Compare::IsNot => is_there,
            _ => Expression {
                kind: ExpressionKind::Not(Box::new(is_there)),
                ty: Types::BOOL,
                span,
            },
        }
    }

    /// Whether this code runs for one set of types only.
    fn types_are_written(&self) -> bool {
        self.frame.function.as_ref().is_none_or(|function| {
            let mut parameters = function.header.parameters.iter();
            parameters.all(|parameter| parameter.written_type.is_some())
        })
    }

    /// A value that has to be there. Reports an error if it may be missing.
    /// `nothing` itself is left to what checks the type.
    pub(super) fn present(&mut self, value: Expression) -> Expression {
        if self.types.inside(value.ty).is_none() {
            return value;
        }
        self.may_be_missing(&value);
        self.unknown(value.span)
    }

    /// A value of any type that has to be there.
    pub(super) fn something(&mut self, value: Expression) -> Expression {
        let value = self.not_nothing(value);
        self.present(value)
    }

    /// A value of any type, also one that may be missing. Only `nothing` itself
    /// has no type.
    pub(super) fn not_nothing(&mut self, value: Expression) -> Expression {
        if value.ty != Types::NOTHING {
            return value;
        }
        let error = Diagnostic::new(
            Code::E0248,
            value.span,
            "There has to be a value here, and this is nothing.",
        );
        self.error(error);
        self.unknown(value.span)
    }

    /// The sides of `is`, as the same type if only one of them may be missing.
    pub(super) fn fit_each_other(
        &mut self,
        left: Expression,
        right: Expression,
    ) -> (Expression, Expression) {
        if self.types.accepts(left.ty, right.ty) {
            let right = self.fitted(right, left.ty);
            return (left, right);
        }
        if self.types.accepts(right.ty, left.ty) {
            let left = self.fitted(left, right.ty);
            return (left, right);
        }
        // Numbers of two types can be equal, once both of them are there.
        let is_number = |ty| self.types.is_number(self.types.present(ty));
        match is_number(left.ty) && is_number(right.ty) {
            true => (self.present(left), self.present(right)),
            false => (left, right),
        }
    }

    /// Whether the only thing wrong with a value is that it may be missing.
    /// Reports that.
    pub(super) fn only_unchecked(&mut self, holds: TypeId, value: &Expression) -> bool {
        let inner = self.types.inside(value.ty);
        let is_unchecked = inner.is_some_and(|inner| self.types.accepts(holds, inner));
        if is_unchecked {
            self.may_be_missing(value);
        }
        is_unchecked
    }

    /// The error for using a value that may be missing.
    pub(super) fn may_be_missing(&mut self, value: &Expression) {
        if let ExpressionKind::Copy(inner) | ExpressionKind::Give(inner) = &value.kind {
            return self.may_be_missing(inner);
        }
        let source = self.sources.text(value.span);
        let key = key(value);
        let fact = key.as_ref().and_then(|key| self.frame.facts.get(key));
        if let Some(Fact { since, .. }) = fact {
            let line = self.line(*since);
            let message = format!("{source} is nothing here. Line {line} makes sure of that.");
            self.error(Diagnostic::new(Code::E0246, value.span, message));
            return;
        }
        let lost = key.as_ref().and_then(|key| self.frame.lost.get(key));
        let message = match (&key, lost) {
            (Some(_), Some(Lost { check, change })) => format!(
                "{source} may be nothing here. Line {} makes sure that it isn't, but line {} can change it after that.",
                self.line(*check),
                self.line(*change)
            ),
            (Some(_), None) => {
                format!("{source} may be nothing, so it needs a check before this.")
            }
            (None, _) => "This may be nothing, so it needs a check before it is used.".into(),
        };
        let error = Diagnostic::new(Code::E0246, value.span, message);
        let example = self.example(self.types.present(value.ty));
        let is_new = matches!(
            value.kind,
            ExpressionKind::Call(..) | ExpressionKind::Remove(_)
        );
        self.error(match key {
            Some(_) => error.fix(format!(
                "put this under \"if {source} is not nothing\", or write what to use instead: \"{source} otherwise {example}\"."
            )),
            None if is_new => error.fix(format!(
                "store it in a name and check that with \"is nothing\", or write what to use instead: \"{} otherwise {example}\".",
                source.trim_matches(['(', ')'])
            )),
            None if matches!(value.kind, ExpressionKind::Otherwise(_)) => error.fix(format!(
                "add one more \"otherwise\" with a value that is always there, like \"otherwise {example}\"."
            )),
            None => error.fix("store it in a name first, and check that with \"is nothing\"."),
        });
    }

    /// A value of this type to show in a fix.
    fn example(&self, ty: TypeId) -> &'static str {
        match self.types.get(ty) {
            _ if self.types.is_whole(ty) => "0",
            _ if self.types.is_decimal(ty) => "0.0",
            Type::Bool => "false",
            Type::Text => "\"none\"",
            Type::List(_) => "[]",
            _ => "...",
        }
    }

    /// A value as the type of the place it goes to, which accepts it.
    pub(super) fn fitted(&self, value: Expression, holds: TypeId) -> Expression {
        let can_be_there = self.types.inside(value.ty).is_none() && value.ty != Types::UNKNOWN;
        if self.types.inside(holds).is_none() || !can_be_there {
            return value;
        }
        let span = value.span;
        let kind = match value.kind {
            _ if value.ty == Types::NOTHING => ExpressionKind::Nothing,
            ExpressionKind::Inside(place) if place.ty == holds => return *place,
            _ => ExpressionKind::There(Box::new(value)),
        };
        Expression {
            kind,
            ty: holds,
            span,
        }
    }

    // Failures

    /// `problem`, the reason of the last failure.
    pub(super) fn problem(&mut self, span: Span) -> Expression {
        let Some(binding) = self.binding(PROBLEM) else {
            let error = Diagnostic::new(
                Code::E0256,
                span,
                "There is no problem here. It only exists after the \"otherwise\" of a call that failed.",
            );
            self.error(error);
            return self.unknown(span);
        };
        Expression {
            kind: ExpressionKind::Local(binding.local),
            ty: Types::TEXT,
            span,
        }
    }

    /// `fail "reason"`
    pub(super) fn fail(
        &mut self,
        span: Span,
        reason: Option<&'a ast::Expression>,
    ) -> StatementKind {
        let reason = match reason {
            Some(reason) => self.expression(reason),
            None if self.binding(PROBLEM).is_some() => self.problem(span),
            None => {
                let message = match self.frame.after_missing {
                    true => "A missing value comes without a reason, so there is none to pass on.",
                    false => "Nothing failed before this, so there is no reason to pass on.",
                };
                let error = Diagnostic::new(Code::E0256, span, message);
                self.error(error.fix("write one after it, such as: fail \"There is no goat.\""));
                self.unknown(span)
            }
        };
        if !self.only_unchecked(Types::TEXT, &reason) && !self.types.accepts(Types::TEXT, reason.ty)
        {
            let error = Diagnostic::new(
                Code::E0253,
                reason.span,
                format!(
                    "The reason after \"fail\" is a text, but this is {}.",
                    self.types.described(reason.ty)
                ),
            );
            self.error(error.fix("write what went wrong in words, between quotes."));
        }
        self.check_can_fail(span);
        StatementKind::Fail(self.leave(), reason)
    }

    /// A function that fails has to say so in its first line.
    fn check_can_fail(&mut self, span: Span) {
        let Some(function) = &self.frame.function else {
            return;
        };
        let header = function.header;
        if header.can_fail {
            return;
        }
        let error = Diagnostic::new(
            Code::E0251,
            span,
            format!(
                "{} can fail here, and its first line doesn't say so.",
                header.name
            ),
        );
        let written = self.instances[function.instance.0 as usize].result;
        self.error(match written {
            Some(result) if self.types.inside(result).is_some() => error.fix(format!(
                "write \"returns {} or fails\" there, or \"return nothing\" here.",
                self.types.name(self.types.present(result))
            )),
            Some(result) if !matches!(result, Types::NOTHING | Types::UNKNOWN) => error.fix(format!(
                "write \"returns {} or fails\" at its end.",
                self.types.name(result)
            )),
            _ => error.fix(
                "write \"returns nothing or fails\" at its end, or the type of what it returns in place of \"nothing\".",
            ),
        });
    }

    /// The error for a call that can fail in a line that doesn't deal with it.
    pub(super) fn not_handled(&mut self, name: &str, span: Span) {
        let error = match self.frame.before_otherwise {
            true => Diagnostic::new(
                Code::E0249,
                span,
                format!("{name} can fail, and it needs an \"otherwise\" right after it."),
            )
            .fix("store what it returns in a name first, or put ( ) around it and its own \"otherwise\"."),
            false => Diagnostic::new(
                Code::E0249,
                span,
                format!("{name} can fail, so this line has to say what happens then."),
            )
            .fix("write \"otherwise\" after the call, and then a value or an action such as \"fail\"."),
        };
        self.error(error);
    }

    /// Checks `value otherwise instead`. `needs_value` is false when it stands
    /// on its own line.
    pub(super) fn otherwise(
        &mut self,
        span: Span,
        written: &'a ast::Otherwise,
        wanted: Option<TypeId>,
        needs_value: bool,
    ) -> Expression {
        let errors = self.errors.len();
        let failing = self.failing(&written.value);
        let value = match failing {
            Some((id, arguments)) => {
                let handles = Handles {
                    failure: true,
                    no_value: !needs_value,
                };
                self.call(written.value.span, id, arguments, handles)
            }
            None => {
                let outer = std::mem::replace(&mut self.frame.before_otherwise, true);
                let value = self.expression_for(&written.value, wanted);
                self.frame.before_otherwise = outer;
                Self::whole_place(value)
            }
        };
        let gives = match failing {
            Some(_) => Some(value.ty),
            None => self.types.inside(value.ty),
        };
        let is_needed = gives.is_some() || self.errors.len() > errors;
        let gives = gives.unwrap_or(Types::UNKNOWN);

        let before = self.frame.facts.clone();
        if failing.is_none() {
            let mut facts = before.clone();
            self.learn(&mut facts, &value, false, written.word);
            self.frame.facts = facts;
        }
        // Each one has its own place, because one can be inside another.
        let problem = failing.map(|_| {
            self.frame.locals.push(LocalInfo {
                name: PROBLEM.into(),
                ty: Types::TEXT,
            });
            Local(self.frame.locals.len() as u32 - 1)
        });
        let binding = problem.map(|local| {
            let binding = Binding {
                local,
                ty: Types::TEXT,
                span: written.word,
                kind: Kind::Name,
                type_written: false,
                first_number: None,
                list: None,
            };
            (PROBLEM, binding)
        });
        let is_missing = failing.is_none();
        let outer = std::mem::replace(&mut self.frame.after_missing, is_missing);
        let (instead, ty) = match &written.instead {
            ast::Instead::Value(instead) => {
                self.frame.scopes.push(Scope::new());
                if let Some((name, binding)) = binding {
                    self.bind(name, binding);
                }
                self.frame.ending.extend(problem);
                let instead = match gives {
                    Types::NOTHING => self.expression(instead),
                    _ => self.next_to(instead, gives),
                };
                let ty = self.instead_type(gives, &instead, failing.is_some());
                let instead = self.handed_over(instead);
                let instead = self.fitted(instead, ty);
                self.frame
                    .ending
                    .truncate(self.frame.ending.len() - problem.iter().len());
                self.frame.scopes.pop();
                self.frame.facts = before;
                (Instead::Value(self.block_id(), instead), ty)
            }
            ast::Instead::Block(block) => {
                let ending = std::mem::take(&mut self.frame.ending);
                let (block, inside) = self.block(written.word, block, binding);
                self.frame.ending = ending;
                let can_go_on = gives == Types::NOTHING && !needs_value;
                if !inside.leaves && !can_go_on && is_needed {
                    self.must_leave(written.word);
                }
                let after = (!inside.leaves).then(|| std::mem::take(&mut self.frame.facts));
                self.frame.facts = meet(Some(before), after).unwrap_or_default();
                for name in inside.scope.into_keys().filter(|name| name != PROBLEM) {
                    let start = written.word;
                    self.frame.gone.insert(name, Gone::Otherwise { start });
                }
                (Instead::Block(block), gives)
            }
        };
        self.frame.after_missing = outer;
        if !is_needed {
            if self.types_are_written() {
                self.not_needed(&value, written.word);
            }
            return value;
        }
        Expression {
            kind: ExpressionKind::Otherwise(Box::new(Otherwise {
                value,
                problem,
                instead,
            })),
            ty,
            span,
        }
    }

    /// The function and its arguments, if this is a call that can fail.
    pub(super) fn failing(
        &self,
        value: &'a ast::Expression,
    ) -> Option<(FunctionId, &'a [ast::Expression])> {
        match &value.kind {
            ast::ExpressionKind::Call {
                function: Function::Defined(id),
                arguments,
            } if self.headers.defined(*id).can_fail => Some((*id, arguments)),
            _ => None,
        }
    }

    /// The type of `value otherwise instead`, where the value gives `gives`.
    fn instead_type(&mut self, gives: TypeId, instead: &Expression, failed: bool) -> TypeId {
        if gives == Types::NOTHING {
            let error = Diagnostic::new(
                Code::E0224,
                instead.span,
                "The call before this \"otherwise\" returns nothing, so there is no value to replace.",
            );
            self.error(error.fix("write what to do instead on its own line under this one."));
            return Types::UNKNOWN;
        }
        if instead.ty == Types::NOTHING {
            if !failed && gives != Types::UNKNOWN {
                let error = Diagnostic::new(
                    Code::E0250,
                    instead.span,
                    "This may already be nothing, so \"otherwise nothing\" changes nothing.",
                );
                self.error(error.fix("leave out \"otherwise nothing\"."));
            }
            return self.types.maybe_of(gives);
        }
        if gives == Types::UNKNOWN || self.types.accepts(instead.ty, gives) {
            return instead.ty;
        }
        if !self.types.accepts(gives, instead.ty) {
            let error = Diagnostic::new(
                Code::E0254,
                instead.span,
                format!(
                    "This takes the place of {}, but it is {}.",
                    self.types.described(gives),
                    self.types.described(instead.ty)
                ),
            );
            self.error_with_conversion(error, gives, instead);
        }
        gives
    }

    /// `problem` ends with its `otherwise`, so as the value there it has to
    /// move out.
    fn handed_over(&self, value: Expression) -> Expression {
        match value.kind {
            ExpressionKind::Local(local) if self.frame.ending.contains(&local) => Expression {
                kind: ExpressionKind::HandOver(local),
                ..value
            },
            _ => value,
        }
    }

    fn must_leave(&mut self, word: Span) {
        let mut ways = Vec::new();
        if self.frame.function.is_some() {
            ways.push("\"return\"");
        }
        if !self.frame.loops.is_empty() {
            ways.extend(["\"continue\"", "\"break\""]);
        }
        ways.push("\"fail\"");
        let ways = match &ways[..] {
            [only] => only.to_string(),
            [first @ .., last] => format!("{} or {last}", first.join(", ")),
            [] => unreachable!("anything can fail"),
        };
        let error = Diagnostic::new(
            Code::E0255,
            word,
            "The lines under this \"otherwise\" can reach their end, and then there is no value for this line.",
        );
        self.error(error.fix(format!(
            "end them with {ways}, or write a value after \"otherwise\"."
        )));
    }

    fn not_needed(&mut self, value: &Expression, word: Span) {
        if let ExpressionKind::Item(..) | ExpressionKind::Remove(_) = value.kind {
            let error = Diagnostic::new(
                Code::E0250,
                word,
                "An item that isn't in the list stops the program, so \"otherwise\" never does anything here.",
            );
            self.error(error.fix(
                "compare the position with \"count of\" the list before this, and leave out \"otherwise\".",
            ));
            return;
        }
        let what = match has_name(value) {
            true => self.sources.text(value.span),
            false => "What comes before this",
        };
        let error = Diagnostic::new(
            Code::E0250,
            word,
            format!(
                "{what} can't be missing and can't fail, so \"otherwise\" never does anything."
            ),
        );
        self.error(error.fix("leave out \"otherwise\" and what follows it."));
    }

    /// `check of n otherwise ...` on its own line.
    pub(super) fn otherwise_statement(
        &mut self,
        span: Span,
        written: &'a ast::Otherwise,
    ) -> Option<StatementKind> {
        let Some((id, _)) = self.failing(&written.value) else {
            let errors = self.errors.len();
            let call = self.call_statement(&written.value)?;
            let ty = match &call {
                StatementKind::Call(value) => value.ty,
                _ => Types::NOTHING,
            };
            if self.errors.len() == errors {
                let value = Expression {
                    ty,
                    ..self.unknown(written.value.span)
                };
                self.not_needed(&value, written.word);
            }
            return None;
        };
        let value = self.otherwise(span, written, None, false);
        let ExpressionKind::Otherwise(checked) = &value.kind else {
            unreachable!("the call can fail");
        };
        if !matches!(checked.value.ty, Types::NOTHING | Types::UNKNOWN) {
            self.unused_result(written.value.span, id);
        }
        Some(StatementKind::Call(value))
    }
}
