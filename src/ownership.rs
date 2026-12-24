//! The ownership checker (SPEC.md section 11).
//!
//! Every list, text, and thing that holds one has a single owner. This stage
//! follows each value along every path through a function. It rejects a program
//! that uses a value after giving it away, gives away what it doesn't own, or
//! changes something that is still in use, and it works out where each value is
//! freed.
//!
//! What gives its value away is empty until something new is stored there. That
//! is allowed anywhere, as long as nothing can come across the empty place: a
//! loop fills it before going round again, and a function fills what belongs to
//! its caller before it ends.

use std::collections::{BTreeMap, HashMap};

use crate::ast::Mode;
use crate::diagnostic::{Code, Diagnostic, Edit};
use crate::source::{Sources, Span};
use crate::typed::*;
use crate::types::{Type, TypeId, Types};

/// Which values to free in one body.
///
/// Whether a place still has its value is always known here, so a running
/// program never has to keep track: where two paths meet and only one of them
/// gave a value away, the other one frees it.
#[derive(Default)]
pub struct Frees {
    /// When a block reaches its end.
    pub at_end: HashMap<BlockId, Vec<Place>>,
    /// When an `if` without `else` runs none of its branches, or what is after
    /// an `otherwise` doesn't run. This goes by the first branch, or by what is
    /// after the `otherwise`.
    pub at_skip: HashMap<BlockId, Vec<Place>>,
    /// When a loop ends without `break`. This goes by its body.
    pub at_done: HashMap<BlockId, Vec<Place>>,
    /// When `break`, `continue`, `return` or `fail` leaves the blocks it is in.
    pub on_leave: HashMap<LeaveId, Vec<Place>>,
    /// What a store replaces, for a place that gave away all or some of it.
    /// Every other store frees the whole old value.
    pub before_store: HashMap<StoreId, Vec<Place>>,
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
        state: State::default(),
        in_use: Vec::new(),
        after: None,
        around: None,
        leaving: "return",
        refilled: Vec::new(),
    };
    let taken = body.parameters.iter().filter(|p| p.mode == Mode::Take);
    let open = OpenBlock {
        locals: taken.map(|parameter| parameter.local).collect(),
        ..OpenBlock::default()
    };
    checker.block(&body.block, open, &[]);
    checker.check_filled(None);
    (checker.frees, checker.errors)
}

#[derive(Default)]
struct OpenBlock {
    /// The names created in it.
    locals: Vec<Local>,
    /// For the body of a loop.
    going_round: Option<Round>,
}

/// What a loop needs to go round again, and what it knows when it ends.
#[derive(Default)]
struct Round {
    /// What was empty when it started.
    before: Empty,
    /// Every `break`, and what is empty there.
    breaks: Vec<(LeaveId, Empty)>,
}

/// The places that gave their value away. None of them is inside another.
type Empty = BTreeMap<Place, Given>;

/// What is known at one point of a path through the body.
#[derive(Clone, Default)]
struct State {
    given: Empty,
    /// Nothing after this point runs.
    ended: bool,
}

#[derive(Clone, Copy)]
struct Given {
    /// `give temps`
    span: Span,
    /// `temps`
    value: Span,
    /// The call or line it is in.
    around: Span,
    /// Whether it is a text. A copy of anything else can be a surprise.
    is_text: bool,
}

/// A loop over a list or a text that is going on.
struct ListLoop {
    /// Its names, which borrow from the list.
    variables: Vec<Local>,
    /// Missing in a function that nothing calls, when its type isn't known.
    list: Option<Place>,
    ty: TypeId,
    span: Span,
}

/// Something that the unfinished part of a line has looked up and still needs.
struct InUse {
    place: Place,
    span: Span,
    is_change: bool,
}

/// Where a value is kept, for the words of an error.
#[derive(Clone, Copy)]
enum Into<'a> {
    Name(&'a str),
    /// A value of a call.
    Call,
    /// An item or a field.
    Part,
}

/// A name, or a part of what it holds.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Place {
    pub local: Local,
    pub steps: Vec<Step>,
}

/// One step into a value. Which item it is can't be known here, so every item
/// of a list counts as the same one.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Step {
    Field(u32),
    Item,
    /// The memory of a field that is apart, without what was in it. Only the
    /// last step of something to free is one.
    Memory,
}

impl Place {
    fn all_of(local: Local) -> Place {
        Place {
            local,
            steps: Vec::new(),
        }
    }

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
                ExpressionKind::Item(inner, _) | ExpressionKind::Entry(inner, _) => {
                    steps.push(Step::Item);
                    inner
                }
                ExpressionKind::Inside(inner) => inner,
                _ => return None,
            };
        }
    }

    /// Whether one of them is inside the other, or they are the same.
    fn overlaps(&self, other: &Place) -> bool {
        self.local == other.local && self.steps.iter().zip(&other.steps).all(|(a, b)| a == b)
    }

    /// Whether `other` is this place, or part of it.
    fn contains(&self, other: &Place) -> bool {
        self.local == other.local && other.steps.starts_with(&self.steps)
    }

    fn is_in_list(&self) -> bool {
        self.steps.contains(&Step::Item)
    }
}

/// Adds a place to those that are empty.
fn add_empty(empty: &mut Empty, place: &Place, given: Given) {
    if !empty.keys().any(|other| other.contains(place)) {
        empty.retain(|other, _| !place.contains(other));
        empty.insert(place.clone(), given);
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
    state: State,
    in_use: Vec<InUse>,
    /// Inside the right side of this word, which only runs sometimes.
    after: Option<&'static str>,
    /// The call or line being checked.
    around: Option<Span>,
    /// How this line leaves the function: "return" or "fail".
    leaving: &'static str,
    /// Names that this line or the one after it gives a new value.
    refilled: Vec<Local>,
}

impl<'a> Checker<'a> {
    // Blocks and paths

    /// `keeps` are the names that move to the block around this one.
    fn block(&mut self, block: &Block, open: OpenBlock, keeps: &[Local]) {
        self.open.push(open);
        for (at, statement) in block.statements.iter().enumerate() {
            let next = block
                .statements
                .get(at..at + 2)
                .unwrap_or(&block.statements[at..]);
            let stored = next.iter().filter_map(|statement| match &statement.kind {
                StatementKind::Store { local, .. } => Some(*local),
                _ => None,
            });
            self.refilled = stored.collect();
            self.statement(statement);
        }
        let open = self.open.last_mut().expect("pushed above");
        open.locals.retain(|local| !keeps.contains(local));
        let locals: Vec<Local> = open.locals.iter().rev().copied().collect();
        let is_loop = open.going_round.is_some();
        let frees = match is_loop {
            true => {
                self.check_round();
                self.before_next_round()
            }
            false => self.full_locals(&locals),
        };
        self.frees.at_end.insert(block.id, frees);
        if !is_loop {
            self.open.pop();
            self.forget(&locals);
        }
    }

    /// Names that end can't be empty any more.
    fn forget(&mut self, locals: &[Local]) {
        let given = &mut self.state.given;
        given.retain(|place, _| !locals.contains(&place.local));
    }

    /// The body of a loop. It may not run at all, or run again, so each time
    /// round it starts with the same places empty.
    fn loop_body(&mut self, body: &Block) {
        let before = self.state.clone();
        let open = OpenBlock {
            locals: Vec::new(),
            going_round: Some(Round {
                before: before.given.clone(),
                breaks: Vec::new(),
            }),
        };
        self.block(body, open, &[]);
        let open = self.open.pop().expect("a loop leaves its block open");
        let round = open.going_round.expect("set above");

        // What is empty after it on one of the ways out is empty on all.
        let mut after = before.given.clone();
        for (_, empty) in &round.breaks {
            for (place, given) in empty {
                add_empty(&mut after, place, *given);
            }
        }
        for (id, empty) in &round.breaks {
            let frees = self.full_parts(after.keys(), empty);
            let on_leave = self.frees.on_leave.get_mut(id);
            on_leave.expect("the loop was checked").extend(frees);
        }
        let frees = self.full_parts(after.keys(), &before.given);
        self.frees.at_done.insert(body.id, frees);
        self.state = State {
            given: after,
            ..before
        };
    }

    fn create(&mut self, local: Local) {
        self.forget(&[local]);
        let block = self.open.last_mut().expect("a block is open");
        block.locals.push(local);
    }

    /// What there is to free in these places when others are empty.
    fn full_parts<'p>(
        &self,
        places: impl IntoIterator<Item = &'p Place>,
        empty: &Empty,
    ) -> Vec<Place> {
        let mut full = Vec::new();
        for place in places {
            let mut ty = self.body.local(place.local).ty;
            for step in &place.steps {
                let Step::Field(field) = step else {
                    unreachable!("an item of a list is never empty");
                };
                ty = self.types.fields(self.types.present(ty))[*field as usize].ty;
            }
            self.add_full(place.clone(), ty, empty, &mut full);
        }
        full
    }

    fn add_full(&self, place: Place, ty: TypeId, empty: &Empty, full: &mut Vec<Place>) {
        if self.types.copies_freely(ty) || empty.keys().any(|other| other.contains(&place)) {
            return;
        }
        if !empty.keys().any(|other| place.contains(other)) {
            full.push(place);
            return;
        }
        for (field, info) in (0..).zip(self.types.fields(self.types.present(ty))) {
            let mut part = place.clone();
            part.steps.push(Step::Field(field));
            self.add_full(part.clone(), info.ty, empty, full);
            if info.apart.is_some() {
                part.steps.push(Step::Memory);
                full.push(part);
            }
        }
    }

    fn full_locals(&self, locals: &[Local]) -> Vec<Place> {
        let places: Vec<Place> = locals.iter().copied().map(Place::all_of).collect();
        self.full_parts(&places, &self.state.given)
    }

    /// Everything to free when all open blocks end, or only those inside the
    /// innermost loop.
    fn owned(&self, only_loop: bool) -> Vec<Place> {
        let mut locals = Vec::new();
        for block in self.open.iter().rev() {
            locals.extend(block.locals.iter().rev());
            if block.going_round.is_some() && only_loop {
                break;
            }
        }
        self.full_locals(&locals)
    }

    fn round(&mut self) -> &mut Round {
        let mut blocks = self.open.iter_mut().rev();
        let round = blocks.find_map(|block| block.going_round.as_mut());
        round.expect("inside a loop")
    }

    /// Everything to free before the innermost loop goes round again.
    fn before_next_round(&mut self) -> Vec<Place> {
        let round = std::mem::take(self.round());
        let mut frees = self.owned(true);
        frees.extend(self.full_parts(round.before.keys(), &self.state.given));
        *self.round() = round;
        frees
    }

    /// What was full when the loop started has to be full again before the next
    /// time round.
    fn check_round(&mut self) {
        if self.state.ended {
            return;
        }
        let round = std::mem::take(self.round());
        for (place, given) in &self.state.given {
            let was_empty = round.before.keys().any(|empty| empty.contains(place));
            if self.is_outside_loop(place.local) && !was_empty && !self.reported(given.span) {
                let what = self.sources.text(given.value);
                let error = Diagnostic::new(
                    Code::E0309,
                    given.span,
                    format!(
                        "{what} is from before this loop, so the next time round there is nothing left to give away."
                    ),
                );
                let copy = format!("copy of {}", self.sources.text(given.value));
                let error = error.fix(format!(
                    "write \"{copy}\", or store a new value in {what} after this."
                ));
                self.errors.push(error);
            }
        }
        *self.round() = round;
    }

    /// Whether this is already an error on another path.
    fn reported(&self, span: Span) -> bool {
        self.errors.iter().any(|error| error.span == span)
    }

    /// A function only borrows what it may change, so the caller has to find a
    /// value there when the function ends.
    /// `leaves` is the line that ends it, unless that is the last one.
    fn check_filled(&mut self, leaves: Option<Span>) {
        if self.state.ended {
            return;
        }
        for (place, given) in &self.state.given {
            if self.mode(place.local) != Some(Mode::Change) || self.reported(given.span) {
                continue;
            }
            let source = self.sources.text(given.value);
            let what = match place.steps.is_empty() {
                true => "it",
                false => source,
            };
            let name = self.name(place.local);
            let function = &self.body.name_text;
            let copy = format!("copy of {}", self.sources.text(given.value));
            // It can end in several places, and one of them may be easy to miss.
            let given_line = self.sources.line(given.span);
            let line = leaves.map(|span| self.sources.line(span));
            let (end, when) = match line.filter(|line| *line > given_line) {
                Some(line) => (
                    format!("ends on line {line}"),
                    format!("before line {line}"),
                ),
                None => ("ends".into(), "after this".into()),
            };
            let error = Diagnostic::new(
                Code::E0311,
                given.span,
                format!(
                    "{name} belongs to whoever called {function}, so {what} needs a new value before {function} {end}."
                ),
            );
            let error = error.fix(format!(
                "store a new value in {source} {when}, or write \"{copy}\"."
            ));
            self.errors.push(error);
        }
    }

    /// Brings the paths of an `if` or `otherwise` together. A value given away on one of them
    /// counts as given away, so the others free it.
    fn join(&mut self, first: BlockId, paths: Vec<(Option<BlockId>, State)>) {
        let mut joined = State {
            ended: paths.iter().all(|(_, path)| path.ended),
            ..State::default()
        };
        for (_, path) in paths.iter().filter(|(_, path)| !path.ended) {
            for (place, given) in &path.given {
                add_empty(&mut joined.given, place, *given);
            }
        }
        for (block, path) in paths {
            let frees = match path.ended {
                true => Vec::new(),
                false => self.full_parts(joined.given.keys(), &path.given),
            };
            match block {
                Some(block) => {
                    let at_end = self.frees.at_end.get_mut(&block);
                    at_end.expect("the block was checked").extend(frees);
                }
                None => {
                    self.frees.at_skip.insert(first, frees);
                }
            }
        }
        self.state = joined;
    }

    fn statement(&mut self, statement: &Statement) {
        self.around = Some(statement.span);
        match &statement.kind {
            StatementKind::Store {
                id,
                local,
                creates,
                value,
            } => {
                let name = &self.body.local(*local).name;
                self.keep_whole(value, Into::Name(name));
                if *creates {
                    self.create(*local);
                    return;
                }
                let place = Place::all_of(*local);
                self.check_change(&place, statement.span);
                self.fill(*id, &place);
            }
            StatementKind::StoreInto { id, place, value } => {
                self.positions(place);
                self.keep_whole(value, Into::Part);
                if let Some(stored) = Place::of(place) {
                    // Only what is around it has to be there.
                    let around = |empty: &Place| !stored.contains(empty);
                    self.check_full(place, &stored, around);
                    self.check_change(&stored, place.span);
                    self.fill(*id, &stored);
                }
            }
            StatementKind::StoreEntry { map, key, value } => {
                self.positions(map);
                self.look(key);
                self.keep_whole(value, Into::Part);
                self.change(map);
            }
            StatementKind::RemoveValue { set, value } => {
                self.look(value);
                self.positions(set);
                self.change(set);
            }
            StatementKind::SetConstant(_, value) => self.keep(value, Into::Part),
            StatementKind::Add { list, value } => {
                self.keep(value, Into::Call);
                self.positions(list);
                self.change(list);
            }
            StatementKind::Print(pieces) => match &pieces[..] {
                [Piece::Value(value)] => self.whole(value),
                _ => self.pieces(pieces),
            },
            StatementKind::Call(call) => self.whole(call),
            StatementKind::If {
                branches,
                last_else,
                keeps,
            } => {
                let mut paths = Vec::new();
                for (condition, body) in branches {
                    self.around = Some(condition.span);
                    self.look(condition);
                    let start = self.state.clone();
                    self.block(body, OpenBlock::default(), keeps);
                    let end = std::mem::replace(&mut self.state, start);
                    paths.push((Some(body.id), end));
                }
                if let Some(body) = last_else {
                    self.block(body, OpenBlock::default(), keeps);
                }
                let last = last_else.as_ref().map(|body| body.id);
                paths.push((last, std::mem::take(&mut self.state)));
                self.join(branches[0].1.id, paths);
                let block = self.open.last_mut().expect("a block is open");
                block.locals.extend(keeps);
            }
            StatementKind::Block {
                condition,
                body,
                keeps,
            } => {
                self.look(condition);
                self.block(body, OpenBlock::default(), keeps);
                let block = self.open.last_mut().expect("a block is open");
                block.locals.extend(keeps);
            }
            StatementKind::For { from, to, body, .. } => {
                self.look(from);
                self.look(to);
                self.loop_body(body);
            }
            StatementKind::ForEach {
                item,
                at,
                holder,
                list,
                body,
                is_parallel: _,
            } => {
                // The holder belongs to the loop, but `continue` keeps it.
                self.open.push(OpenBlock::default());
                if let Some((holder, value)) = holder {
                    match &value.kind {
                        // The holder owns whichever of the two it gets.
                        ExpressionKind::Otherwise(_) => self.keep(value, Into::Part),
                        _ => self.look(value),
                    }
                    self.create(*holder);
                }
                self.look(list);
                self.loops.push(ListLoop {
                    variables: item.iter().chain(at).copied().collect(),
                    list: Place::of(list),
                    ty: list.ty,
                    span: list.span,
                });
                self.loop_body(body);
                self.loops.pop();
                self.open.pop();
            }
            StatementKind::While { condition, body } => {
                self.around = Some(condition.span);
                let before = self.state.clone();
                self.open.push(OpenBlock {
                    locals: Vec::new(),
                    going_round: Some(Round {
                        before: before.given.clone(),
                        breaks: Vec::new(),
                    }),
                });
                self.look(condition);
                self.check_round();
                self.open.pop();
                self.state = before;
                self.loop_body(body);
            }
            StatementKind::Break(id) => {
                let frees = self.owned(true);
                self.frees.on_leave.insert(*id, frees);
                let given = self.state.given.iter();
                let outside = given
                    .filter(|(place, _)| self.is_outside_loop(place.local))
                    .map(|(place, given)| (place.clone(), *given))
                    .collect();
                self.round().breaks.push((*id, outside));
                self.state.ended = true;
            }
            StatementKind::Continue(id) => {
                self.check_round();
                let frees = self.before_next_round();
                self.frees.on_leave.insert(*id, frees);
                self.state.ended = true;
            }
            StatementKind::Return(id, value) => {
                if let Some(value) = value {
                    self.check_return(value);
                }
                self.leave_function(*id, statement.span);
            }
            StatementKind::Fail(id, reason)
            | StatementKind::Finish(id, reason)
            | StatementKind::Untrue(id, reason) => {
                let outer = std::mem::replace(&mut self.leaving, "fail");
                self.check_return(reason);
                self.leaving = outer;
                self.leave_function(*id, statement.span);
            }
        }
    }

    fn leave_function(&mut self, id: LeaveId, span: Span) {
        self.check_filled(Some(span));
        let frees = self.owned(false);
        self.frees.on_leave.insert(id, frees);
        self.state.ended = true;
    }

    /// Checks both sides of an `otherwise`. What comes after the word is a path
    /// of its own, which has the reason of a failure for itself.
    fn otherwise(
        &mut self,
        otherwise: &Otherwise,
        is_whole: bool,
        check: fn(&mut Self, &Expression),
    ) {
        match otherwise.value.kind {
            ExpressionKind::Call(..)
            | ExpressionKind::CallValue(..)
            | ExpressionKind::Remove(_)
                if is_whole =>
            {
                self.whole(&otherwise.value);
            }
            _ => check(self, &otherwise.value),
        }
        let start = self.state.clone();
        let around = self.around;
        let open = OpenBlock {
            locals: otherwise.problem.into_iter().collect(),
            ..OpenBlock::default()
        };
        let id = match &otherwise.instead {
            Instead::Value(id, value) => {
                self.open.push(open);
                check(self, value);
                let locals = self.open.pop().expect("pushed above").locals;
                let frees = self.full_locals(&locals);
                self.frees.at_end.insert(*id, frees);
                self.forget(&locals);
                *id
            }
            Instead::Block(block) => {
                self.block(block, open, &[]);
                block.id
            }
        };
        self.around = around;
        let end = std::mem::take(&mut self.state);
        self.join(id, vec![(Some(id), end), (None, start)]);
    }

    // Values

    fn source(&self, value: &Expression) -> &'a str {
        self.sources.text(value.span)
    }

    fn name(&self, local: Local) -> &'a str {
        &self.body.local(local).name
    }

    /// Checks everything a line works out. Only here can a call change
    /// something, so a change is never hidden inside a longer line.
    fn whole(&mut self, value: &Expression) {
        let value = value.bare();
        match &value.kind {
            ExpressionKind::Otherwise(otherwise) => self.otherwise(otherwise, true, Self::look),
            ExpressionKind::Call(_, arguments) | ExpressionKind::CallValue(_, arguments) => {
                self.call(value.span, arguments)
            }
            ExpressionKind::Remove(item) => self.remove(item),
            _ => self.look(value),
        }
    }

    /// In `longer changing list with i + 1` the call comes first, but `i + 1`
    /// may have been meant.
    fn change_before_math(&self, left: &Expression, right: &Expression) -> Option<Diagnostic> {
        let ExpressionKind::Call(_, arguments) = &left.kind else {
            return None;
        };
        let is_last = |argument: &&Argument| {
            argument.value.span.end == left.span.end && self.types.is_number(argument.value.ty)
        };
        let last = &arguments.iter().rfind(is_last)?.value;
        let is_change = |argument: &Argument| argument.mode == Mode::Change;
        if !arguments.iter().any(is_change) {
            return None;
        }
        let (call, math) = (self.source(left), last.span.to(right.span));
        let math = self.sources.text(math);
        let error = Diagnostic::new(
            Code::E0310,
            left.span,
            "This call changes something, so it can't be in the middle of a line. The math comes after the whole call.",
        );
        Some(error.fix(format!(
            "write \"({math})\" if that belongs together. If not, store what the call returns first: \"result = {call}\"."
        )))
    }

    /// The error for a call that changes something in the middle of a line.
    fn hidden_change(&mut self, call: &Expression) {
        let source = self.source(call).trim_matches(['(', ')']);
        let error = Diagnostic::new(
            Code::E0310,
            call.span,
            "This call changes something, so it can't be in the middle of a line, where that is easy to miss.",
        );
        self.errors.push(error.fix(format!(
            "store what it returns first, on a line like \"result = {source}\"."
        )));
    }

    /// Checks a value that is only looked at.
    fn look(&mut self, value: &Expression) {
        let value = value.bare();
        if let Some(place) = Place::of(value) {
            self.check_full(value, &place, |_| true);
            let start = self.in_use.len();
            self.in_use.push(InUse {
                place,
                span: value.span,
                is_change: false,
            });
            self.positions(value);
            self.in_use.truncate(start);
            return;
        }
        match &value.kind {
            ExpressionKind::Whole(_)
            | ExpressionKind::Decimal(_)
            | ExpressionKind::Function(_)
            | ExpressionKind::Bool(_)
            | ExpressionKind::Local(_)
            | ExpressionKind::Nothing
            | ExpressionKind::IsTest(_)
            | ExpressionKind::Unknown => {}
            ExpressionKind::HandOver(local) => {
                let given = Given {
                    span: value.span,
                    value: value.span,
                    around: value.span,
                    is_text: false,
                };
                add_empty(&mut self.state.given, &Place::all_of(*local), given);
            }
            ExpressionKind::Otherwise(otherwise) => self.otherwise(otherwise, false, Self::look),
            ExpressionKind::Text(pieces) => self.pieces(pieces),
            ExpressionKind::Convert(inner)
            | ExpressionKind::Negate(inner)
            | ExpressionKind::Not(inner)
            | ExpressionKind::Copy(inner)
            | ExpressionKind::BuiltIn(_, inner)
            | ExpressionKind::There(inner)
            | ExpressionKind::Inside(inner)
            | ExpressionKind::IsThere(inner)
            | ExpressionKind::IsShape(inner, _)
            | ExpressionKind::Field(inner, _) => self.look(inner),
            ExpressionKind::Give(inner) => {
                self.look(inner);
                self.errors.push(
                    Diagnostic::new(
                        Code::E0307,
                        value.span,
                        format!(
                            "{} is only looked at here, so nothing would take it.",
                            self.source(inner)
                        ),
                    )
                    .fix("leave out \"give\"."),
                );
            }
            ExpressionKind::Math(_, left, right) => {
                if let Some(error) = self.change_before_math(left, right) {
                    self.errors.push(error);
                    return;
                }
                self.look(left);
                self.look(right);
            }
            ExpressionKind::Compare(_, left, right)
            | ExpressionKind::IsIn(left, right)
            | ExpressionKind::Entry(left, right)
            | ExpressionKind::Item(left, right) => {
                let start = self.in_use.len();
                self.borrow(left);
                self.borrow(right);
                self.in_use.truncate(start);
            }
            ExpressionKind::And(left, right) => self.either_side(left, right, "and"),
            ExpressionKind::Or(left, right) => self.either_side(left, right, "or"),
            ExpressionKind::Call(_, arguments) | ExpressionKind::CallValue(_, arguments) => {
                if arguments.iter().any(|a| a.mode == Mode::Change) {
                    self.hidden_change(value);
                }
                self.call(value.span, arguments);
            }
            ExpressionKind::Remove(item) => {
                self.hidden_change(value);
                self.remove(item);
            }
            ExpressionKind::List(items) | ExpressionKind::Set(items) => {
                for item in items {
                    self.keep(item, Into::Part);
                }
            }
            ExpressionKind::Map(entries) => {
                for (key, value) in entries {
                    // The map makes its own copy of a key.
                    self.look(key);
                    self.keep(value, Into::Part);
                }
            }
            ExpressionKind::Thing(fields) | ExpressionKind::Shape(_, fields) => {
                for (_, value) in fields {
                    self.keep(value, Into::Part);
                }
            }
        }
    }

    fn pieces(&mut self, pieces: &[Piece]) {
        let start = self.in_use.len();
        for piece in pieces {
            match piece {
                Piece::Letters(_) => {}
                Piece::Value(value) | Piece::Rounded(value, _) => self.borrow(value),
            }
        }
        self.in_use.truncate(start);
    }

    fn either_side(&mut self, left: &Expression, right: &Expression, word: &'static str) {
        self.look(left);
        let outer = self.after.replace(word);
        self.look(right);
        self.after = outer;
    }

    /// Checks a value that stays in use until the caller takes it out of
    /// `in_use`. What is copied freely is copied right away.
    fn borrow(&mut self, value: &Expression) {
        self.look(value);
        if self.types.copies_freely(value.ty) {
            return;
        }
        self.lend(value);
    }

    /// Marks every place that a value may still be in.
    fn lend(&mut self, value: &Expression) {
        let value = value.bare();
        if let Some(place) = Place::of(value) {
            self.in_use.push(InUse {
                place,
                span: value.span,
                is_change: false,
            });
        }
        if let ExpressionKind::Otherwise(otherwise) = &value.kind {
            self.lend(&otherwise.value);
            if let Instead::Value(_, instead) = &otherwise.instead {
                self.lend(instead);
            }
        }
    }

    fn call(&mut self, span: Span, arguments: &[Argument]) {
        let start = self.in_use.len();
        let around = self.around.replace(span);
        for Argument { mode, value } in arguments {
            let value = value.bare();
            let before = self.in_use.len();
            let errors = self.errors.len();
            let used = match (mode, &value.kind) {
                (Mode::Look, _) => {
                    self.borrow(value);
                    None
                }
                (Mode::Take, ExpressionKind::Give(inner)) => {
                    self.give(value.span, inner);
                    Some(&**inner)
                }
                (Mode::Take, _) => {
                    self.keep(value, Into::Call);
                    None
                }
                (Mode::Change, _) => {
                    self.positions(value);
                    self.change(value);
                    Some(value)
                }
            };
            self.in_use.extend(used.and_then(|used| {
                Some(InUse {
                    place: Place::of(used)?,
                    span: used.span,
                    is_change: *mode == Mode::Change,
                })
            }));
            for last in before..self.in_use.len() {
                if self.errors.len() == errors {
                    self.check_together(start, last);
                }
            }
        }
        self.around = around;
        self.in_use.truncate(start);
    }

    /// The value of a call at `last` in `in_use` against the ones before it,
    /// which begin at `start`. Nothing else can use a value while it changes.
    fn check_together(&mut self, start: usize, last: usize) {
        let (last, others) = self.in_use[start..=last]
            .split_last()
            .expect("the call has a value");
        let other = others
            .iter()
            .find(|other| other.place.overlaps(&last.place) && (other.is_change || last.is_change));
        let Some(other) = other else { return };
        let (changed, used) = match last.is_change {
            true => (last, other),
            false => (other, last),
        };
        let source = self.sources.text(changed.span);
        let used_source = self.sources.text(used.span);
        // How the two belong together, if that isn't plain to see.
        let steps = changed.place.steps.iter().zip(&used.place.steps);
        let has_items = steps.into_iter().any(|(step, _)| *step == Step::Item);
        let why = if source == used_source {
            ",".to_string()
        } else if has_items && !used_source.starts_with(source) && !source.starts_with(used_source)
        {
            // Only their positions could tell them apart.
            ". Flowt can't always tell two items apart,".into()
        } else if changed.place.contains(&used.place) {
            format!(", and {used_source} is part of it,")
        } else {
            format!(", which is part of {used_source},")
        };
        let error = Diagnostic::new(
            Code::E0306,
            last.span,
            format!(
                "This call changes {source}{why} so it can't use {used_source} at the same time."
            ),
        );
        self.errors.push(match used.is_change {
            true => error.fix("change one at a time, on separate lines."),
            false => error.fix(format!(
                "give it a copy, by writing \"copy of {used_source}\"."
            )),
        });
    }

    /// Everything in a place that is used has to be there, or at least what
    /// `matters`.
    fn check_full(&mut self, value: &Expression, place: &Place, matters: impl Fn(&Place) -> bool) {
        let mut empty = self.state.given.keys();
        let Some(empty) = empty.find(|empty| empty.overlaps(place) && matters(empty)) else {
            return;
        };
        let empty = empty.clone();
        // One error for each time it was given away is enough.
        let given = self.state.given.remove(&empty).expect("found above");

        // Mark the name that is empty, and not the item or field after it.
        let mut value = value;
        let mut after = place.steps.len().saturating_sub(empty.steps.len());
        while after > 0 {
            value = match &value.kind {
                ExpressionKind::Field(inner, _)
                | ExpressionKind::Item(inner, _)
                | ExpressionKind::Entry(inner, _) => {
                    after -= 1;
                    inner
                }
                ExpressionKind::Inside(inner) => inner,
                _ => break,
            };
        }
        let what = self.sources.text(given.value);
        let line = self.sources.line(given.span);
        let earlier = match line == self.sources.line(value.span) {
            true => "earlier on this line".to_string(),
            false => format!("on line {line}"),
        };
        let used = match empty.contains(place) {
            true => "it".to_string(),
            false => format!("all of {}", self.source(value)),
        };
        let error = Diagnostic::new(
            Code::E0301,
            value.span,
            format!("You gave {what} away {earlier}, so you can't use {used} here."),
        );
        let around = self.sources.text(given.around);
        let around = around
            .strip_prefix('(')
            .and_then(|around| around.strip_suffix(')'))
            .unwrap_or(around);
        let give = self.sources.text(given.span);
        let copy = format!("copy of {}", self.sources.text(given.value));
        let error = match given.is_text {
            true => error.edit(Edit::Write(given.span, copy.clone())),
            false => error,
        };
        self.errors
            .push(match around.len() <= 60 && !around.contains('\n') {
                true => error.fix(format!(
                    "use \"{}\" on line {line}.",
                    around.replacen(give, &copy, 1)
                )),
                false => error.fix(format!(
                    "write \"{copy}\" instead of \"{give}\" on line {line}."
                )),
            });
    }

    /// A new value goes in a place. What is left of the old one is freed first.
    fn fill(&mut self, store: StoreId, place: &Place) {
        if self.state.given.keys().any(|empty| place.contains(empty)) {
            let frees = self.full_parts([place], &self.state.given);
            self.frees.before_store.insert(store, frees);
            self.state.given.retain(|empty, _| !place.contains(empty));
        }
    }

    // Values that get a new owner

    /// Like [`Self::keep`], for everything after an `=`.
    fn keep_whole(&mut self, value: &Expression, into: Into) {
        let value = value.bare();
        match &value.kind {
            ExpressionKind::Otherwise(otherwise) => {
                self.otherwise(otherwise, true, Self::keep_part);
            }
            ExpressionKind::Call(..)
            | ExpressionKind::CallValue(..)
            | ExpressionKind::Remove(_) => self.whole(value),
            _ => self.keep(value, into),
        }
    }

    fn keep_part(&mut self, value: &Expression) {
        self.keep(value, Into::Part);
    }

    /// Checks a value that is stored somewhere, which then owns it.
    fn keep(&mut self, value: &Expression, into: Into) {
        let value = value.bare();
        if let ExpressionKind::Otherwise(otherwise) = &value.kind {
            self.otherwise(otherwise, false, Self::keep_part);
            return;
        }
        let given = match &value.kind {
            ExpressionKind::Give(inner) => Some(inner),
            _ => None,
        };
        let source = self.source(given.map_or(value, |inner| inner));
        let is_same = matches!(into, Into::Name(name) if name == source);
        if let Some(inner) = given
            && !is_same
        {
            self.give(value.span, inner);
            return;
        }
        self.look(given.map_or(value, |inner| inner));
        if given.is_none() && (!value.is_place() || self.types.copies_freely(value.ty)) {
            return;
        }
        let place = Place::of(value);
        if let Into::Name(name) = into
            && is_same
        {
            let error = Diagnostic::new(
                Code::E0302,
                value.span,
                format!("This stores {name} in itself, which does nothing."),
            );
            self.errors.push(error.fix("remove this line."));
            return;
        }
        let problem = match into {
            Into::Name(name) => format!("this can't store {source} in {name}"),
            Into::Call | Into::Part => format!("{source} can't go in here"),
        };
        let error = Diagnostic::new(
            Code::E0302,
            value.span,
            format!(
                "Flowt doesn't copy {} unless you ask for it, so {problem}.",
                self.types.kind_of(value.ty)
            ),
        );
        let (give, copy) = match into {
            Into::Name(name) => (
                format!("{name} = give {source}"),
                format!("{name} = copy of {source}"),
            ),
            Into::Call | Into::Part => (format!("give {source}"), format!("copy of {source}")),
        };
        let can_give = place.as_ref().is_some_and(|place| self.can_give(place));
        let is_text = self.is_text(value);
        // Whoever calls this function could hand it over, if it asks for that.
        let could_take = place.is_some_and(|place| {
            let is_looked_at = self.mode(place.local) == Some(Mode::Look);
            place.steps.is_empty() && is_looked_at && !self.is_constant(place.local)
        });
        let error = match can_give {
            true => error
                .fix(format!(
                    "write \"{give}\" to hand it over, or \"{copy}\" to keep both."
                ))
                .insert(value.span, "give "),
            false if is_text => error.fix(format!("write \"{copy}\".")),
            false => {
                let kept = match could_take {
                    true => format!(
                        " To keep it without a copy, write \"give {source}\" here, and \"take {source}\" in the first line of {}.",
                        self.body.name_text
                    ),
                    false => String::new(),
                };
                error.fix(format!(
                    "write \"{copy}\". Then there are two, and changing one doesn't change the other.{kept}"
                ))
            }
        };
        self.errors.push(match is_text {
            true => error.insert(value.span, "copy of "),
            false => error,
        });
    }

    /// Whether `flowt fix` can write `copy of` before this. In many languages
    /// `cow = cows[0]` is the same cow under another name, and whoever thinks
    /// that has to hear that it isn't. Texts have no parts to change.
    fn is_text(&self, value: &Expression) -> bool {
        self.types.present(value.ty) == Types::TEXT
    }

    /// Whether giving it away is worth suggesting.
    fn can_give(&self, place: &Place) -> bool {
        !place.is_in_list()
            && self.after.is_none()
            && self.is_own(place.local)
            && (!self.is_outside_loop(place.local) || self.refilled.contains(&place.local))
            && !self.is_in_use(place)
            && self.loop_through(place).is_none()
    }

    /// Whether this function owns the value in a name.
    fn is_own(&self, local: Local) -> bool {
        self.open.iter().any(|open| open.locals.contains(&local))
    }

    /// Whether an unfinished part of this line still needs it.
    fn is_in_use(&self, place: &Place) -> bool {
        self.in_use.iter().any(|used| used.place.overlaps(place))
    }

    /// Whether the name is from before the innermost loop.
    fn is_outside_loop(&self, local: Local) -> bool {
        for open in self.open.iter().rev() {
            if open.locals.contains(&local) {
                return false;
            }
            if open.going_round.is_some() {
                return true;
            }
        }
        false
    }

    fn is_constant(&self, local: Local) -> bool {
        self.body.constants.iter().any(|(known, _)| *known == local)
    }

    /// How this function got a value that isn't its own.
    fn mode(&self, local: Local) -> Option<Mode> {
        if self.is_constant(local) {
            return Some(Mode::Look);
        }
        let mut parameters = self.body.parameters.iter();
        let parameter = parameters.find(|parameter| parameter.local == local)?;
        Some(parameter.mode)
    }

    /// The error for giving or returning what isn't this function's own, if
    /// `value` is something like that.
    fn not_own(&self, value: &Expression, span: Span, is_return: bool) -> Option<Diagnostic> {
        let source = self.source(value);
        let Some(place) = Place::of(value) else {
            let message = format!(
                "{source} is part of something larger, and only a whole value can be given away."
            );
            return Some(Diagnostic::new(Code::E0304, span, message));
        };
        let is_borrowed = match self.mode(place.local) {
            Some(Mode::Look) => true,
            // It can be given away, if it gets a new value before the end.
            Some(Mode::Change) => is_return,
            Some(Mode::Take) | None => false,
        };
        if is_borrowed && self.is_constant(place.local) {
            let name = self.name(place.local);
            let message = format!("{name} is a constant, so it can't be given away.");
            return Some(Diagnostic::new(Code::E0303, span, message));
        }
        if is_borrowed {
            let name = self.name(place.local);
            let function = &self.body.name_text;
            let what = match place.steps.is_empty() {
                true => "it",
                false => "part of it",
            };
            let message = format!(
                "{name} belongs to whoever called {function}, so {function} can't give {what} away."
            );
            return Some(Diagnostic::new(Code::E0303, span, message));
        }
        let looped = self.loop_with(place.local);
        if place.is_in_list() || looped.is_some() {
            let whole = match looped.map(|open| self.types.get(open.ty)) {
                Some(Type::Text) => "text",
                Some(Type::Map(..)) => "map",
                Some(Type::Set(_)) => "set",
                None if self.is_in_map(value) => "map",
                _ => "list",
            };
            let message = format!(
                "{source} is part of a {whole}, and part of a {whole} can't be given away."
            );
            return Some(Diagnostic::new(Code::E0304, span, message));
        }
        None
    }

    /// Whether the last list or map that a value is in is a map.
    fn is_in_map(&self, value: &Expression) -> bool {
        match &value.kind {
            ExpressionKind::Field(inner, _) | ExpressionKind::Inside(inner) => {
                self.is_in_map(inner)
            }
            ExpressionKind::Entry(..) => true,
            _ => false,
        }
    }

    /// The loop over a list or a text that this is the variable of.
    fn loop_with(&self, variable: Local) -> Option<&ListLoop> {
        self.loops
            .iter()
            .find(|open| open.variables.contains(&variable))
    }

    /// Why a place can't give its value away at this point, if it can't.
    fn not_here(&self, place: &Place, source: &str, span: Span) -> Option<Diagnostic> {
        let (code, message) = if self.is_in_use(place) {
            let message =
                format!("This line is still using {source}, so it can't give {source} away.");
            (Code::E0306, message)
        } else if let Some(word) = self.after {
            let message = format!(
                "What comes after \"{word}\" may not run, so {source} can't be given away there."
            );
            (Code::E0309, message)
        } else {
            let list = self.loop_through(place)?;
            let message = format!(
                "The loop on line {} is still going through {}, so {source} can't be given away here.",
                self.sources.line(list.span),
                self.sources.text(list.span),
            );
            (Code::E0305, message)
        };
        Some(Diagnostic::new(code, span, message))
    }

    /// `give temps`, where something takes it.
    fn give(&mut self, span: Span, value: &Expression) {
        self.look(value);
        let source = self.source(value);
        if !value.is_place() {
            let error = Diagnostic::new(
                Code::E0307,
                span,
                "This is a new value, which goes to its place without \"give\".",
            );
            self.errors.push(error.fix("leave out \"give\"."));
            return;
        }
        let local = Place::of(value).map(|place| place.local);
        // Without written types the same code may also run with lists. That
        // isn't so for the number that a loop counts with.
        let counts = local.is_some_and(|local| {
            !self.is_own(local) && self.loop_with(local).is_none() && self.mode(local).is_none()
        });
        if self.types.copies_freely(value.ty) && (self.body.types_written || counts) {
            let error = Diagnostic::new(
                Code::E0308,
                span,
                format!(
                    "{source} is {}, which is copied without asking, so there is nothing to give away.",
                    self.types.described(value.ty)
                ),
            );
            self.errors.push(error.fix("leave out \"give\"."));
            return;
        }
        let given = Given {
            span,
            value: value.span,
            around: self.around.unwrap_or(span),
            is_text: self.is_text(value),
        };
        let place = Place::of(value);
        let error = self
            .not_own(value, span, false)
            .or_else(|| self.not_here(place.as_ref()?, source, span));
        let Some(error) = error else {
            let place = place.expect("a value of its own has a name");
            add_empty(&mut self.state.given, &place, given);
            return;
        };
        let copy = format!("copy of {}", self.sources.text(given.value));
        let error = match given.is_text {
            true => error.edit(Edit::Write(given.span, copy.clone())),
            false => error,
        };
        if let ExpressionKind::Item(list, position) = &value.kind
            && error.code == Code::E0304
        {
            let position = match position.kind {
                ExpressionKind::Whole(_) | ExpressionKind::Local(_) => self.source(position).into(),
                _ => format!("({})", self.source(position)),
            };
            self.errors.push(error.fix(format!(
                "write \"{copy}\", or take it out of the list with \"remove at {position} from changing {}\".",
                self.source(list)
            )));
            return;
        }
        let looked_at = place
            .filter(|place| !place.is_in_list() && self.mode(place.local) == Some(Mode::Look))
            .filter(|place| !self.is_constant(place.local))
            .map(|place| self.name(place.local));
        self.errors.push(match looked_at {
            Some(name) => error.fix(format!(
                "write \"{copy}\", or \"take {name}\" in the first line of {}.",
                self.body.name_text
            )),
            None => error.fix(format!("write \"{copy}\".")),
        });
    }

    /// A function can only return what is its own. It moves to the caller.
    fn check_return(&mut self, value: &Expression) {
        let value = value.bare();
        match &value.kind {
            ExpressionKind::Give(inner) => return self.already_gives(value, inner),
            ExpressionKind::Otherwise(otherwise) => {
                return self.otherwise(otherwise, true, Self::check_return);
            }
            _ => {}
        }
        self.whole(value);
        if !value.is_place() || self.types.copies_freely(value.ty) {
            return;
        }
        if let Some(error) = self.not_own(value, value.span, true) {
            let source = self.source(value);
            let error = error.fix(format!("write \"{} copy of {source}\".", self.leaving));
            self.errors.push(match self.is_text(value) {
                true => error.insert(value.span, "copy of "),
                false => error,
            });
        } else if let Some(place) = Place::of(value) {
            let given = Given {
                span: value.span,
                value: value.span,
                around: value.span,
                is_text: self.is_text(value),
            };
            add_empty(&mut self.state.given, &place, given);
        }
    }

    /// The error for `give` after a word that hands the value over by itself.
    fn already_gives(&mut self, value: &Expression, inner: &Expression) {
        let word = self.leaving;
        self.look(inner);
        let error = Diagnostic::new(
            Code::E0307,
            value.span,
            format!("\"{word}\" already hands the value over."),
        );
        let source = self.source(inner);
        // What isn't its own can't be handed over with this word either.
        let copy = match self.not_own(inner, inner.span, true) {
            Some(_) if !self.types.copies_freely(inner.ty) => "copy of ",
            _ => "",
        };
        self.errors
            .push(error.fix(format!("write \"{word} {copy}{source}\".")));
    }

    // Changes

    /// The positions in a place, which are worked out before anything else.
    fn positions(&mut self, place: &Expression) {
        match &place.kind {
            ExpressionKind::Field(inner, _) | ExpressionKind::Inside(inner) => {
                self.positions(inner);
            }
            ExpressionKind::Item(inner, position) | ExpressionKind::Entry(inner, position) => {
                self.positions(inner);
                self.look(position);
            }
            _ => {}
        }
    }

    /// A place that changes, after its positions.
    fn change(&mut self, value: &Expression) {
        if let Some(place) = Place::of(value) {
            self.check_full(value, &place, |_| true);
            self.check_change(&place, value.span);
        }
    }

    /// `remove at 0 from changing jobs`
    fn remove(&mut self, item: &Expression) {
        let ExpressionKind::Item(list, position) = &item.kind else {
            unreachable!("only items are taken out");
        };
        self.look(position);
        self.positions(list);
        let errors = self.errors.len();
        self.change(list);
        // The positions change too, so counting through them wouldn't work.
        if let [error] = &mut self.errors[errors..]
            && error.code == Code::E0305
        {
            let fix =
                "add the items to keep to a new list, or go through the positions with \"while\".";
            error.fix = Some(fix.into());
        }
    }

    /// The loop that is going through a list in this place, or around it.
    fn loop_through(&self, place: &Place) -> Option<&ListLoop> {
        self.loops.iter().find(|open| {
            let list = open.list.as_ref();
            list.is_some_and(|list| list.overlaps(place))
        })
    }

    /// A list has to stay as it is while a loop goes through it.
    fn check_change(&mut self, place: &Place, span: Span) {
        let Some(list) = self.loop_through(place) else {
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
        self.errors.push(error.fix(match self.types.get(list.ty) {
            Type::Text => "make the changes in another name.".into(),
            Type::Map(..) | Type::Set(_) => {
                "keep what has to change in a list, and change it after the loop.".into()
            }
            _ => format!(
                "make the changes in another list, or go through the positions: \"for i in 0 to count of {source} - 1\"."
            ),
        }));
    }
}
