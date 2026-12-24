//! What is known about values that may be missing, and about the shapes of
//! choices.
//!
//! A check such as `found is nothing` says something about what runs after it.
//! The checker carries that along as facts about names and what is in them.
//! Every path starts with the facts from before it, and where paths meet, only
//! what holds on all of them is left.

use std::collections::BTreeMap;
use std::rc::Rc;

use super::*;

/// A step from a name into what it holds.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) enum Step {
    Field(u32),
    /// The item at this position, or the value with this number as its key.
    Item(i128),
    /// The value with this text as its key.
    Key(Rc<str>),
    /// The item at the position or with the key that a name holds.
    ItemAt(Local),
    /// An item at a position that takes some math.
    AnyItem,
    /// Into a value that may be missing, for what is known about the value
    /// itself. It only comes last.
    Inside,
}

impl Step {
    /// Whether two steps from the same place can lead to the same one.
    fn may_be(&self, other: &Step) -> bool {
        match (self, other) {
            (Step::Field(a), Step::Field(b)) => a == b,
            (Step::Item(a), Step::Item(b)) => a == b,
            (Step::Key(a), Step::Key(b)) => a == b,
            (Step::Inside, Step::Inside) => true,
            (Step::Field(_) | Step::Inside, _) | (_, Step::Field(_) | Step::Inside) => false,
            _ => true,
        }
    }
}

/// A name, or a part of what it holds.
pub(super) type Key = (Local, Vec<Step>);

#[derive(Clone, PartialEq)]
pub(super) enum What {
    /// It may be missing in general, but not here.
    There,
    Missing,
    /// It has one of these shapes, in order.
    Shapes(Vec<u32>),
}

#[derive(Clone)]
pub(super) struct Fact {
    pub what: What,
    /// The check or the store that settled it.
    pub since: Span,
}

impl Fact {
    /// What is still known if one of the two holds.
    fn or(self, other: &Fact) -> Option<Fact> {
        let what = match (self.what, &other.what) {
            (What::Shapes(mut shapes), What::Shapes(others)) => {
                shapes.extend(others);
                shapes.sort_unstable();
                shapes.dedup();
                What::Shapes(shapes)
            }
            (what, other) if what == *other => what,
            _ => return None,
        };
        Some(Fact { what, ..self })
    }
}

pub(super) type Facts = BTreeMap<Key, Fact>;

/// The checks that no longer count.
pub(super) type Losses = HashMap<Key, Lost>;

/// A check that no longer counts.
#[derive(Clone, Copy)]
pub(super) struct Lost {
    pub check: Span,
    pub change: Span,
}

/// What is known after a value turned out to be true, and to be false.
pub(super) struct Outcomes {
    yes: Facts,
    no: Facts,
}

/// What holds on both of two paths. A path that can't happen is missing.
pub(super) fn meet(a: Option<Facts>, b: Option<Facts>) -> Option<Facts> {
    match (a, b) {
        (Some(a), Some(b)) => {
            let both = a.into_iter().filter_map(|(key, fact)| {
                let fact = fact.or(b.get(&key)?)?;
                Some((key, fact))
            });
            Some(both.collect())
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
        let may_be = |(a, b): (&Step, &Step)| a.may_be(b);
        let is_part =
            other == local && steps.len() >= path.len() && steps.iter().zip(path).all(may_be);
        let is_moved = path.is_empty() && steps.contains(&Step::ItemAt(*local));
        let is_forgotten = is_moved || is_part && (whole || steps.len() > path.len());
        if is_forgotten && fact.what != What::Missing {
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
        ExpressionKind::Item(list, position) | ExpressionKind::Entry(list, position) => {
            (list, step_to(position))
        }
        _ => return None,
    };
    let (local, mut steps) = place_of(inner)?;
    steps.push(step);
    Some((local, steps))
}

fn step_to(position: &Expression) -> Step {
    match &position.kind {
        ExpressionKind::Whole(n) => Step::Item(*n),
        ExpressionKind::Text(pieces) => match &pieces[..] {
            [] => Step::Key("".into()),
            [Piece::Letters(letters)] => Step::Key(letters[..].into()),
            _ => Step::AnyItem,
        },
        ExpressionKind::Local(local) => Step::ItemAt(*local),
        ExpressionKind::Convert(inner)
        | ExpressionKind::Inside(inner)
        | ExpressionKind::There(inner) => step_to(inner),
        _ => Step::AnyItem,
    }
}

/// The place of a value, if facts about it can be remembered.
pub(super) fn key(value: &Expression) -> Option<Key> {
    place_of(value).filter(|(_, steps)| !steps.contains(&Step::AnyItem))
}

/// The place of a value for what is known about its shape. Whether it is there
/// is something else.
pub(super) fn shape_key(value: &Expression) -> Option<Key> {
    let (local, mut steps) = key(value)?;
    if matches!(value.kind, ExpressionKind::Inside(_)) {
        steps.push(Step::Inside);
    }
    Some((local, steps))
}

/// Whether it is a name or a field, whose type is written somewhere.
pub(super) fn has_name(value: &Expression) -> bool {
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
    /// A place that may have nothing, as the value in it if that is known to
    /// be there.
    pub(super) fn narrowed(&self, value: Expression) -> Expression {
        let Some(ty) = self.types.inside(value.ty) else {
            return value;
        };
        if !self.is_there(&value) {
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

    pub(super) fn learn(&mut self, facts: &mut Facts, key: Option<Key>, what: What, since: Span) {
        if let Some(key) = key {
            self.frame.lost.remove(&key);
            facts.insert(key, Fact { what, since });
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
        let since = place.span;
        let mut shape_key = shape_key(place);
        let mut value = value;
        match &value.kind {
            ExpressionKind::Nothing => self.learn(&mut facts, key(place), What::Missing, since),
            ExpressionKind::There(inner) => {
                self.learn(&mut facts, key(place), What::There, since);
                if let Some((_, steps)) = &mut shape_key {
                    steps.push(Step::Inside);
                }
                value = inner;
            }
            _ => {}
        }
        if let ExpressionKind::Shape(shape, _) = value.kind {
            self.learn(&mut facts, shape_key, What::Shapes(vec![shape]), since);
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
            ExpressionKind::Field(inner, field) if !self.has_field(inner, *field) => {
                let source = self.sources.text(inner.span);
                let error = Diagnostic::new(
                    Code::E0262,
                    inner.span,
                    format!(
                        "Once the value on this line is worked out, {source} may have another shape."
                    ),
                );
                self.error(error.fix(format!(
                    "store the value in a name first, and then check {source} again."
                )));
            }
            ExpressionKind::Inside(inner)
            | ExpressionKind::Field(inner, _)
            | ExpressionKind::Item(inner, _)
            | ExpressionKind::Entry(inner, _) => self.still_there(inner),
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
    /// don't exist yet have none. It ends at a choice, whose fields depend on
    /// its shape, and then there is no type.
    fn written_key(&self, place: &ast::Expression) -> Option<(Key, Option<TypeId>)> {
        match &place.kind {
            ast::ExpressionKind::Name(name) => {
                let binding = self.binding(name)?;
                Some(((binding.local, Vec::new()), Some(binding.ty)))
            }
            ast::ExpressionKind::Field(inner, name) => {
                let ((local, mut steps), ty) = self.written_key(inner)?;
                let ty = ty.map(|ty| self.types.present(ty));
                let ty = ty.filter(|ty| self.types.shapes(*ty).is_empty());
                let Some(ty) = ty else {
                    return Some(((local, steps), None));
                };
                let fields = self.types.fields(ty);
                let at = fields.iter().position(|field| field.name == name.text)?;
                steps.push(Step::Field(at as u32));
                Some(((local, steps), Some(fields[at].ty)))
            }
            ast::ExpressionKind::Item(list, position) => {
                let ((local, mut steps), ty) = self.written_key(list)?;
                let Some(ty) = ty else {
                    return Some(((local, steps), None));
                };
                let item = match self.types.get(self.types.present(ty)) {
                    Type::List(item) | Type::Map(_, item) => item,
                    _ => return None,
                };
                steps.push(self.written_step(position));
                Some(((local, steps), Some(item)))
            }
            _ => None,
        }
    }

    fn written_step(&self, position: &ast::Expression) -> Step {
        match &position.kind {
            ast::ExpressionKind::Whole(n) => Step::Item(*n),
            ast::ExpressionKind::Text(pieces) => match &pieces[..] {
                [] => Step::Key("".into()),
                [ast::TextPiece::Letters(letters)] => Step::Key(letters[..].into()),
                _ => Step::AnyItem,
            },
            ast::ExpressionKind::Name(name) => self
                .binding(name)
                .map_or(Step::AnyItem, |binding| Step::ItemAt(binding.local)),
            _ => Step::AnyItem,
        }
    }

    fn add_change(&self, place: &ast::Expression, whole: bool, found: &mut Vec<Change>) {
        found.extend(self.written_key(place).map(|(key, ty)| Change {
            place: key,
            whole: whole && ty.is_some(),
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
                Ast::Match {
                    arms, last_else, ..
                } => {
                    for arm in arms {
                        self.changes(&arm.body, found);
                    }
                    if let Some(last) = last_else {
                        self.changes(&last.body, found);
                    }
                }
                Ast::For { body, .. } | Ast::ForEach { body, .. } | Ast::While { body, .. } => {
                    self.changes(body, found);
                }
                Ast::Test { body, .. } => self.changes(body, found),
                Ast::Check(value) | Ast::CheckFails { call: value, .. } => {
                    self.changes_in(value, found);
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
                Function::Add | Function::RemoveValue => {}
                Function::Copy | Function::BuiltIn(_) | Function::Value | Function::Broken => {}
            },
            ast::ExpressionKind::CallValue {
                modes, arguments, ..
            } => {
                for (place, mode) in arguments.iter().zip(modes) {
                    if *mode == Mode::Change {
                        self.add_change(place, true, found);
                    }
                }
            }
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

    /// `x is 5 or 6` is an error about 6, which says to repeat what comes before
    /// it.
    fn suggest_repeating(&mut self, errors: usize, left: &Expression, right: Span) {
        let mut last = left;
        while let ExpressionKind::Or(_, inner) = &last.kind {
            last = inner;
        }
        let compared = match &last.kind {
            ExpressionKind::Compare(Compare::Is, value, _) => value.span,
            ExpressionKind::IsShape(value, _) => value.span,
            _ => return,
        };
        let source = self.sources;
        let fix = format!(
            "write \"{} is {}\".",
            source.text(compared),
            source.text(right)
        );
        if let Some(error) = self
            .errors
            .get_mut(errors..)
            .and_then(|new| new.first_mut())
            && error.span == right
        {
            error.fix = Some(fix);
            error.edits.clear();
        }
    }

    pub(super) fn true_or_false(
        &mut self,
        value: Expression,
        word: &str,
        code: Code,
    ) -> Expression {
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

    /// What is known if this condition is true, and if it is false.
    pub(super) fn outcomes_of(&mut self, condition: &Expression) -> (Facts, Facts) {
        let Outcomes { yes, no } = self.outcomes(condition);
        (yes, no)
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
                let errors = self.errors.len();
                let (typed_right, yes, no) = self.condition(right, word, Code::E0210);
                if !is_and && typed_right.ty != Types::BOOL {
                    self.suggest_repeating(errors, &left, right.span);
                }
                let right = typed_right;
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
                self.learn(&mut yes, key(place), What::There, value.span);
                self.learn(&mut no, key(place), What::Missing, value.span);
            }
            ExpressionKind::IsShape(place, asked) => {
                let (these, others) = self.divided(place, asked);
                let key = shape_key(place);
                self.learn(&mut yes, key.clone(), What::Shapes(these), value.span);
                if !others.is_empty() {
                    self.learn(&mut no, key, What::Shapes(others), value.span);
                }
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
                self.learn(equal, key(place), What::There, value.span);
            }
            _ => {}
        }
        Outcomes { yes, no }
    }

    /// Whether a value of a type that may be missing is known to be there.
    fn is_there(&self, value: &Expression) -> bool {
        let fact = || self.frame.facts.get(&key(value)?);
        matches!(value.kind, ExpressionKind::There(_))
            || fact().is_some_and(|fact| fact.what == What::There)
    }
}
