//! The ownership checker (SPEC.md section 11).
//!
//! Every list, text, and thing that holds one has a single owner. This stage
//! follows each value along every path through a function. It rejects a program
//! that uses a value after giving it away, gives away what it doesn't own, or
//! changes something that is still in use, and it works out where each value is
//! freed.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::ast::Mode;
use crate::diagnostic::{Code, Diagnostic};
use crate::source::{Sources, Span};
use crate::typed::*;
use crate::types::{Type, TypeId, Types};

/// Which values to free in one body.
///
/// Whether a name still has its value is always known here, so a running
/// program never has to keep track: where two paths meet and only one of them
/// gave a value away, the other one frees it.
#[derive(Default)]
pub struct Frees {
    /// When a block reaches its end.
    pub at_end: HashMap<BlockId, Vec<Local>>,
    /// When an `if` without `else` runs none of its branches. This goes by the
    /// first branch.
    pub at_skip: HashMap<BlockId, Vec<Local>>,
    /// When `break`, `continue` or `return` leaves the blocks it is in.
    pub on_leave: HashMap<LeaveId, Vec<Local>>,
    /// Stores into a name that gave its value away, so there is nothing to
    /// free before them.
    pub into_empty: HashSet<StoreId>,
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
    };
    let taken = body.parameters.iter().filter(|p| p.mode == Mode::Take);
    let open = OpenBlock {
        locals: taken.map(|parameter| parameter.local).collect(),
        ..OpenBlock::default()
    };
    checker.block(&body.block, open, &[]);
    (checker.frees, checker.errors)
}

#[derive(Default)]
struct OpenBlock {
    /// The names created in it.
    locals: Vec<Local>,
    is_loop: bool,
    /// For a loop, the names that had given their value away when it started.
    empty_before: Vec<Local>,
}

/// What is known at one point of a path through the body.
#[derive(Clone, Default)]
struct State {
    /// The names that gave their value away.
    given: BTreeMap<Local, Given>,
    /// Nothing after this point runs.
    ended: bool,
}

#[derive(Clone, Copy)]
struct Given {
    /// `give temps`
    span: Span,
    /// The call or line it is in.
    around: Span,
}

/// A loop over a list that is going on.
struct ListLoop {
    /// Its variable, which borrows from the list.
    variable: Local,
    /// Missing in a function that nothing calls, when its type isn't known.
    list: Option<Place>,
    span: Span,
}

/// Something that the unfinished part of a line has looked up and still needs.
struct InUse {
    place: Place,
    span: Span,
    is_change: bool,
}

/// Where a value is kept, for the words of an error.
enum Into<'a> {
    Name(&'a str),
    /// A value of a call.
    Call,
    /// An item or a field.
    Part,
}

/// A name, or a part of what it holds.
#[derive(Clone)]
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
    state: State,
    in_use: Vec<InUse>,
    /// Inside the right side of this word, which only runs sometimes.
    after: Option<&'static str>,
    /// The call or line being checked.
    around: Option<Span>,
}

impl<'a> Checker<'a> {
    // Blocks and paths

    /// `keeps` are the names that move to the block around this one.
    fn block(&mut self, block: &Block, open: OpenBlock, keeps: &[Local]) {
        self.open.push(open);
        for statement in &block.statements {
            self.statement(statement);
        }
        let open = self.open.last_mut().expect("pushed above");
        open.locals.retain(|local| !keeps.contains(local));
        let frees = self.owned(true);
        let open = self.open.pop().expect("pushed above");
        // Only a loop also frees what is outside its block.
        let frees = match open.is_loop {
            true => frees,
            false => self.with_values(open.locals.iter().rev()),
        };
        for local in &open.locals {
            self.state.given.remove(local);
        }
        self.frees.at_end.insert(block.id, frees);
    }

    /// The body of a loop. It may not run at all, or run again, so a name that
    /// was empty before it is empty again at its end.
    fn loop_body(&mut self, body: &Block) {
        let before = self.state.clone();
        let open = self.open_loop();
        self.block(body, open, &[]);
        self.state = before;
    }

    fn open_loop(&self) -> OpenBlock {
        OpenBlock {
            is_loop: true,
            empty_before: self.state.given.keys().copied().collect(),
            ..OpenBlock::default()
        }
    }

    fn create(&mut self, local: Local) {
        self.state.given.remove(&local);
        let block = self.open.last_mut().expect("a block is open");
        block.locals.push(local);
    }

    fn copies_freely(&self, local: Local) -> bool {
        self.types.copies_freely(self.body.local(local).ty)
    }

    /// Those of these names that hold something to free.
    fn with_values<'l>(&self, locals: impl Iterator<Item = &'l Local>) -> Vec<Local> {
        locals
            .copied()
            .filter(|local| !self.copies_freely(*local) && !self.state.given.contains_key(local))
            .collect()
    }

    /// Everything to free when all open blocks end, or only those inside the
    /// innermost loop.
    fn owned(&self, only_loop: bool) -> Vec<Local> {
        let mut owned = Vec::new();
        for block in self.open.iter().rev() {
            owned.extend(self.with_values(block.locals.iter().rev()));
            if block.is_loop && only_loop {
                owned.extend(self.with_values(block.empty_before.iter()));
                break;
            }
        }
        owned
    }

    /// Brings the paths of an `if` together. A value given away on one of them
    /// counts as given away, so the others free it.
    fn join(&mut self, first: BlockId, paths: Vec<(Option<BlockId>, State)>) {
        let mut joined = State {
            ended: paths.iter().all(|(_, path)| path.ended),
            ..State::default()
        };
        for (_, path) in &paths {
            if !path.ended {
                for (local, given) in &path.given {
                    joined.given.entry(*local).or_insert(*given);
                }
            }
        }
        for (block, path) in paths {
            let mut frees = Vec::new();
            if !path.ended {
                self.state = path;
                frees = self.with_values(joined.given.keys());
            }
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
                let place = Place {
                    local: *local,
                    steps: Vec::new(),
                };
                self.check_change(&place, statement.span);
                if self.state.given.remove(local).is_some() {
                    self.frees.into_empty.insert(*id);
                }
            }
            StatementKind::StoreInto { place, value } => {
                self.positions(place);
                self.keep_whole(value, Into::Part);
                self.change(place);
            }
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
                otherwise,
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
                if let Some(body) = otherwise {
                    self.block(body, OpenBlock::default(), keeps);
                }
                let last = otherwise.as_ref().map(|body| body.id);
                paths.push((last, std::mem::take(&mut self.state)));
                self.join(branches[0].1.id, paths);
                let block = self.open.last_mut().expect("a block is open");
                block.locals.extend(keeps);
            }
            StatementKind::For { from, to, body, .. } => {
                self.look(from);
                self.look(to);
                self.loop_body(body);
            }
            StatementKind::ForEach {
                local,
                holder,
                list,
                body,
            } => {
                // The holder belongs to the loop, but `continue` keeps it.
                self.open.push(OpenBlock::default());
                if let Some((holder, value)) = holder {
                    self.look(value);
                    self.create(*holder);
                }
                self.look(list);
                self.loops.push(ListLoop {
                    variable: *local,
                    list: Place::of(list),
                    span: list.span,
                });
                self.loop_body(body);
                self.loops.pop();
                self.open.pop();
            }
            StatementKind::While { condition, body } => {
                self.around = Some(condition.span);
                let open = self.open_loop();
                self.open.push(open);
                self.look(condition);
                self.open.pop();
                self.loop_body(body);
            }
            StatementKind::Break(id) | StatementKind::Continue(id) => {
                self.frees.on_leave.insert(*id, self.owned(true));
                self.state.ended = true;
            }
            StatementKind::Return(id, value) => {
                if let Some(value) = value {
                    self.check_return(value);
                }
                let mut owned = self.owned(false);
                if let Some(value) = value
                    && let ExpressionKind::Local(local) = value.kind
                {
                    // A returned value moves to the caller.
                    owned.retain(|other| *other != local);
                }
                self.frees.on_leave.insert(*id, owned);
                self.state.ended = true;
            }
        }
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
        match &value.kind {
            ExpressionKind::Call(_, arguments) => self.call(value.span, arguments),
            _ => self.look(value),
        }
    }

    /// Checks a value that is only looked at.
    fn look(&mut self, value: &Expression) {
        match &value.kind {
            ExpressionKind::Whole(_)
            | ExpressionKind::Decimal(_)
            | ExpressionKind::Bool(_)
            | ExpressionKind::Unknown => {}
            ExpressionKind::Local(local) => self.use_name(*local, value.span),
            ExpressionKind::Text(pieces) => self.pieces(pieces),
            ExpressionKind::Convert(inner)
            | ExpressionKind::Negate(inner)
            | ExpressionKind::Not(inner)
            | ExpressionKind::Copy(inner)
            | ExpressionKind::BuiltIn(_, inner)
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
                self.look(left);
                self.look(right);
            }
            ExpressionKind::Compare(_, left, right) | ExpressionKind::Item(left, right) => {
                let start = self.in_use.len();
                self.borrow(left);
                self.borrow(right);
                self.in_use.truncate(start);
            }
            ExpressionKind::And(left, right) => self.either_side(left, right, "and"),
            ExpressionKind::Or(left, right) => self.either_side(left, right, "or"),
            ExpressionKind::Call(_, arguments) => {
                if arguments.iter().any(|a| a.mode == Mode::Change) {
                    let source = self.source(value).trim_matches(['(', ')']);
                    let error = Diagnostic::new(
                        Code::E0310,
                        value.span,
                        "This call changes something, so it can't be in the middle of a line, where that is easy to miss.",
                    );
                    self.errors.push(error.fix(format!(
                        "store what it returns first, on a line like \"result = {source}\"."
                    )));
                }
                self.call(value.span, arguments);
            }
            ExpressionKind::List(items) => {
                for item in items {
                    self.keep(item, Into::Part);
                }
            }
            ExpressionKind::Thing(fields) => {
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
        if let Some(place) = Place::of(value) {
            self.in_use.push(InUse {
                place,
                span: value.span,
                is_change: false,
            });
        }
    }

    fn call(&mut self, span: Span, arguments: &[Argument]) {
        let start = self.in_use.len();
        let around = self.around.replace(span);
        for Argument { mode, value } in arguments {
            let before = self.in_use.len();
            match mode {
                Mode::Look => self.borrow(value),
                Mode::Take => self.keep(value, Into::Call),
                Mode::Change => {
                    self.positions(value);
                    self.change(value);
                    self.in_use.extend(Place::of(value).map(|place| InUse {
                        place,
                        span: value.span,
                        is_change: true,
                    }));
                }
            }
            if self.in_use.len() > before {
                self.check_together(start);
            }
        }
        self.around = around;
        self.in_use.truncate(start);
    }

    /// The last value of a call against the ones before it, which begin at
    /// `start`. Nothing else can use a value while it changes.
    fn check_together(&mut self, start: usize) {
        let (last, others) = self.in_use[start..]
            .split_last()
            .expect("the call has a value");
        let other = others.iter().find(|other| {
            other.place.local == last.place.local && (other.is_change || last.is_change)
        });
        let Some(other) = other else { return };
        let (changed, used) = match last.is_change {
            true => (last, other),
            false => (other, last),
        };
        let source = self.sources.text(changed.span);
        let all = match changed.place.steps.is_empty() {
            true => ",".to_string(),
            false => format!(
                ", which counts as changing all of {},",
                self.name(changed.place.local)
            ),
        };
        let used_source = self.sources.text(used.span);
        let error = Diagnostic::new(
            Code::E0306,
            last.span,
            format!(
                "This call changes {source}{all} so it can't use {used_source} at the same time."
            ),
        );
        self.errors.push(match used.is_change {
            true => error.fix("change one at a time, on separate lines."),
            false => error.fix(format!(
                "give it a copy, by writing \"(copy of {used_source})\"."
            )),
        });
    }

    fn use_name(&mut self, local: Local, span: Span) {
        // One error for each time it was given away is enough.
        let Some(given) = self.state.given.remove(&local) else {
            return;
        };
        let name = self.name(local);
        let line = self.sources.line(given.span);
        let place = match line == self.sources.line(span) {
            true => "earlier on this line".to_string(),
            false => format!("on line {line}"),
        };
        let error = Diagnostic::new(
            Code::E0301,
            span,
            format!("You gave {name} away {place}, so you can't use it here."),
        );
        let around = self.sources.text(given.around);
        let around = around
            .strip_prefix('(')
            .and_then(|around| around.strip_suffix(')'))
            .unwrap_or(around);
        let give = self.sources.text(given.span);
        let is_call = !around.contains(['=', '[']) && given.around != given.span;
        let copy = match is_call {
            true => format!("(copy of {name})"),
            false => format!("copy of {name}"),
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

    // Values that get a new owner

    /// Like [`Self::keep`], for everything after an `=`.
    fn keep_whole(&mut self, value: &Expression, into: Into) {
        match value.kind {
            ExpressionKind::Call(..) => self.whole(value),
            _ => self.keep(value, into),
        }
    }

    /// Checks a value that is stored somewhere, which then owns it.
    fn keep(&mut self, value: &Expression, into: Into) {
        if let ExpressionKind::Give(inner) = &value.kind {
            self.give(value.span, inner);
            return;
        }
        self.look(value);
        if !value.is_place() || self.types.copies_freely(value.ty) {
            return;
        }
        let source = self.source(value);
        let place = Place::of(value);
        if let Into::Name(name) = into
            && source == name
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
                self.kind_of(value.ty)
            ),
        );
        let (give, copy) = match into {
            Into::Name(name) => (
                format!("{name} = give {source}"),
                format!("{name} = copy of {source}"),
            ),
            Into::Call => (format!("give {source}"), format!("(copy of {source})")),
            Into::Part => (format!("give {source}"), format!("copy of {source}")),
        };
        let can_give = place.is_some_and(|place| self.can_give(&place));
        self.errors.push(match can_give {
            true => error.fix(format!(
                "write \"{give}\" to hand it over, or \"{copy}\" to keep both."
            )),
            false => error.fix(format!("write \"{copy}\".")),
        });
    }

    /// What a value is called in a sentence about all values like it.
    fn kind_of(&self, ty: TypeId) -> &'static str {
        match self.types.get(ty) {
            Type::List(_) => "lists",
            Type::Thing => "things that hold text or lists",
            _ => "text",
        }
    }

    fn can_give(&self, place: &Place) -> bool {
        place.steps.is_empty()
            && self.after.is_none()
            && self.is_own(place.local)
            && !self.is_outside_loop(place.local)
            && !self.is_in_use(place.local)
    }

    /// Whether this function owns the value in a name.
    fn is_own(&self, local: Local) -> bool {
        self.open.iter().any(|open| open.locals.contains(&local))
    }

    /// Whether an unfinished part of this line still needs it.
    fn is_in_use(&self, local: Local) -> bool {
        self.in_use.iter().any(|used| used.place.local == local)
    }

    /// Whether the name is from before the innermost loop.
    fn is_outside_loop(&self, local: Local) -> bool {
        for open in self.open.iter().rev() {
            if open.locals.contains(&local) {
                return false;
            }
            if open.is_loop {
                return true;
            }
        }
        false
    }

    fn mode(&self, local: Local) -> Option<Mode> {
        let mut parameters = self.body.parameters.iter();
        let parameter = parameters.find(|parameter| parameter.local == local)?;
        Some(parameter.mode)
    }

    /// The error for giving away what this function doesn't own all of, if
    /// `value` is something like that.
    fn not_own(&self, value: &Expression, span: Span) -> Option<Diagnostic> {
        let source = self.source(value);
        let part = || {
            let message = format!(
                "{source} is part of something larger, and only a whole value can be given away."
            );
            Some(Diagnostic::new(Code::E0304, span, message))
        };
        let Some(place) = Place::of(value) else {
            return part();
        };
        let name = self.name(place.local);
        let is_whole = place.steps.is_empty();
        if let Some(Mode::Look | Mode::Change) = self.mode(place.local) {
            let function = &self.body.name_text;
            let what = if is_whole { "it" } else { "part of it" };
            let message = format!(
                "{name} belongs to whoever called {function}, so {function} can't give {what} away."
            );
            return Some(Diagnostic::new(Code::E0303, span, message));
        }
        if self.is_item(place.local) {
            let message =
                format!("{name} is part of a list, and part of a list can't be given away.");
            return Some(Diagnostic::new(Code::E0304, span, message));
        }
        if is_whole { None } else { part() }
    }

    /// Whether it is the variable of a loop over a list.
    fn is_item(&self, local: Local) -> bool {
        self.loops.iter().any(|list| list.variable == local)
    }

    /// Why a name can't give its value away at this point, if it can't.
    fn not_here(&self, local: Local, span: Span) -> Option<Diagnostic> {
        let name = self.name(local);
        let (code, message) = if self.is_in_use(local) {
            let message = format!("This line is still using {name}, so it can't give {name} away.");
            (Code::E0306, message)
        } else if let Some(word) = self.after {
            let message = format!(
                "What comes after \"{word}\" may not run, so {name} can't be given away there."
            );
            (Code::E0309, message)
        } else if self.is_outside_loop(local) {
            let message = format!(
                "{name} is from before this loop, and a loop can't give the same value away every time."
            );
            (Code::E0309, message)
        } else {
            return None;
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
            !self.is_own(local) && !self.is_item(local) && self.mode(local).is_none()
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
        let around = self.around.unwrap_or(span);
        let error = self
            .not_own(value, span)
            .or_else(|| self.not_here(local?, span));
        let Some(error) = error else {
            let local = local.expect("a value of its own has a name");
            self.state.given.insert(local, Given { span, around });
            return;
        };
        let copy = match around != span && !self.sources.text(around).contains('=') {
            true => format!("(copy of {source})"),
            false => format!("copy of {source}"),
        };
        let is_looked_at = local.and_then(|local| self.mode(local)) == Some(Mode::Look);
        self.errors.push(
            match is_looked_at && matches!(value.kind, ExpressionKind::Local(_)) {
                true => error.fix(format!(
                    "write \"{copy}\", or \"take {source}\" in the first line of {}.",
                    self.body.name_text
                )),
                false => error.fix(format!("write \"{copy}\".")),
            },
        );
    }

    /// A function can only return what is completely its own.
    fn check_return(&mut self, value: &Expression) {
        if let ExpressionKind::Give(inner) = &value.kind {
            self.look(inner);
            let error = Diagnostic::new(
                Code::E0307,
                value.span,
                "\"return\" already hands the value over.",
            );
            let source = self.source(inner);
            self.errors
                .push(error.fix(format!("write \"return {source}\".")));
            return;
        }
        self.whole(value);
        if value.is_place()
            && !self.types.copies_freely(value.ty)
            && let Some(error) = self.not_own(value, value.span)
        {
            let source = self.source(value);
            self.errors
                .push(error.fix(format!("write \"return copy of {source}\".")));
        }
    }

    // Changes

    /// The positions in a place, which are worked out before anything else.
    fn positions(&mut self, place: &Expression) {
        match &place.kind {
            ExpressionKind::Field(inner, _) => self.positions(inner),
            ExpressionKind::Item(inner, position) => {
                self.positions(inner);
                self.look(position);
            }
            _ => {}
        }
    }

    /// A place that changes, after its positions.
    fn change(&mut self, place: &Expression) {
        let mut root = place;
        while let ExpressionKind::Field(inner, _) | ExpressionKind::Item(inner, _) = &root.kind {
            root = inner;
        }
        self.look(root);
        if let Some(changed) = Place::of(place) {
            self.check_change(&changed, place.span);
        }
    }

    /// A list has to stay as it is while a loop goes through it.
    fn check_change(&mut self, place: &Place, span: Span) {
        let is_changed = |open: &&ListLoop| {
            let list = open.list.as_ref();
            list.is_some_and(|list| list.overlaps(place))
        };
        let Some(list) = self.loops.iter().find(is_changed) else {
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
