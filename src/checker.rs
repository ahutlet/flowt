//! The type checker: gives every name and value a type, and rejects programs
//! where they don't fit together.

use std::collections::HashMap;

use crate::ast::{self, Compare, Math, Operator};
use crate::diagnostic::{Code, Diagnostic};
use crate::headers::Function;
use crate::source::{FileId, Sources, Span};
use crate::typed::*;
use crate::types::{TypeId, Types};

/// Checks the statements at the top level of `file`.
pub fn check(
    file: FileId,
    block: &ast::Block,
    types: &Types,
    sources: &Sources,
) -> (Body, Vec<Diagnostic>) {
    let mut checker = Checker {
        types,
        sources,
        errors: Vec::new(),
        locals: Vec::new(),
        shared: HashMap::new(),
        scopes: Vec::new(),
        gone: HashMap::new(),
        following: Vec::new(),
        storing: None,
        blocks: 0,
        leaves: 0,
    };
    let start = Span {
        file,
        start: 0,
        end: 0,
    };
    let (block, _) = checker.block(start, block, None);
    let body = Body {
        locals: checker.locals,
        block,
    };
    (body, checker.errors)
}

/// A name that has a value.
#[derive(Clone)]
struct Binding {
    local: Local,
    ty: TypeId,
    /// Where it was first stored.
    span: Span,
    loop_variable: bool,
    type_written: bool,
    /// Its first value, if that was a plain whole number.
    first_number: Option<i128>,
}

type Scope = HashMap<String, Binding>;

/// Why a name that existed earlier can't be used any more.
#[derive(Clone)]
enum Gone {
    /// It was stored in an `if` that has no `else`.
    NoElse { start: Span, only_branch: bool },
    /// One branch doesn't store it.
    Missed { branch: Span },
    /// Branches store different types.
    Differs { first: Binding, second: Binding },
    /// It was stored inside a loop.
    Loop { start: Span },
    /// It was the loop's own variable.
    LoopVariable { start: Span },
}

struct Checker<'a> {
    types: &'a Types,
    sources: &'a Sources,
    errors: Vec<Diagnostic>,
    locals: Vec<LocalInfo>,
    /// Names never hide each other, so one local serves every use of a name
    /// with the same type.
    shared: HashMap<(String, TypeId), Local>,
    scopes: Vec<Scope>,
    gone: HashMap<String, Gone>,
    /// For each open block, the statements after the current one.
    following: Vec<&'a [ast::Statement]>,
    /// The name being given its first value.
    storing: Option<String>,
    /// How many blocks and leaving statements have been numbered.
    blocks: u32,
    leaves: u32,
}

/// A checked branch of an `if`.
struct Branch {
    start: Span,
    scope: Scope,
    /// It ends by leaving, so nothing after the `if` runs.
    leaves: bool,
}

impl<'a> Checker<'a> {
    fn error(&mut self, error: Diagnostic) {
        self.errors.push(error);
    }

    fn unknown(&self, span: Span) -> Expression {
        Expression {
            kind: ExpressionKind::Unknown,
            ty: Types::UNKNOWN,
            span,
        }
    }

    // Names

    fn binding(&self, name: &str) -> Option<&Binding> {
        self.scopes.iter().rev().find_map(|scope| scope.get(name))
    }

    fn local(&mut self, name: &str, ty: TypeId) -> Local {
        let key = (name.to_string(), ty);
        *self.shared.entry(key).or_insert_with(|| {
            self.locals.push(LocalInfo {
                name: name.to_string(),
                ty,
            });
            Local(self.locals.len() as u32 - 1)
        })
    }

    fn bind(&mut self, name: &str, binding: Binding) {
        self.gone.remove(name);
        let scope = self.scopes.last_mut().expect("a block is open");
        scope.insert(name.to_string(), binding);
    }

    fn line(&self, span: Span) -> usize {
        self.sources.line(span)
    }

    fn missing_name(&self, name: &str, span: Span) -> Diagnostic {
        if let Some(gone) = self.gone.get(name) {
            return self.gone_name(name, span, gone);
        }
        if self.storing.as_deref() == Some(name) {
            return Diagnostic::new(
                Code::E0201,
                span,
                format!(
                    "{name} has no value yet, so it can't be used to work out its own first value."
                ),
            )
            .fix(format!(
                "give {name} a starting value above this line, such as \"{name} = 0\"."
            ));
        }
        for (distance, statements) in self.following.iter().rev().enumerate() {
            let Some(store) = find_store(statements, name) else {
                continue;
            };
            let line = self.line(store.span);
            let error = Diagnostic::new(
                Code::E0201,
                span,
                format!("{name} has no value yet. It first gets one on line {line}."),
            );
            return error.fix(match distance == 0 && store.direct {
                true => format!("move line {line} above this line."),
                false => format!("store a starting value in {name} before this line."),
            });
        }
        let error = Diagnostic::new(
            Code::E0201,
            span,
            format!("There is no value called {name}."),
        );
        error.fix(match self.similar_name(name) {
            Some(similar) => format!("did you mean {similar}?"),
            None => format!("store something in {name} before this line."),
        })
    }

    fn gone_name(&self, name: &str, span: Span, gone: &Gone) -> Diagnostic {
        let (message, fix) = match gone {
            Gone::NoElse {
                start,
                only_branch: true,
            } => {
                let line = self.line(*start);
                (
                    format!(
                        "{name} only gets a value if the \"if\" on line {line} is true, so it may be missing here."
                    ),
                    format!(
                        "store a starting value in {name} before line {line}, or add an \"else\" that stores one."
                    ),
                )
            }
            Gone::NoElse { start, .. } => (
                format!(
                    "{name} may be missing here, because the \"if\" on line {} has no \"else\".",
                    self.line(*start)
                ),
                format!("add an \"else\" that stores {name}, and store it in every branch."),
            ),
            Gone::Missed { branch } => (
                format!(
                    "{name} may be missing here, because the branch on line {} doesn't store it.",
                    self.line(*branch)
                ),
                format!("store {name} in that branch too."),
            ),
            Gone::Differs { first, second } => (
                format!(
                    "{name} is {} on line {} but {} on line {}, so it can't be used after the \"if\".",
                    self.types.name(first.ty),
                    self.line(first.span),
                    self.types.name(second.ty),
                    self.line(second.span),
                ),
                "store the same kind of value in every branch.".to_string(),
            ),
            Gone::Loop { start } => {
                let line = self.line(*start);
                (
                    format!("{name} only exists inside the loop on line {line}."),
                    format!("store a starting value in {name} before line {line}."),
                )
            }
            Gone::LoopVariable { start } => (
                format!(
                    "{name} belongs to the loop on line {} and is gone after it.",
                    self.line(*start)
                ),
                "store it in another name inside the loop, and give that name a value before the loop."
                    .to_string(),
            ),
        };
        Diagnostic::new(Code::E0202, span, message).fix(fix)
    }

    fn similar_name(&self, name: &str) -> Option<&str> {
        let allowed = match name.len() {
            0..=2 => 0,
            3..=5 => 1,
            _ => 2,
        };
        self.scopes
            .iter()
            .flat_map(|scope| scope.keys())
            .map(|other| (edits(name, other), other.as_str()))
            .filter(|(distance, other)| *distance <= allowed || other.eq_ignore_ascii_case(name))
            .min()
            .map(|(_, other)| other)
    }

    // Blocks and statements

    /// Checks a block in a new scope. `start` is the line it belongs to.
    fn block(
        &mut self,
        start: Span,
        block: &'a ast::Block,
        loop_variable: Option<(&str, Binding)>,
    ) -> (Block, Branch) {
        self.scopes.push(Scope::new());
        if let Some((name, binding)) = loop_variable {
            self.bind(name, binding);
        }
        self.following.push(&[]);
        let mut statements = Vec::new();
        let mut leaves = false;
        for (at, statement) in block.statements.iter().enumerate() {
            *self.following.last_mut().expect("just pushed") = &block.statements[at + 1..];
            let (kind, statement_leaves) = self.statement(statement);
            leaves |= statement_leaves;
            if let Some(kind) = kind {
                statements.push(Statement {
                    kind,
                    span: statement.span,
                });
            }
        }
        self.following.pop();
        let scope = self.scopes.pop().expect("pushed above");
        self.blocks += 1;
        let id = BlockId(self.blocks);
        (
            Block { id, statements },
            Branch {
                start,
                scope,
                leaves,
            },
        )
    }

    fn statement(&mut self, statement: &'a ast::Statement) -> (Option<StatementKind>, bool) {
        use ast::StatementKind as Ast;
        let kind = match &statement.kind {
            Ast::Store {
                name,
                written_type,
                value,
            } => return (self.store(name, written_type.as_ref(), value), false),
            Ast::Print(value) => StatementKind::Print(self.pieces_of(value)),
            Ast::If {
                branches,
                otherwise,
            } => return self.if_statement(branches, otherwise.as_ref()),
            Ast::For {
                name,
                from,
                to,
                body,
            } => self.for_statement(statement.span, name, from, to, body),
            Ast::While { condition, body } => {
                let condition = self.condition(condition, "while");
                let (body, inside) = self.block(statement.span, body, None);
                self.leave_loop(statement.span, inside.scope);
                StatementKind::While { condition, body }
            }
            Ast::Break => return (Some(StatementKind::Break(self.leave())), true),
            Ast::Continue => return (Some(StatementKind::Continue(self.leave())), true),
        };
        (Some(kind), false)
    }

    fn leave(&mut self) -> LeaveId {
        self.leaves += 1;
        LeaveId(self.leaves)
    }

    fn leave_loop(&mut self, start: Span, scope: Scope) {
        for (name, binding) in scope {
            let gone = match binding.loop_variable {
                true => Gone::LoopVariable { start },
                false => Gone::Loop { start },
            };
            self.gone.insert(name, gone);
        }
    }

    fn if_statement(
        &mut self,
        branches: &'a [ast::Branch],
        otherwise: Option<&'a ast::Otherwise>,
    ) -> (Option<StatementKind>, bool) {
        let start = branches[0].start;
        let mut checked = Vec::new();
        let mut typed = Vec::new();
        for branch in branches {
            let condition = self.condition(&branch.condition, "if");
            let (body, inside) = self.block(branch.start, &branch.body, None);
            typed.push((condition, body));
            checked.push(inside);
        }
        let typed_otherwise = otherwise.map(|otherwise| {
            let (body, inside) = self.block(otherwise.start, &otherwise.body, None);
            checked.push(inside);
            body
        });
        let leaves = otherwise.is_some() && checked.iter().all(|branch| branch.leaves);
        let keeps = self.join(start, &checked, otherwise.is_some());
        let kind = StatementKind::If {
            branches: typed,
            otherwise: typed_otherwise,
            keeps,
        };
        (Some(kind), leaves)
    }

    /// Decides which names outlive an `if`: those that every branch which
    /// carries on has stored with the same type.
    fn join(&mut self, start: Span, branches: &[Branch], has_else: bool) -> Vec<Local> {
        let mut names: Vec<(&String, &Binding)> =
            branches.iter().flat_map(|branch| &branch.scope).collect();
        names.sort_by_key(|(_, binding)| binding.span.start);
        let mut keeps = Vec::new();
        let mut done: Vec<&String> = Vec::new();
        for (name, _) in names {
            if done.contains(&name) {
                continue;
            }
            done.push(name);
            if !has_else {
                let only_branch = branches.len() == 1;
                self.gone
                    .insert(name.clone(), Gone::NoElse { start, only_branch });
                continue;
            }
            let mut first: Option<&Binding> = None;
            let mut gone = None;
            for branch in branches.iter().filter(|branch| !branch.leaves) {
                match (branch.scope.get(name), first) {
                    (None, _) => {
                        gone = Some(Gone::Missed {
                            branch: branch.start,
                        });
                        break;
                    }
                    (Some(binding), None) => first = Some(binding),
                    (Some(second), Some(known)) if second.ty != known.ty => {
                        gone = Some(Gone::Differs {
                            first: known.clone(),
                            second: second.clone(),
                        });
                        break;
                    }
                    _ => {}
                }
            }
            match (gone, first) {
                (None, Some(binding)) => {
                    keeps.push(binding.local);
                    self.bind(name, binding.clone());
                }
                (Some(gone), _) => {
                    self.gone.insert(name.clone(), gone);
                }
                // Every branch leaves, so nothing can use it.
                (None, None) => {}
            }
        }
        keeps
    }

    fn for_statement(
        &mut self,
        span: Span,
        name: &ast::Name,
        from: &ast::Expression,
        to: &ast::Expression,
        body: &'a ast::Block,
    ) -> StatementKind {
        let from = self.range_end(from);
        let to = self.range_end(to);
        if let Some(existing) = self.binding(&name.text) {
            let line = self.line(existing.span);
            self.error(
                Diagnostic::new(
                    Code::E0212,
                    name.span,
                    format!("{} is already in use since line {line}.", name.text),
                )
                .fix("pick another name for the loop to count with."),
            );
        }
        let local = self.local(&name.text, Types::INT);
        let binding = Binding {
            local,
            ty: Types::INT,
            span: name.span,
            loop_variable: true,
            type_written: false,
            first_number: None,
        };
        let (body, inside) = self.block(span, body, Some((&name.text, binding)));
        self.leave_loop(span, inside.scope);
        StatementKind::For {
            local,
            from,
            to,
            body,
        }
    }

    fn range_end(&mut self, value: &ast::Expression) -> Expression {
        let value = self.expression(value);
        if value.ty != Types::INT && value.ty != Types::UNKNOWN {
            let described = self.types.described(value.ty);
            self.error(Diagnostic::new(
                Code::E0213,
                value.span,
                format!("A range counts in whole numbers, but this is {described}."),
            ));
        }
        value
    }

    fn condition(&mut self, value: &ast::Expression, word: &str) -> Expression {
        let value = self.expression(value);
        if value.ty != Types::BOOL && value.ty != Types::UNKNOWN {
            let described = self.types.described(value.ty);
            let error = Diagnostic::new(
                Code::E0209,
                value.span,
                format!("\"{word}\" needs something true or false, but this is {described}."),
            );
            let error = self.suggest_comparison(error, &value);
            self.error(error);
        }
        value
    }

    fn suggest_comparison(&self, error: Diagnostic, value: &Expression) -> Diagnostic {
        let source = self.sources.text(value.span);
        if self.types.is_number(value.ty) {
            error.fix(format!("compare it with something: \"{source} is not 0\"."))
        } else if value.ty == Types::TEXT {
            error.fix(format!(
                "compare it with something: \"{source} is not \"\"\"."
            ))
        } else {
            error
        }
    }

    fn store(
        &mut self,
        name: &ast::Name,
        written_type: Option<&ast::TypeName>,
        value: &ast::Expression,
    ) -> Option<StatementKind> {
        let existing = self.binding(&name.text).cloned();
        let written = written_type.map(|written| self.written_type(written));
        if let Some(existing) = existing {
            return self.store_again(name, written_type, &existing, value);
        }

        let first_number = match value.kind {
            ast::ExpressionKind::Whole(n) => Some(n),
            _ => None,
        };
        let outer = self.storing.replace(name.text.clone());
        let value = self.expression_for(value, written);
        self.storing = outer;
        let ty = written.unwrap_or(value.ty);
        if !self.accepts(ty, value.ty) {
            let error = Diagnostic::new(
                Code::E0203,
                value.span,
                format!(
                    "{} is written as {}, but this value is {}.",
                    name.text,
                    self.types.described(ty),
                    self.types.described(value.ty)
                ),
            );
            let error = match self.whole_into_decimal(ty, value.ty) {
                Some(fix) => error.fix(fix),
                None => error.fix(format!(
                    "write \"{}: {}\", or store another kind of value.",
                    name.text,
                    self.types.name(value.ty)
                )),
            };
            self.error(error);
        }
        let local = self.local(&name.text, ty);
        self.bind(
            &name.text,
            Binding {
                local,
                ty,
                span: name.span,
                loop_variable: false,
                type_written: written.is_some(),
                first_number,
            },
        );
        Some(StatementKind::Store {
            local,
            creates: true,
            value,
        })
    }

    fn store_again(
        &mut self,
        name: &ast::Name,
        written_type: Option<&ast::TypeName>,
        existing: &Binding,
        value: &ast::Expression,
    ) -> Option<StatementKind> {
        let line = self.line(existing.span);
        if existing.loop_variable {
            self.error(
                Diagnostic::new(
                    Code::E0211,
                    name.span,
                    format!(
                        "{} counts for the loop on line {line}, so it can't be stored into.",
                        name.text
                    ),
                )
                .fix("use another name."),
            );
            return None;
        }
        if let Some(written) = written_type {
            self.error(
                Diagnostic::new(
                    Code::E0215,
                    written.span,
                    format!(
                        "{} already has a type since line {line}. Only the first store can write one.",
                        name.text
                    ),
                )
                .fix("leave the type out here."),
            );
        }
        let value = self.expression_for(value, Some(existing.ty));
        if !self.accepts(existing.ty, value.ty) {
            let error = Diagnostic::new(
                Code::E0203,
                value.span,
                format!(
                    "{} has held {} since line {line}, so it can't hold {}.",
                    name.text,
                    self.types.described(existing.ty),
                    self.types.described(value.ty)
                ),
            );
            let becomes_decimal =
                self.types.is_whole(existing.ty) && self.types.is_decimal(value.ty);
            let fix = match existing.first_number {
                Some(n) if becomes_decimal && !existing.type_written => format!(
                    "start it as a decimal number on line {line}: \"{} = {n}.0\".",
                    name.text
                ),
                _ => self
                    .whole_into_decimal(existing.ty, value.ty)
                    .unwrap_or_else(|| "use a new name for this value.".to_string()),
            };
            self.error(error.fix(fix));
        }
        Some(StatementKind::Store {
            local: existing.local,
            creates: false,
            value,
        })
    }

    fn accepts(&self, holds: TypeId, value: TypeId) -> bool {
        holds == value || holds == Types::UNKNOWN || value == Types::UNKNOWN
    }

    /// The fix for a calculated whole number where a decimal one is expected.
    fn whole_into_decimal(&self, holds: TypeId, value: TypeId) -> Option<String> {
        (self.types.is_decimal(holds) && self.types.is_whole(value))
            .then(|| "multiply it by 1.0 to make it a decimal number.".to_string())
    }

    fn written_type(&mut self, written: &ast::TypeName) -> TypeId {
        match self.types.find(&written.text) {
            Some((ty, true)) => ty,
            Some((_, false)) => {
                self.error(Diagnostic::new(
                    Code::E0199,
                    written.span,
                    format!(
                        "{} is part of Flowt, but this version can't build it yet. It arrives with milestone 3.",
                        written.text
                    ),
                ));
                Types::UNKNOWN
            }
            None => {
                let error = Diagnostic::new(
                    Code::E0214,
                    written.span,
                    format!("There is no type called {}.", written.text),
                );
                let meant = match written.text.to_lowercase().as_str() {
                    "integer" | "long" | "number" => Some("Int"),
                    "double" | "real" | "decimal" => Some("Float"),
                    "boolean" => Some("Bool"),
                    "string" | "str" => Some("Text"),
                    _ => None,
                };
                self.error(match meant {
                    Some(meant) => error.fix(format!("write {meant}.")),
                    None => error.fix("use one of Int, Float, Bool or Text."),
                });
                Types::UNKNOWN
            }
        }
    }

    // Values

    fn expression(&mut self, value: &ast::Expression) -> Expression {
        self.expression_for(value, None)
    }

    /// Checks a value that will be used as `wanted`. Only whole numbers written
    /// in the code adapt to it (SPEC.md section 6).
    fn expression_for(&mut self, value: &ast::Expression, wanted: Option<TypeId>) -> Expression {
        use ast::ExpressionKind as Ast;
        let span = value.span;
        let (kind, ty) = match &value.kind {
            Ast::Whole(n) => match wanted {
                Some(wanted) if self.types.is_decimal(wanted) => {
                    (ExpressionKind::Decimal(*n as f64), wanted)
                }
                _ => (self.whole(*n, span), Types::INT),
            },
            Ast::Decimal(n) => {
                if n.is_infinite() {
                    self.error(Diagnostic::new(
                        Code::E0204,
                        span,
                        "This number is too large for a Float, which goes up to about 1.8e308.",
                    ));
                }
                (ExpressionKind::Decimal(*n), Types::FLOAT)
            }
            Ast::Bool(value) => (ExpressionKind::Bool(*value), Types::BOOL),
            Ast::Text(_) => (ExpressionKind::Text(self.pieces_of(value)), Types::TEXT),
            Ast::Name(name) => match self.binding(name) {
                Some(binding) => (ExpressionKind::Local(binding.local), binding.ty),
                None => {
                    let error = self.missing_name(name, span);
                    self.error(error);
                    return self.unknown(span);
                }
            },
            Ast::Negate(inner) => {
                let inner = self.expression(inner);
                if !self.expect_number(&inner, "-") {
                    return self.unknown(span);
                }
                let ty = inner.ty;
                (ExpressionKind::Negate(Box::new(inner)), ty)
            }
            Ast::Not(inner) => {
                let inner = self.true_or_false(inner, "not");
                (ExpressionKind::Not(Box::new(inner)), Types::BOOL)
            }
            Ast::Binary {
                operator,
                left,
                right,
            } => match operator {
                Operator::And => {
                    let left = self.true_or_false(left, "and");
                    let right = self.true_or_false(right, "and");
                    let kind = ExpressionKind::And(Box::new(left), Box::new(right));
                    (kind, Types::BOOL)
                }
                Operator::Or => {
                    let left = self.true_or_false(left, "or");
                    let right = self.true_or_false(right, "or");
                    let kind = ExpressionKind::Or(Box::new(left), Box::new(right));
                    (kind, Types::BOOL)
                }
                Operator::Compare(compare) => {
                    let left = self.expression(left);
                    let right = self.expression(right);
                    return self.compare(span, *compare, left, right);
                }
                Operator::Math(Math::Add) => return self.sum(value),
                Operator::Math(math) => {
                    let left = self.expression(left);
                    let right = self.expression(right);
                    return self.math(*math, left, right);
                }
            },
            Ast::Call {
                function: Function::Copy,
                argument,
            } => {
                let inner = self.expression_for(argument, wanted);
                let ty = inner.ty;
                (ExpressionKind::Copy(Box::new(inner)), ty)
            }
        };
        Expression { kind, ty, span }
    }

    fn whole(&mut self, n: i128, span: Span) -> ExpressionKind {
        if !self.types.fits(n, Types::INT) {
            self.error(Diagnostic::new(
                Code::E0204,
                span,
                "This number doesn't fit in an Int, which goes from -9223372036854775808 to 9223372036854775807.",
            ));
        }
        ExpressionKind::Whole(n)
    }

    /// The parts of a text, or of any value on its way into one.
    fn pieces_of(&mut self, value: &ast::Expression) -> Vec<Piece> {
        let ast::ExpressionKind::Text(written) = &value.kind else {
            return vec![Piece::Value(self.expression(value))];
        };
        let mut pieces = Vec::new();
        for piece in written {
            match piece {
                ast::TextPiece::Letters(letters) => pieces.push(Piece::Letters(letters.clone())),
                ast::TextPiece::Insert(value) => pieces.extend(self.pieces_of(value)),
            }
        }
        pieces
    }

    fn true_or_false(&mut self, value: &ast::Expression, word: &str) -> Expression {
        let value = self.expression(value);
        if value.ty != Types::BOOL && value.ty != Types::UNKNOWN {
            let described = self.types.described(value.ty);
            let error = Diagnostic::new(
                Code::E0210,
                value.span,
                format!("\"{word}\" works on true and false, but this is {described}."),
            );
            let error = self.suggest_comparison(error, &value);
            self.error(error);
        }
        value
    }

    /// Whether `value` can be used in math. Reports an error if it can't.
    fn expect_number(&mut self, value: &Expression, symbol: &str) -> bool {
        if self.types.is_number(value.ty) {
            return true;
        }
        if value.ty != Types::UNKNOWN {
            let described = self.types.described(value.ty);
            self.error(Diagnostic::new(
                Code::E0206,
                value.span,
                format!("{symbol} works on numbers, but this is {described}."),
            ));
        }
        false
    }

    /// Everything joined by `+`, checked together so that a mistake with text
    /// gets one error and one fix for the whole line.
    fn sum(&mut self, value: &ast::Expression) -> Expression {
        let mut operands = Vec::new();
        let mut rest = value;
        while let ast::ExpressionKind::Binary {
            operator: Operator::Math(Math::Add),
            left,
            right,
        } = &rest.kind
        {
            operands.push(right.as_ref());
            rest = left;
        }
        operands.push(rest);
        operands.reverse();

        let checked: Vec<Expression> = operands
            .iter()
            .map(|operand| self.expression(operand))
            .collect();
        if let Some(first_text) = checked.iter().position(|value| value.ty == Types::TEXT) {
            let joined = self.joined_text(&checked, first_text);
            self.error(
                Diagnostic::new(Code::E0205, value.span, "Text can't be joined with +.")
                    .fix(format!("put the values inside one text: \"{joined}\".")),
            );
            return self.unknown(value.span);
        }
        checked
            .into_iter()
            .reduce(|left, right| self.math(Math::Add, left, right))
            .expect("a sum has values")
    }

    /// What `a + "b" + c` means as one text. Numbers before the first text
    /// were being added up, so they stay together.
    fn joined_text(&self, values: &[Expression], first_text: usize) -> String {
        let mut joined = String::new();
        if let [first, .., last] | [first @ last] = &values[..first_text] {
            joined += &format!("{{{}}}", self.sources.text(first.span.to(last.span)));
        }
        for value in &values[first_text..] {
            let source = self.sources.text(value.span);
            match source
                .strip_prefix('"')
                .and_then(|rest| rest.strip_suffix('"'))
            {
                Some(letters) if matches!(value.kind, ExpressionKind::Text(_)) => joined += letters,
                _ => joined += &format!("{{{source}}}"),
            }
        }
        joined
    }

    fn math(&mut self, math: Math, left: Expression, right: Expression) -> Expression {
        let span = left.span.to(right.span);
        let symbol = math.symbol();
        let left_fits = self.expect_number(&left, symbol);
        if !self.expect_number(&right, symbol) || !left_fits {
            return self.unknown(span);
        }
        let decimal = [&left, &right]
            .into_iter()
            .find(|value| self.types.is_decimal(value.ty));
        if let Some(decimal) = decimal
            && matches!(math, Math::WholeDivide | Math::Remainder)
        {
            let error = Diagnostic::new(
                Code::E0216,
                decimal.span,
                format!("{symbol} works on whole numbers only, but this is a Float."),
            );
            self.error(match math {
                Math::WholeDivide => error.fix("use / to divide decimal numbers."),
                _ => error,
            });
            return self.unknown(span);
        }
        let (left, right) = match decimal.is_some() || math == Math::Divide {
            true => (self.to_decimal(left), self.to_decimal(right)),
            false => (left, right),
        };
        Expression {
            ty: left.ty,
            kind: ExpressionKind::Math(math, Box::new(left), Box::new(right)),
            span,
        }
    }

    fn to_decimal(&self, value: Expression) -> Expression {
        if self.types.is_decimal(value.ty) {
            return value;
        }
        Expression {
            ty: Types::FLOAT,
            span: value.span,
            kind: ExpressionKind::ToDecimal(Box::new(value)),
        }
    }

    fn compare(
        &mut self,
        span: Span,
        compare: Compare,
        left: Expression,
        right: Expression,
    ) -> Expression {
        let known = left.ty != Types::UNKNOWN && right.ty != Types::UNKNOWN;
        let numbers = self.types.is_number(left.ty) && self.types.is_number(right.ty);
        if known && !numbers {
            let equality = matches!(compare, Compare::Is | Compare::IsNot);
            if equality && left.ty != right.ty {
                self.error(Diagnostic::new(
                    Code::E0207,
                    span,
                    format!(
                        "This compares {} with {}, which can never be equal.",
                        self.types.described(left.ty),
                        self.types.described(right.ty)
                    ),
                ));
            } else if !equality {
                let wrong = match self.types.is_number(left.ty) {
                    true => &right,
                    false => &left,
                };
                self.error(Diagnostic::new(
                    Code::E0208,
                    wrong.span,
                    format!(
                        "{} compares numbers, but this is {}.",
                        compare.symbol(),
                        self.types.described(wrong.ty)
                    ),
                ));
            }
        }
        let (left, right) = match numbers && left.ty != right.ty {
            true => (self.to_decimal(left), self.to_decimal(right)),
            false => (left, right),
        };
        Expression {
            kind: ExpressionKind::Compare(compare, Box::new(left), Box::new(right)),
            ty: Types::BOOL,
            span,
        }
    }
}

struct FoundStore {
    span: Span,
    /// Whether it is in the block itself and not in one nested in it.
    direct: bool,
}

/// The first store into `name` in these statements.
fn find_store(statements: &[ast::Statement], name: &str) -> Option<FoundStore> {
    use ast::StatementKind as Ast;
    let nested = |block: &ast::Block| {
        find_store(&block.statements, name).map(|store| FoundStore {
            direct: false,
            ..store
        })
    };
    statements
        .iter()
        .find_map(|statement| match &statement.kind {
            Ast::Store { name: stored, .. } if stored.text == name => Some(FoundStore {
                span: stored.span,
                direct: true,
            }),
            Ast::If {
                branches,
                otherwise,
            } => branches
                .iter()
                .map(|branch| &branch.body)
                .chain(otherwise.iter().map(|otherwise| &otherwise.body))
                .find_map(nested),
            Ast::For { body, .. } | Ast::While { body, .. } => nested(body),
            _ => None,
        })
}

/// How many letters to add, remove or change to turn one name into the other.
fn edits(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, from) in a.chars().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, to) in b.iter().enumerate() {
            let change = diagonal + usize::from(from != *to);
            diagonal = row[j + 1];
            row[j + 1] = change.min(diagonal + 1).min(row[j] + 1);
        }
    }
    row[b.len()]
}
