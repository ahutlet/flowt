//! Checks the lines under a `test`, and the values in them that have to be
//! right (SPEC.md section 24).

use super::missing::{Handles, PROBLEM};
use super::*;
use crate::ast::{Math, Operator};

impl<'a> Checker<'a> {
    /// `test "name"` and the lines under it, which only run when it is the turn
    /// of this test.
    pub(super) fn test(&mut self, number: u32, span: Span, body: &'a ast::Block) -> StatementKind {
        self.frame.facts = Facts::default();
        let (body, _) = self.block(span, body, Vec::new());
        self.frame.facts = Facts::default();
        let condition = Expression {
            kind: ExpressionKind::IsTest(number),
            ty: Types::BOOL,
            span,
        };
        StatementKind::If {
            branches: vec![(condition, body)],
            last_else: None,
            keeps: Vec::new(),
        }
    }

    /// `check value`. If it isn't true, the test ends and shows what is there
    /// instead. So the values are kept, and worked out only once.
    pub(super) fn check_line(&mut self, value: &'a ast::Expression) -> StatementKind {
        let errors = self.errors.len();
        let condition = self.checked(value);
        let condition = self.true_or_false(condition, "check", Code::E0209);
        if self.errors.len() > errors {
            return StatementKind::Print(Vec::new());
        }
        let (facts, _) = self.outcomes_of(&condition);
        let mut lines = Vec::new();
        let (condition, reason, place) = self.taken_apart(condition, &mut lines);
        lines.push(self.unless(condition, reason, place));
        self.frame.facts = facts;
        self.together(lines, value.span)
    }

    /// The value after `check`. A call in it that can fail needs no
    /// `otherwise`: if it does, the check isn't true either.
    fn checked(&mut self, value: &'a ast::Expression) -> Expression {
        if self.can_fail(value) {
            return self.has_to_work(value);
        }
        let ast::ExpressionKind::Binary {
            operator: Operator::Compare(compare),
            left,
            right,
        } = &value.kind
        else {
            return self.expression(value);
        };
        if let ast::ExpressionKind::Shape(name) = &right.kind
            && matches!(compare, Compare::Is | Compare::IsNot)
            && self.can_fail(left)
        {
            let left = self.has_to_work(left);
            let asked = self.has_shape(value.span, left, &[name]);
            return match compare {
                Compare::Is => asked,
                _ => Expression {
                    ty: Types::BOOL,
                    span: value.span,
                    kind: ExpressionKind::Not(Box::new(asked)),
                },
            };
        }
        let (left, right) = match (self.can_fail(left), self.can_fail(right)) {
            (true, true) => (self.has_to_work(left), self.has_to_work(right)),
            (true, false) if !is_special(right) => {
                let left = self.has_to_work(left);
                let right = self.next_to(right, left.ty);
                (left, right)
            }
            (false, true) if !is_special(left) => {
                let right = self.has_to_work(right);
                (self.next_to(left, right.ty), right)
            }
            _ => return self.expression(value),
        };
        self.compare(value.span, *compare, left, right)
    }

    /// A call that can fail, and ends the test if it does.
    fn has_to_work(&mut self, call: &'a ast::Expression) -> Expression {
        let handles = Handles {
            failure: true,
            no_value: false,
        };
        let value = self.any_call(call, handles);
        let problem = self.hidden(PROBLEM, Types::TEXT);
        let reason = vec![
            Piece::Letters("This fails: ".into()),
            Piece::Value(local(problem, Types::TEXT, call.span)),
        ];
        let statements = vec![self.stops(reason, call.span)];
        let block = Block {
            id: self.block_id(),
            statements,
        };
        let ty = value.ty;
        Expression {
            kind: ExpressionKind::Otherwise(Box::new(Otherwise {
                value,
                problem: Some(problem),
                instead: Instead::Block(block),
            })),
            ty,
            span: call.span,
        }
    }

    /// `check call fails`, and maybe with this reason.
    pub(super) fn check_fails(
        &mut self,
        call: &'a ast::Expression,
        reason: Option<&'a ast::Expression>,
    ) -> StatementKind {
        let errors = self.errors.len();
        if !self.can_fail(call) {
            let error = Diagnostic::new(
                Code::E0273,
                call.span,
                "This can't fail, so there is nothing to check here.",
            );
            self.error(error.fix(
                "leave out \"fails\", or call a function whose first line says \"or fails\".",
            ));
            self.expression(call);
        }
        let reason = reason.map(|reason| {
            let value = self.expression(reason);
            if !self.only_unchecked(Types::TEXT, &value)
                && !self.types.accepts(Types::TEXT, value.ty)
            {
                let described = self.types.described(value.ty);
                let message =
                    format!("The reason of a failure is a text, but this is {described}.");
                let error = Diagnostic::new(Code::E0253, value.span, message);
                self.error(error.fix("write the reason between quotes."));
            }
            value
        });
        if self.errors.len() > errors {
            return StatementKind::Print(Vec::new());
        }
        let handles = Handles {
            failure: true,
            no_value: true,
        };
        let mut lines = Vec::new();
        let reason = reason.map(|reason| self.kept(reason, &mut lines));
        let value = self.any_call(call, handles);
        let problem = self.hidden(PROBLEM, Types::TEXT);
        // The loop has only one round. A failure leaves it, and what comes
        // after the call only runs if there was none.
        let mut failed = Vec::new();
        if let Some(reason) = reason {
            let is_same = compare(
                Compare::Is,
                local(problem, Types::TEXT, call.span),
                local(reason, Types::TEXT, call.span),
            );
            let mut words = vec![Piece::Letters("This fails with ".into())];
            words.extend(self.shown(problem, Types::TEXT, call.span));
            words.push(Piece::Letters(", and not with ".into()));
            words.extend(self.shown(reason, Types::TEXT, call.span));
            words.push(Piece::Letters(".".into()));
            failed.push(self.unless(is_same, words, call.span));
        }
        failed.push(Statement {
            kind: StatementKind::Break(self.leave()),
            span: call.span,
        });
        let block = Block {
            id: self.block_id(),
            statements: failed,
        };
        let ty = value.ty;
        let tried = Expression {
            kind: ExpressionKind::Otherwise(Box::new(Otherwise {
                value,
                problem: Some(problem),
                instead: Instead::Block(block),
            })),
            ty,
            span: call.span,
        };
        let mut round = Vec::new();
        let words = if ty == Types::NOTHING {
            round.push(Statement {
                kind: StatementKind::Call(tried),
                span: call.span,
            });
            vec![Piece::Letters("This doesn't fail.".into())]
        } else {
            let given = self.kept(tried, &mut round);
            let mut words = vec![Piece::Letters("This doesn't fail. It gives ".into())];
            words.extend(self.shown(given, ty, call.span));
            words.push(Piece::Letters(".".into()));
            words
        };
        round.push(self.stops(words, call.span));
        let body = Block {
            id: self.block_id(),
            statements: round,
        };
        lines.push(Statement {
            kind: StatementKind::While {
                condition: always(call.span),
                body,
            },
            span: call.span,
        });
        self.together(lines, call.span)
    }

    /// Keeps the values in a condition, and says what to show if it isn't true
    /// and where that is.
    fn taken_apart(
        &mut self,
        condition: Expression,
        lines: &mut Vec<Statement>,
    ) -> (Expression, Vec<Piece>, Span) {
        let span = condition.span;
        let words = |words: &str| Piece::Letters(words.into());
        let (condition, is_not) = match condition.kind {
            ExpressionKind::Not(inner) => (*inner, true),
            _ => (condition, false),
        };
        let negated = |condition: Expression| match is_not {
            true => not(condition),
            false => condition,
        };
        match condition.kind {
            ExpressionKind::Compare(how, left, right) if !is_not => {
                let (left_span, right_span) = (left.span, right.span);
                let (left_type, right_type) = (left.ty, right.ty);
                let left = self.kept(*left, lines);
                let right = self.kept(*right, lines);
                let one = local(left, left_type, left_span);
                let other = local(right, right_type, right_span);
                let mut reason = vec![words("This is ")];
                reason.extend(self.shown(left, left_type, left_span));
                reason.push(words(match how {
                    Compare::Is => ", and not ",
                    Compare::IsNot => ", and it shouldn't be.",
                    Compare::Less => ", which isn't less than ",
                    Compare::LessEqual => ", which is more than ",
                    Compare::Greater => ", which isn't more than ",
                    Compare::GreaterEqual => ", which is less than ",
                }));
                if how != Compare::IsNot {
                    reason.extend(self.shown(right, right_type, right_span));
                    reason.push(words("."));
                }
                let is_decimal = matches!(self.types.get(left_type), Type::Decimal { .. });
                let condition = match how {
                    Compare::Is if is_decimal => self.nearly(left, right, left_type, left_span),
                    _ => compare(how, one, other),
                };
                (condition, reason, left_span)
            }
            ExpressionKind::IsThere(value) => {
                let (at, ty) = (value.span, value.ty);
                let value = self.kept(*value, lines);
                let reason = match is_not {
                    true => {
                        let mut reason = vec![words("This is ")];
                        reason.extend(self.shown(value, ty, at));
                        reason.push(words(", and not nothing."));
                        reason
                    }
                    false => vec![words("This is nothing.")],
                };
                let is_there = Expression {
                    kind: ExpressionKind::IsThere(Box::new(local(value, ty, at))),
                    ty: Types::BOOL,
                    span,
                };
                (negated(is_there), reason, at)
            }
            ExpressionKind::IsShape(value, shapes) => {
                let (at, ty) = (value.span, value.ty);
                let value = self.kept(*value, lines);
                let mut reason = vec![words("This is ")];
                reason.extend(self.shown(value, ty, at));
                reason.push(words("."));
                let is_shape = Expression {
                    kind: ExpressionKind::IsShape(Box::new(local(value, ty, at)), shapes),
                    ty: Types::BOOL,
                    span,
                };
                (negated(is_shape), reason, at)
            }
            ExpressionKind::IsIn(wanted, within) => {
                let (at, wanted_type) = (wanted.span, wanted.ty);
                let (within_at, within_type) = (within.span, within.ty);
                let wanted = self.kept(*wanted, lines);
                let within = self.kept(*within, lines);
                let mut reason = self.shown(wanted, wanted_type, at);
                reason.push(words(match is_not {
                    true => " is in ",
                    false => " isn't in ",
                }));
                reason.extend(self.shown(within, within_type, within_at));
                reason.push(words("."));
                let is_in = Expression {
                    kind: ExpressionKind::IsIn(
                        Box::new(local(wanted, wanted_type, at)),
                        Box::new(local(within, within_type, within_at)),
                    ),
                    ty: Types::BOOL,
                    span,
                };
                (negated(is_in), reason, span)
            }
            _ => {
                let reason = match is_not {
                    true => "This is true with \"not\" in front of it, so it isn't true.",
                    false => "This isn't true.",
                };
                (negated(condition), vec![words(reason)], span)
            }
        }
    }

    /// Whether two decimals are the same as people write them. 0.1 + 0.2 is
    /// 0.30000000000000004, and nobody means that by 0.3.
    fn nearly(&self, left: Local, right: Local, ty: TypeId, span: Span) -> Expression {
        let closeness = match self.types.get(ty) {
            Type::Decimal { bits: 32 } => 1e-10,
            _ => 1e-24,
        };
        let one = || local(left, ty, span);
        let other = || local(right, ty, span);
        let math = |math: Math, left: Expression, right: Expression| Expression {
            kind: ExpressionKind::Math(math, Box::new(left), Box::new(right)),
            ty,
            span,
        };
        let apart = || math(Math::Subtract, one(), other());
        let limit = Expression {
            kind: ExpressionKind::Decimal(closeness),
            ty,
            span,
        };
        let limit = math(
            Math::Multiply,
            limit,
            math(Math::Multiply, other(), other()),
        );
        let is_close = compare(
            Compare::LessEqual,
            math(Math::Multiply, apart(), apart()),
            limit,
        );
        let is_same = compare(Compare::Is, one(), other());
        Expression {
            kind: ExpressionKind::Or(Box::new(is_same), Box::new(is_close)),
            ty: Types::BOOL,
            span,
        }
    }

    /// Stores a value under a name that no program can use. A value that
    /// already has a place stays there, and this is a copy.
    fn kept(&mut self, value: Expression, lines: &mut Vec<Statement>) -> Local {
        let (span, ty) = (value.span, value.ty);
        let value = self.own(value);
        let local = self.hidden("check", ty);
        lines.push(Statement {
            kind: StatementKind::Store {
                id: self.store_id(),
                local,
                creates: true,
                value,
            },
            span,
        });
        local
    }

    fn own(&self, value: Expression) -> Expression {
        use ExpressionKind::*;
        let (span, ty) = (value.span, value.ty);
        let kind = match value.kind {
            There(inner) => There(Box::new(self.own(*inner))),
            kind @ (Call(..) | CallValue(..) | Text(_) | List(_) | Map(_) | Set(_) | Thing(_)
            | Shape(..) | Copy(_) | Give(_) | Remove(_) | Nothing) => kind,
            Otherwise(otherwise) if matches!(otherwise.instead, Instead::Block(_)) => {
                let crate::typed::Otherwise {
                    value,
                    problem,
                    instead,
                } = *otherwise;
                Otherwise(Box::new(crate::typed::Otherwise {
                    value: self.own(value),
                    problem,
                    instead,
                }))
            }
            kind if !self.types.copies_freely(ty) => Copy(Box::new(Expression { kind, ty, span })),
            kind => kind,
        };
        Expression { kind, ty, span }
    }

    fn hidden(&mut self, name: &str, ty: TypeId) -> Local {
        self.frame.locals.push(LocalInfo {
            name: name.into(),
            ty,
        });
        Local(self.frame.locals.len() as u32 - 1)
    }

    /// A value the way it is written in a program, so a text has its quotes.
    fn shown(&self, value: Local, ty: TypeId, span: Span) -> Vec<Piece> {
        let value = Piece::Value(local(value, ty, span));
        match ty {
            Types::TEXT => {
                let quote = || Piece::Letters("\"".into());
                vec![quote(), value, quote()]
            }
            _ => vec![value],
        }
    }

    fn unless(&mut self, condition: Expression, reason: Vec<Piece>, place: Span) -> Statement {
        let statements = vec![self.stops(reason, place)];
        let body = Block {
            id: self.block_id(),
            statements,
        };
        Statement {
            kind: StatementKind::If {
                branches: vec![(not(condition), body)],
                last_else: None,
                keeps: Vec::new(),
            },
            span: place,
        }
    }

    fn stops(&mut self, reason: Vec<Piece>, place: Span) -> Statement {
        let reason = Expression {
            kind: ExpressionKind::Text(reason),
            ty: Types::TEXT,
            span: place,
        };
        Statement {
            kind: StatementKind::Untrue(self.leave(), reason),
            span: place,
        }
    }

    fn together(&mut self, statements: Vec<Statement>, span: Span) -> StatementKind {
        StatementKind::Block {
            condition: always(span),
            body: Block {
                id: self.block_id(),
                statements,
            },
            keeps: Vec::new(),
        }
    }
}

/// Whether this has a meaning of its own beside an `is`.
fn is_special(value: &ast::Expression) -> bool {
    matches!(
        value.kind,
        ast::ExpressionKind::Nothing | ast::ExpressionKind::Shape(_)
    )
}

fn local(local: Local, ty: TypeId, span: Span) -> Expression {
    Expression {
        kind: ExpressionKind::Local(local),
        ty,
        span,
    }
}

fn always(span: Span) -> Expression {
    Expression {
        kind: ExpressionKind::Bool(true),
        ty: Types::BOOL,
        span,
    }
}

fn not(condition: Expression) -> Expression {
    Expression {
        ty: Types::BOOL,
        span: condition.span,
        kind: ExpressionKind::Not(Box::new(condition)),
    }
}

fn compare(how: Compare, left: Expression, right: Expression) -> Expression {
    Expression {
        ty: Types::BOOL,
        span: left.span,
        kind: ExpressionKind::Compare(how, Box::new(left), Box::new(right)),
    }
}
