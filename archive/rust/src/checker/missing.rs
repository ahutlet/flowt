//! Checks values that may be missing, and calls that can fail (SPEC.md
//! section 17).

use super::facts::{Fact, Lost, What, has_name, key};
use super::*;

/// The name of the reason after an `otherwise`. It is a reserved word, so no
/// other name is the same.
pub(super) const PROBLEM: &str = "problem";

/// What the line with a call deals with.
#[derive(Clone, Copy, Default)]
pub(super) struct Handles {
    /// It has an `otherwise`.
    pub failure: bool,
    /// It needs no value from the call.
    pub no_value: bool,
}

impl<'a> Checker<'a> {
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
        let function = self.frame.function.as_ref();
        function.is_none_or(|function| function.header.has_one_form())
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
        if let Some(Fact {
            what: What::Missing,
            since,
        }) = fact
        {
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
            ExpressionKind::Call(..) | ExpressionKind::CallValue(..) | ExpressionKind::Remove(_)
        );
        // A function can't change what is written after an "otherwise".
        let start = value.span.start as usize;
        let before = &self.sources.file(value.span.file).text[..start];
        let is_changing = before.trim_end().ends_with("changing");
        let map = match &value.kind {
            ExpressionKind::Entry(map, _) if is_changing => Some(self.sources.text(map.span)),
            _ => None,
        };
        self.error(match key {
            None if map.is_some() => error.fix(format!(
                "store the key in a name first, such as key, and put this under \"if {}[key] is not nothing\".",
                map.unwrap_or_default()
            )),
            Some(_) if is_changing => {
                error.fix(format!("put this under \"if {source} is not nothing\"."))
            }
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
        // A test shows where it failed instead.
        let is_for_a_person = reason.is_some() && self.frame.function.is_none() && !self.runs_tests;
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
        match is_for_a_person {
            true => StatementKind::Finish(self.leave(), reason),
            false => StatementKind::Fail(self.leave(), reason),
        }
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
        let fails = self.can_fail(&written.value);
        let value = match fails {
            true => {
                let handles = Handles {
                    failure: true,
                    no_value: !needs_value,
                };
                self.any_call(&written.value, handles)
            }
            false => {
                let outer = std::mem::replace(&mut self.frame.before_otherwise, true);
                let value = self.expression_for(&written.value, wanted);
                self.frame.before_otherwise = outer;
                Self::whole_place(value)
            }
        };
        let gives = match fails {
            true => Some(value.ty),
            false => self.types.inside(value.ty),
        };
        let is_needed = gives.is_some() || self.errors.len() > errors;
        let gives = gives.unwrap_or(Types::UNKNOWN);

        let before = self.frame.facts.clone();
        if !fails {
            let mut facts = before.clone();
            self.learn(&mut facts, key(&value), What::Missing, written.word);
            self.frame.facts = facts;
        }
        // Each one has its own place, because one can be inside another.
        let problem = fails.then(|| {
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
        let is_missing = !fails;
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
                let ty = self.instead_type(gives, &instead, fails);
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
                let (block, inside) =
                    self.block(written.word, block, binding.into_iter().collect());
                self.frame.ending = ending;
                if !inside.leaves && needs_value && is_needed {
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
        if let ExpressionKind::Item(list, _) = &value.kind
            && list.ty == Types::UNKNOWN
        {
            // It may be a map.
            return;
        }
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
        if !self.can_fail(&written.value) {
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
        }
        let value = self.otherwise(span, written, None, false);
        let ExpressionKind::Otherwise(checked) = &value.kind else {
            unreachable!("the call can fail");
        };
        if !matches!(checked.value.ty, Types::NOTHING | Types::UNKNOWN) {
            // Nothing uses the other value after "otherwise" either.
            let changes = self.changes_something(&written.value);
            if !changes || matches!(checked.instead, Instead::Value(..)) {
                self.unused_result(written.value.span, changes);
            }
        }
        Some(StatementKind::Call(value))
    }
}
