//! The type checker: gives every name and value a type, and rejects programs
//! where they don't fit together.
//!
//! A function without written types is checked again for each set of argument
//! types it is called with, at the moment of the call.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::ast::{self, BuiltIn, Compare, Math, Mode, Operator};
use crate::diagnostic::{Code, Diagnostic, Edit};
use crate::headers::{self, Function, FunctionId, Header, Headers};
use crate::library::Part;
use crate::parser;
use crate::similar::similar;
use crate::source::{FileId, Sources, Span};
use crate::typed::*;
use crate::types::{Type, TypeId, Types, an};
use facts::{Facts, Losses, meet};

mod any;
mod calls;
mod choices;
mod facts;
mod foreign;
mod functions;
mod maps;
mod missing;
mod tests;
mod things;
mod values;

pub fn check<'a>(
    file: FileId,
    program: &'a ast::Program,
    runs_tests: bool,
    headers: &'a Headers,
    types: &'a mut Types,
    sources: &'a Sources,
    is_library: bool,
) -> (Program, Vec<Diagnostic>) {
    let bodies = program
        .functions
        .iter()
        .map(|(id, block)| (*id, block))
        .collect();
    let mut checker = Checker {
        types,
        sources,
        headers,
        file,
        top_level: &program.block.statements,
        runs_tests,
        bodies,
        errors: Vec::new(),
        signatures: Vec::new(),
        instances: Vec::new(),
        known_instances: HashMap::new(),
        checked: HashSet::new(),
        constants: HashMap::new(),
        usual: (program.usual.iter())
            .map(|(field, value)| (*field, value))
            .collect(),
        all_constants: &program.constants,
        reading_constant: None,
        open_usual: Vec::new(),
        endless: HashSet::new(),
        any_things: HashMap::new(),
        in_c: HashMap::new(),
        plain_things: HashMap::new(),
        making: HashMap::new(),
        never_ends: HashSet::new(),
        making_depth: 0,
        reading_things: false,
        frame: Frame::default(),
    };
    checker.read_things();
    checker.read_signatures();
    let start = Span {
        file,
        start: 0,
        end: 0,
    };
    let mut constants = Vec::new();
    let mut statements = checker.read_constants(&mut constants);
    checker.check_usual_values();
    let does = match runs_tests {
        true => &program.tests,
        false => &program.block,
    };
    let (block, _) = checker.block(start, does, Vec::new());
    statements.extend(block.statements);
    let block = Block {
        id: block.id,
        statements,
    };
    let frame = std::mem::take(&mut checker.frame);
    let main = Body {
        name: None,
        name_text: "main".into(),
        parameters: Vec::new(),
        types_written: true,
        result: Types::NOTHING,
        can_fail: false,
        locals: frame.locals,
        block,
        foreign: None,
        any: Vec::new(),
        constants: frame.constants.into_iter().collect(),
    };
    let exports = match is_library {
        true => checker.exports(),
        false => Vec::new(),
    };
    let called = checker.instances.len();
    checker.check_uncalled();
    checker.check_constants_clash();
    let functions = checker
        .instances
        .into_iter()
        .map(|instance| instance.body.expect("every instance was checked"))
        .collect();
    let program = Program {
        main,
        functions,
        called,
        constants,
        exports,
    };
    (program, checker.errors)
}

/// A name that has a value.
#[derive(Clone)]
struct Binding {
    local: Local,
    ty: TypeId,
    /// Where it was first stored.
    span: Span,
    kind: Kind,
    type_written: bool,
    /// Its first value, if that was a plain whole number.
    first_number: Option<i128>,
    /// The list it goes through, for a loop variable that isn't counting.
    list: Option<Span>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Name,
    LoopVariable,
    /// A loop variable that goes through the letters of a text.
    Letter,
    Parameter(Mode),
}

impl Kind {
    fn can_change(self) -> bool {
        !matches!(
            self,
            Kind::LoopVariable | Kind::Letter | Kind::Parameter(Mode::Look)
        )
    }
}

type Scope = HashMap<String, Binding>;

/// A name that a loop gives a value each time round.
struct LoopName<'a> {
    name: &'a ast::Name,
    ty: TypeId,
    /// What it goes through, and whether that is a text. A name that counts has
    /// none.
    through: Option<(Span, bool)>,
}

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
    /// It was stored in the lines under an `otherwise`.
    Otherwise { start: Span },
}

/// The types written in a function's header.
struct Signature {
    parameters: Vec<Option<TypeId>>,
    result: Option<TypeId>,
}

/// A function checked for one set of argument types.
struct InstanceState {
    /// Missing until the first `return` when the type isn't written.
    result: Option<TypeId>,
    /// The first `return`.
    returned: Option<Span>,
    /// Calls on their own line from before `result` was known. They are wrong
    /// if it turns out to return something.
    unused_results: Vec<Span>,
    /// Missing while it is being checked.
    body: Option<Body>,
}

struct Checker<'a> {
    types: &'a mut Types,
    sources: &'a Sources,
    headers: &'a Headers,
    /// The program itself. The others are files that it uses.
    file: FileId,
    top_level: &'a [ast::Statement],
    /// Whether this is about the tests, and not about what the program does.
    runs_tests: bool,
    bodies: HashMap<FunctionId, &'a ast::Block>,
    errors: Vec<Diagnostic>,
    signatures: Vec<Signature>,
    instances: Vec<InstanceState>,
    known_instances: HashMap<(FunctionId, Vec<TypeId>), Instance>,
    /// Functions with at least one instance.
    checked: HashSet<FunctionId>,
    constants: HashMap<(FileId, String), choices::Constant<'a>>,
    all_constants: &'a [ast::Constant],
    /// The value of the constant that is being read. Those below it aren't
    /// known yet.
    reading_constant: Option<Span>,
    /// The usual values of fields, by the name of the field.
    usual: HashMap<Span, &'a ast::Expression>,
    /// The fields whose usual values are being worked out, one for the other.
    open_usual: Vec<Span>,
    /// Those that never end, which are reported already.
    endless: HashSet<Span>,
    /// The functions in C, with where each was described first.
    in_c: HashMap<String, (Span, Vec<foreign::InC>)>,
    /// The type of each thing and choice that isn't for any type, by its place
    /// in the headers.
    plain_things: HashMap<usize, TypeId>,
    /// The same for one that is for any type.
    any_things: HashMap<usize, TypeId>,
    /// The things and choices whose fields were worked out.
    making: HashMap<TypeId, things::Making>,
    /// Things that always need another one inside, which is reported once.
    never_ends: HashSet<TypeId>,
    making_depth: usize,
    /// Not all things have their fields yet.
    reading_things: bool,
    frame: Frame<'a>,
}

/// What is known while checking one function, or the top level.
#[derive(Default)]
struct Frame<'a> {
    function: Option<CurrentFunction<'a>>,
    /// What the names after `any` stand for here.
    type_names: any::TypeNames,
    locals: Vec<LocalInfo>,
    /// Names never hide each other, so one local serves every use of a name
    /// with the same type.
    shared: HashMap<(String, TypeId), Local>,
    scopes: Vec<Scope>,
    gone: HashMap<String, Gone>,
    /// For each open block, the statements after the current one.
    following: Vec<&'a [ast::Statement]>,
    /// Names whose value is used somewhere.
    used: HashSet<String>,
    /// The name being given its first value.
    storing: Option<String>,
    /// For each open loop, what is known at every `break` that leaves it.
    loops: Vec<Option<Facts>>,
    /// What is known here about values that may be missing.
    facts: Facts,
    /// The checks that don't count any more.
    lost: Losses,
    /// The reasons that end with an `otherwise` in this line.
    ending: Vec<Local>,
    /// Inside the value before an `otherwise`.
    before_otherwise: bool,
    /// After the `otherwise` of a missing value, which has no reason.
    after_missing: bool,
    /// The constants that it uses, by the name that stands for each.
    constants: BTreeMap<Local, u32>,
    /// How many blocks, stores and leaving statements have been numbered.
    blocks: u32,
    stores: u32,
    leaves: u32,
}

struct CurrentFunction<'a> {
    header: &'a Header,
    instance: Instance,
    /// Which call these argument types come from, for errors that depend on
    /// them.
    origin: Option<String>,
}

/// A checked branch of an `if`.
struct Branch {
    start: Span,
    scope: Scope,
    /// It ends by leaving, so nothing after the `if` runs.
    leaves: bool,
}

impl<'a> Checker<'a> {
    fn error(&mut self, mut error: Diagnostic) {
        let depends_on_types = matches!(
            error.code,
            Code::E0203
                | Code::E0205
                | Code::E0206
                | Code::E0207
                | Code::E0208
                | Code::E0209
                | Code::E0210
                | Code::E0213
                | Code::E0216
                | Code::E0223
                | Code::E0226
                | Code::E0230
                | Code::E0233
                | Code::E0235
                | Code::E0236
                | Code::E0237
                | Code::E0238
                | Code::E0241
                | Code::E0242
                | Code::E0244
                | Code::E0246
                | Code::E0247
                | Code::E0250
                | Code::E0253
                | Code::E0254
        );
        if depends_on_types
            && let Some(function) = &self.frame.function
            && let Some(origin) = &function.origin
        {
            error.message += origin;
        }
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
        self.frame
            .scopes
            .iter()
            .rev()
            .find_map(|scope| scope.get(name))
    }

    fn local(&mut self, name: &str, ty: TypeId) -> Local {
        let key = (name.to_string(), ty);
        let locals = &mut self.frame.locals;
        *self.frame.shared.entry(key).or_insert_with(|| {
            locals.push(LocalInfo {
                name: name.to_string(),
                ty,
            });
            Local(locals.len() as u32 - 1)
        })
    }

    fn bind(&mut self, name: &str, binding: Binding) {
        self.frame.gone.remove(name);
        let scope = self.frame.scopes.last_mut().expect("a block is open");
        scope.insert(name.to_string(), binding);
    }

    /// `line 4`, for an error in another place, which can be in another file.
    fn place_from(&self, span: Span, from: Span) -> String {
        let line = self.line(span);
        match span.file == from.file {
            true => format!("line {line}"),
            false => format!("line {line} of {}", self.sources.file(span.file).path),
        }
    }

    fn line(&self, span: Span) -> usize {
        self.sources.line(span)
    }

    fn missing_name(&self, name: &str, span: Span) -> Diagnostic {
        if let Some(gone) = self.frame.gone.get(name) {
            return self.gone_name(name, span, gone);
        }
        if let Some(function) = &self.frame.function
            && span.file == self.file
            && find_store(self.top_level, name).is_some()
        {
            return Diagnostic::new(
                Code::E0219,
                span,
                format!(
                    "{name} is stored outside this function, and a function only sees what it is given."
                ),
            )
            .fix(format!(
                "add a parameter for it, and pass {name} in when calling {}.",
                function.header.name
            ));
        }
        if self.runs_tests && find_store(self.top_level, name).is_some() {
            let error = Diagnostic::new(
                Code::E0219,
                span,
                format!(
                    "{name} is stored outside this test, and a test only sees constants, functions and what it stores itself."
                ),
            );
            return error.fix(format!(
                "store what this test needs in {name}, above this line."
            ));
        }
        let mut constants = self.constants.iter();
        let hidden = constants
            .find(|((file, other), _)| other == name && self.headers.is_used(*file, span.file));
        if let Some((_, constant)) = hidden {
            let hidden = constant.span();
            return headers::not_public(Code::E0201, name, "constant", hidden, span, self.sources);
        }
        if self.frame.storing.as_deref() == Some(name) {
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
        if let Some(header) = self.headers.get(name, span.file)
            && let Some(first) = header.parameters.first()
        {
            return header.unfinished(first, span);
        }
        for (distance, statements) in self.frame.following.iter().rev().enumerate() {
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
        if let Some(part) = Part::with(name) {
            return error.fix(part.missing_use(name)).edit(Edit::Use(part.name));
        }
        // What other languages call it.
        if matches!(name, "null" | "none" | "nil" | "undefined") {
            return error.fix("write \"nothing\" for what isn't there.");
        }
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
            Gone::Otherwise { start } => {
                let line = self.line(*start);
                (
                    format!("{name} only exists in the lines under the \"otherwise\" on line {line}."),
                    format!("store a starting value in {name} before line {line}."),
                )
            }
        };
        Diagnostic::new(Code::E0202, span, message).fix(fix)
    }

    fn similar_name(&self, name: &str) -> Option<&str> {
        let names = self.frame.scopes.iter().flat_map(|scope| scope.keys());
        similar(name, names.map(String::as_str))
    }

    // Blocks and statements

    /// Checks a block in a new scope. `start` is the line it belongs to, and
    /// `own_names` are names that come with the block, such as loop variables.
    fn block(
        &mut self,
        start: Span,
        block: &'a ast::Block,
        own_names: Vec<(&str, Binding)>,
    ) -> (Block, Branch) {
        self.frame.scopes.push(Scope::new());
        for (name, binding) in own_names {
            self.bind(name, binding);
        }
        self.frame.following.push(&[]);
        let mut statements = Vec::new();
        let mut leaves = false;
        for (at, statement) in block.statements.iter().enumerate() {
            *self.frame.following.last_mut().expect("just pushed") = &block.statements[at + 1..];
            if leaves {
                let error = self.never_runs(&block.statements[at - 1], statement);
                self.error(error);
                break;
            }
            let (kind, statement_leaves) = self.statement(statement);
            leaves = statement_leaves;
            if let Some(kind) = kind {
                statements.push(Statement {
                    kind,
                    span: statement.span,
                });
            }
        }
        self.frame.following.pop();
        let scope = self.frame.scopes.pop().expect("pushed above");
        let id = self.block_id();
        (
            Block { id, statements },
            Branch {
                start,
                scope,
                leaves,
            },
        )
    }

    fn never_runs(&self, leaving: &ast::Statement, statement: &ast::Statement) -> Diagnostic {
        let line = self.line(leaving.span);
        let source = self.sources.text(leaving.span);
        let word = source.split_whitespace().next().unwrap_or(source);
        let why = match leaving.kind {
            ast::StatementKind::While { .. } => "never ends",
            _ => "always leaves first",
        };
        Diagnostic::new(
            Code::E0119,
            statement.span,
            format!("This line can never run, because the \"{word}\" on line {line} {why}."),
        )
        .fix(format!("remove it, or move it above line {line}."))
    }

    fn statement(&mut self, statement: &'a ast::Statement) -> (Option<StatementKind>, bool) {
        use ast::StatementKind as Ast;
        let kind = match &statement.kind {
            Ast::Store {
                name,
                written_type,
                value,
            } => return (self.store(name, written_type.as_ref(), value), false),
            Ast::StoreInto { place, value } => return (self.store_into(place, value), false),
            Ast::Print(value) => StatementKind::Print(self.pieces_of(value)),
            Ast::If {
                branches,
                last_else,
            } => return self.if_statement(branches, last_else.as_ref()),
            Ast::Match {
                value,
                arms,
                last_else,
            } => return self.match_statement(statement.span, value, arms, last_else.as_ref()),
            Ast::For {
                name,
                from,
                to,
                body,
                is_parallel,
            } => self.for_statement(statement.span, name, [from, to], body, *is_parallel),
            Ast::ForEach {
                at,
                name,
                list,
                body,
                is_parallel,
            } => {
                let names = (at.as_ref(), name);
                self.for_each(statement.span, names, list, body, *is_parallel)
            }
            Ast::While { condition, body } => {
                self.before_loop(body);
                let (condition, yes, no) = self.condition(condition, "while", Code::E0209);
                self.frame.facts = yes;
                self.frame.loops.push(None);
                let (body, inside) = self.block(statement.span, body, Vec::new());
                let breaks = self.frame.loops.pop().expect("pushed above");
                self.leave_loop(statement.span, inside.scope);
                let is_endless = matches!(condition.kind, ExpressionKind::Bool(true));
                let never_ends = breaks.is_none() && is_endless;
                let done = (!is_endless).then_some(no);
                self.frame.facts = meet(done, breaks).unwrap_or_default();
                return (Some(StatementKind::While { condition, body }), never_ends);
            }
            Ast::Break => {
                let facts = Some(self.frame.facts.clone());
                let breaks = self.frame.loops.last_mut().expect("inside a loop");
                *breaks = meet(breaks.take(), facts);
                return (Some(StatementKind::Break(self.leave())), true);
            }
            Ast::Continue => return (Some(StatementKind::Continue(self.leave())), true),
            Ast::Return(value) => {
                return (
                    Some(self.return_statement(statement.span, value.as_ref())),
                    true,
                );
            }
            Ast::Fail(reason) => {
                return (Some(self.fail(statement.span, reason.as_ref())), true);
            }
            Ast::Call(call) => return (self.call_statement(call), false),
            Ast::Test { number, body, .. } => self.test(*number, statement.span, body),
            Ast::Check(value) => self.check_line(value),
            Ast::CheckFails { call, reason } => self.check_fails(call, reason.as_ref()),
            Ast::Foreign(_) => unreachable!("it is a whole function by itself"),
        };
        (Some(kind), false)
    }

    fn block_id(&mut self) -> BlockId {
        self.frame.blocks += 1;
        BlockId(self.frame.blocks)
    }

    fn leave(&mut self) -> LeaveId {
        self.frame.leaves += 1;
        LeaveId(self.frame.leaves)
    }

    fn store_id(&mut self) -> StoreId {
        self.frame.stores += 1;
        StoreId(self.frame.stores)
    }

    fn leave_loop(&mut self, start: Span, scope: Scope) {
        for (name, binding) in scope {
            let gone = match binding.kind {
                Kind::LoopVariable | Kind::Letter => Gone::LoopVariable { start },
                _ => Gone::Loop { start },
            };
            self.frame.gone.insert(name, gone);
        }
    }

    fn if_statement(
        &mut self,
        branches: &'a [ast::Branch],
        last_else: Option<&'a ast::Else>,
    ) -> (Option<StatementKind>, bool) {
        let start = branches[0].start;
        let mut checked = Vec::new();
        let mut typed = Vec::new();
        // What is known on every path that goes on after it.
        let mut after = None;
        for branch in branches {
            let (condition, yes, no) = self.condition(&branch.condition, "if", Code::E0209);
            self.frame.facts = yes;
            let (body, inside) = self.block(branch.start, &branch.body, Vec::new());
            let facts = std::mem::replace(&mut self.frame.facts, no);
            after = meet(after, (!inside.leaves).then_some(facts));
            typed.push((condition, body));
            checked.push(inside);
        }
        let typed_else = last_else.map(|last_else| {
            let (body, inside) = self.block(last_else.start, &last_else.body, Vec::new());
            checked.push(inside);
            body
        });
        let last_leaves = last_else.is_some() && checked.last().is_some_and(|last| last.leaves);
        let facts = std::mem::take(&mut self.frame.facts);
        after = meet(after, (!last_leaves).then_some(facts));
        self.frame.facts = after.unwrap_or_default();
        let leaves = last_else.is_some() && checked.iter().all(|branch| branch.leaves);
        let keeps = self.join(start, &checked, last_else.is_some());
        let kind = StatementKind::If {
            branches: typed,
            last_else: typed_else,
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
                self.frame
                    .gone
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
                    (Some(second), Some(known)) if !self.types.same(known.ty, second.ty) => {
                        gone = Some(Gone::Differs {
                            first: known.clone(),
                            second: second.clone(),
                        });
                        break;
                    }
                    // An unknown type can turn out to be the other one.
                    (Some(second), Some(known)) if self.types.is_unknown(known.ty) => {
                        first = Some(second);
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
                    self.frame.gone.insert(name.clone(), gone);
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
        name: &'a ast::Name,
        [from, to]: [&'a ast::Expression; 2],
        body: &'a ast::Block,
        is_parallel: bool,
    ) -> StatementKind {
        // A written end takes the type of the other one, if that is whole.
        let (from, to) = if self.natural(from) == Some(Types::INT) {
            let to = self.next_to_whole(to, Types::INT);
            (self.next_to_whole(from, to.ty), to)
        } else {
            let from = self.expression(from);
            let from = self.present(from);
            let to = self.next_to_whole(to, from.ty);
            (from, to)
        };
        let ends_fit = self.is_range_end(&from) & self.is_range_end(&to);
        if ends_fit {
            self.check_sizes(from.span.to(to.span), &from, &to);
        }
        let ty = match (from.ty, to.ty) {
            _ if !ends_fit => Types::UNKNOWN,
            (Types::UNKNOWN, _) | (_, Types::UNKNOWN) => Types::UNKNOWN,
            (ty, _) => ty,
        };
        let name = LoopName {
            name,
            ty,
            through: None,
        };
        let (locals, body) = self.loop_body(span, vec![name], body);
        let local = locals[0];
        StatementKind::For {
            local,
            from,
            to,
            body,
            is_parallel,
        }
    }

    fn next_to_whole(&mut self, value: &'a ast::Expression, other: TypeId) -> Expression {
        let whole = self.types.is_whole(other);
        let value = self.next_to(value, if whole { other } else { Types::INT });
        self.present(value)
    }

    fn is_range_end(&mut self, value: &Expression) -> bool {
        if !self.types.is_whole(value.ty) && value.ty != Types::UNKNOWN {
            let described = self.types.described(value.ty);
            self.error(Diagnostic::new(
                Code::E0213,
                value.span,
                format!("A range counts in whole numbers, but this is {described}."),
            ));
        }
        self.types.is_whole(value.ty)
    }

    /// `for temp in temps`
    fn for_each(
        &mut self,
        span: Span,
        (at, name): (Option<&'a ast::Name>, &'a ast::Name),
        list: &'a ast::Expression,
        body: &'a ast::Block,
        is_parallel: bool,
    ) -> StatementKind {
        let list = self.expression(list);
        let mut list = self.present(list);
        let entries = match self.types.get(list.ty) {
            Type::Map(key, value) => Some((key, value)),
            _ => None,
        };
        let item = match self.types.item(list.ty).or(self.types.key(list.ty)) {
            Some(item) => item,
            // Each letter is a text.
            None if list.ty == Types::TEXT => Types::TEXT,
            None => {
                self.not_a_list(name, &list);
                Types::UNKNOWN
            }
        };
        let is_list = self.types.item(list.ty).is_some();
        if is_parallel && !is_list && list.ty != Types::UNKNOWN {
            let error = Diagnostic::new(
                Code::E0270,
                list.span,
                format!(
                    "A \"parallel\" loop goes through a list or a range, but this is {}.",
                    self.types.described(list.ty)
                ),
            );
            self.error(match entries {
                Some(_) => error
                    .fix("go through its keys: \"keys of\" in \"use lists\" gives them as a list."),
                None if list.ty == Types::TEXT => error.fix(
                    "go through a list of its letters: \"letters of\" in \"use text\" gives one.",
                ),
                None => error.fix("leave out \"parallel\"."),
            });
        }
        let through = |name, ty| LoopName {
            name,
            ty,
            through: Some((list.span, list.ty == Types::TEXT)),
        };
        let names = match (entries, at) {
            (Some((key, value)), Some(at)) => vec![through(name, value), through(at, key)],
            (_, Some(at)) => {
                let counts = LoopName {
                    name: at,
                    ty: Types::INT,
                    through: None,
                };
                vec![through(name, item), counts]
            }
            (_, None) => vec![through(name, item)],
        };
        let (locals, body) = self.loop_body(span, names, body);
        // One name in a loop over a map is for the keys.
        let (item, at) = match (entries, &locals[..]) {
            (Some(_), [key]) => (None, Some(*key)),
            _ => (Some(locals[0]), locals.get(1).copied()),
        };
        StatementKind::ForEach {
            item,
            at,
            holder: self.hold(&mut list),
            list,
            body,
            is_parallel,
        }
    }

    fn not_a_list(&mut self, name: &ast::Name, value: &Expression) {
        if value.ty == Types::UNKNOWN {
            return;
        }
        let described = self.types.described(value.ty);
        let error = Diagnostic::new(
            Code::E0241,
            value.span,
            format!(
                "\"for\" goes through a list, a map, a set, a text or a range, but this is {described}."
            ),
        );
        let source = self.sources.text(value.span);
        self.error(match self.types.is_whole(value.ty) {
            true => error.fix(format!("write \"for {} in 1 to {source}\".", name.text)),
            false => error,
        });
    }

    /// Gives a new value that a loop goes through a place to stay, and makes
    /// `value` refer to that place.
    fn hold(&mut self, value: &mut Expression) -> Option<(Local, Expression)> {
        match &mut value.kind {
            ExpressionKind::Local(_) | ExpressionKind::Unknown => None,
            ExpressionKind::Field(inner, _)
            | ExpressionKind::Item(inner, _)
            | ExpressionKind::Entry(inner, _)
            | ExpressionKind::Inside(inner) => self.hold(inner),
            _ => {
                let local = Local(self.frame.locals.len() as u32);
                self.frame.locals.push(LocalInfo {
                    name: String::new(),
                    ty: value.ty,
                });
                let (ty, span) = (value.ty, value.span);
                let kind = ExpressionKind::Local(local);
                let held = std::mem::replace(value, Expression { kind, ty, span });
                Some((local, held))
            }
        }
    }

    /// Checks what a `for` does with its names.
    fn loop_body(
        &mut self,
        span: Span,
        names: Vec<LoopName<'a>>,
        body: &'a ast::Block,
    ) -> (Vec<Local>, Block) {
        let mut bindings: Vec<(&str, Binding)> = Vec::new();
        for LoopName { name, ty, through } in names {
            let twice = bindings.iter().find(|(other, _)| *other == name.text);
            let twice = twice.map(|(_, binding)| binding.span);
            let existing = self.binding(&name.text).map(|binding| binding.span);
            if let Some(existing) = existing.or(twice) {
                let line = self.line(existing);
                self.error(
                    Diagnostic::new(
                        Code::E0212,
                        name.span,
                        format!("{} is already in use since line {line}.", name.text),
                    )
                    .fix("pick another name for the loop to use."),
                );
            }
            self.check_not_constant(&name.text, name.span);
            let binding = Binding {
                local: self.local(&name.text, ty),
                ty,
                span: name.span,
                kind: match through {
                    Some((_, true)) => Kind::Letter,
                    _ => Kind::LoopVariable,
                },
                type_written: false,
                first_number: None,
                list: through.map(|(list, _)| list),
            };
            bindings.push((&name.text, binding));
        }
        let locals: Vec<Local> = bindings.iter().map(|(_, binding)| binding.local).collect();
        self.before_loop(body);
        let before = self.frame.facts.clone();
        locals.iter().for_each(|local| self.starts(*local));
        self.frame.loops.push(None);
        let (body, inside) = self.block(span, body, bindings);
        let breaks = self.frame.loops.pop().expect("pushed above");
        self.frame.facts = meet(Some(before), breaks).unwrap_or_default();
        self.leave_loop(span, inside.scope);
        (locals, body)
    }

    fn suggest_comparison(&self, error: Diagnostic, value: &Expression) -> Diagnostic {
        if self.types.is_number(value.ty) {
            let source = self.sources.text(value.span);
            error.fix(format!("compare it with something: \"{source} is not 0\"."))
        } else if value.ty == Types::TEXT {
            error.fix("compare it with another text, using \"is\" or \"is not\".")
        } else {
            error
        }
    }

    fn store(
        &mut self,
        name: &ast::Name,
        written_type: Option<&ast::TypeName>,
        value: &'a ast::Expression,
    ) -> Option<StatementKind> {
        let existing = self.binding(&name.text).cloned();
        let written = written_type.map(|written| self.written_type(written));
        if let Some(existing) = existing {
            return self.store_again(name, written_type, &existing, value);
        }
        if self.constant_changes(&name.text, name.span) {
            self.expression(value);
            return None;
        }

        let first_number = match value.kind {
            ast::ExpressionKind::Whole(n) => Some(n),
            _ => None,
        };
        let outer = self.frame.storing.replace(name.text.clone());
        let mut value = match written {
            Some(written) => self.next_to(value, written),
            None => self.expression(value),
        };
        self.frame.storing = outer;
        if value.ty == Types::NOTHING && written.is_none() {
            let error = Diagnostic::new(
                Code::E0248,
                value.span,
                format!(
                    "This says that {} is missing, but not what it is when it is there.",
                    name.text
                ),
            );
            self.error(error.fix(format!(
                "write its type: \"{}: Int or nothing = nothing\", with the right type in place of Int.",
                name.text
            )));
            value = self.unknown(value.span);
        }
        let ty = written.unwrap_or(value.ty);
        if !self.types.accepts(ty, value.ty) && !self.only_unchecked(ty, &value) {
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
            let error = match self.conversion(ty, &value) {
                Some(fix) => error.fix(fix),
                None if value.ty == Types::NOTHING => error.fix(format!(
                    "write \"{}: {} or nothing\" if it may be missing.",
                    name.text,
                    self.types.name(ty)
                )),
                None => error.fix(format!(
                    "write \"{}: {}\", or store another kind of value.",
                    name.text,
                    self.types.name(value.ty)
                )),
            };
            self.error(error);
        }
        let value = self.fitted(value, ty);
        let local = self.local(&name.text, ty);
        self.starts(local);
        self.store_in_name(local, ty, name.span, &value);
        self.bind(
            &name.text,
            Binding {
                local,
                ty,
                span: name.span,
                kind: Kind::Name,
                type_written: written.is_some(),
                first_number,
                list: None,
            },
        );
        Some(StatementKind::Store {
            id: self.store_id(),
            local,
            creates: true,
            value,
        })
    }

    fn store_in_name(&mut self, local: Local, ty: TypeId, span: Span, value: &Expression) {
        let kind = ExpressionKind::Local(local);
        self.stored(&Expression { kind, ty, span }, value);
    }

    fn store_again(
        &mut self,
        name: &ast::Name,
        written_type: Option<&ast::TypeName>,
        existing: &Binding,
        value: &'a ast::Expression,
    ) -> Option<StatementKind> {
        let line = self.line(existing.span);
        if !existing.kind.can_change() {
            self.borrowed(&name.text, name.span, existing, true);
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
        let value = self.next_to(value, existing.ty);
        let accepts = self.types.accepts(existing.ty, value.ty);
        if !accepts && !self.only_unchecked(existing.ty, &value) {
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
                _ if value.ty == Types::NOTHING => format!(
                    "write \"{}: {} or nothing\" on line {line} if it may be missing.",
                    name.text,
                    self.types.name(existing.ty)
                ),
                _ => self
                    .conversion(existing.ty, &value)
                    .unwrap_or_else(|| "use a new name for this value.".to_string()),
            };
            self.error(error.fix(fix));
        }
        let value = self.fitted(value, existing.ty);
        self.store_in_name(existing.local, existing.ty, name.span, &value);
        Some(StatementKind::Store {
            id: self.store_id(),
            local: existing.local,
            creates: false,
            value,
        })
    }

    /// The error for changing a value that belongs to something else.
    fn borrowed(&mut self, name: &str, span: Span, binding: &Binding, whole: bool) {
        if let (Kind::Parameter(_), Some(function)) = (binding.kind, &self.frame.function) {
            let function = &function.header.name;
            let cannot = if whole { "store into" } else { "change" };
            let changing =
                format!("write \"changing {name}\" where {function} is defined and called");
            let error = Diagnostic::new(
                Code::E0222,
                span,
                format!(
                    "{name} belongs to whoever called {function}, so {function} can look at it but not {cannot} it."
                ),
            );
            self.error(match whole {
                true => error.fix(format!(
                    "store the new value in another name, or {changing}."
                )),
                false => error.fix(format!(
                    "{changing}, or change a copy: \"new_{name} = copy of {name}\"."
                )),
            });
            return;
        }
        let line = self.line(binding.span);
        let error = match binding.list {
            None => Diagnostic::new(
                Code::E0211,
                span,
                format!("{name} counts for the loop on line {line}, so it can't be stored into."),
            )
            .fix("use another name."),
            Some(_) if binding.kind == Kind::Letter => Diagnostic::new(
                Code::E0211,
                span,
                format!(
                    "{name} is a letter of the text that the loop on line {line} goes through, so it can only be looked at."
                ),
            )
            .fix("store the new value in another name."),
            Some(list) => {
                let written = self.sources.text(list);
                let first = written.split_whitespace().next().unwrap_or(written);
                let is_new = written.starts_with(['[', '(']);
                // What a function returns has no place that could change.
                let is_result = first != written || self.headers.get(first, list.file).is_some();
                let list = self.as_argument(list);
                let error = Diagnostic::new(
                    Code::E0211,
                    span,
                    format!(
                        "{name} is an item of the list that the loop on line {line} goes through, so it can only be looked at."
                    ),
                );
                match is_new {
                    true => error.fix("store the new value in another name."),
                    false if is_result => error.fix(format!(
                        "store the list in a name first, as in \"all = {written}\". Then go through its positions, \"for i in 0 to count of all - 1\", and change all[i]."
                    )),
                    false => error.fix(format!(
                        "go through the positions, \"for i in 0 to count of {list} - 1\", and change {list}[i]."
                    )),
                }
            }
        };
        self.error(error);
    }

    /// A name, or part of one, that is about to change.
    fn place(&mut self, place: &'a ast::Expression) -> Option<Expression> {
        let mut root = place;
        while let ast::ExpressionKind::Field(inner, _) | ast::ExpressionKind::Item(inner, _) =
            &root.kind
        {
            root = inner;
        }
        let ast::ExpressionKind::Name(name) = &root.kind else {
            self.error(
                Diagnostic::new(
                    Code::E0129,
                    root.span,
                    "This is a new value that nothing keeps, so changing it would do nothing.",
                )
                .fix("store it in a name first, and change that."),
            );
            return None;
        };
        let binding = self.binding(name).cloned();
        if binding.is_none() && self.constant_changes(name, root.span) {
            return None;
        }
        if let Some(binding) = binding.filter(|binding| !binding.kind.can_change()) {
            self.borrowed(name, root.span, &binding, false);
            return None;
        }
        // Only changing a value isn't using it.
        let was_used = self.frame.used.contains(name);
        let place = self.expression(place);
        if !was_used {
            self.frame.used.remove(name);
        }
        Some(place)
    }

    fn store_into(
        &mut self,
        place: &'a ast::Expression,
        value: &'a ast::Expression,
    ) -> Option<StatementKind> {
        let source = self.sources.text(place.span);
        let Some(place) = self.place(place) else {
            self.expression(value);
            return None;
        };
        let place = Self::whole_place(place);
        if let ExpressionKind::Entry(..) = place.kind {
            return Some(self.store_entry(source, place, value));
        }
        let value = self.next_to(value, place.ty);
        self.check_field(source, place.ty, &value);
        let value = self.fitted(value, place.ty);
        self.still_there(&place);
        self.stored(&place, &value);
        let id = self.store_id();
        Some(StatementKind::StoreInto { id, place, value })
    }

    /// `add 21.5 to changing temps`
    fn add(&mut self, arguments: &'a [ast::Expression]) -> Option<StatementKind> {
        let Some(list) = self.place(&arguments[1]) else {
            self.expression(&arguments[0]);
            return None;
        };
        let list = self.present(list);
        let holds = match self.types.get(list.ty) {
            Type::List(item) | Type::Set(item) => Some(item),
            _ => None,
        };
        let item = holds.unwrap_or(Types::UNKNOWN);
        let value = self.next_to(&arguments[0], item);
        if holds.is_none() {
            if list.ty != Types::UNKNOWN {
                let described = self.types.described(list.ty);
                let error = Diagnostic::new(
                    Code::E0223,
                    list.span,
                    format!(
                        "\"add\" puts a value at the end of a list or in a set, but this is {described}."
                    ),
                );
                let source = self.sources.text(list.span);
                self.error(match self.types.get(list.ty) {
                    Type::Map(..) => error.fix(format!(
                        "give a key its value: \"{source}[key] = {}\".",
                        self.sources.text(value.span)
                    )),
                    _ => error,
                });
            }
            return None;
        }
        if !self.types.accepts(item, value.ty) && !self.only_unchecked(item, &value) {
            let error = Diagnostic::new(
                Code::E0223,
                value.span,
                format!(
                    "{} holds {}, but this is {}.",
                    self.sources.text(list.span),
                    self.types.described(item),
                    self.types.described(value.ty)
                ),
            );
            self.error_with_conversion(error, item, &value);
        }
        let value = self.fitted(value, item);
        Some(StatementKind::Add { list, value })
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
    let under = |value: &ast::Expression| block_under(value).and_then(nested);
    statements
        .iter()
        .find_map(|statement| match &statement.kind {
            Ast::Store { name: stored, .. } if stored.text == name => Some(FoundStore {
                span: stored.span,
                direct: true,
            }),
            Ast::If {
                branches,
                last_else,
            } => branches
                .iter()
                .map(|branch| &branch.body)
                .chain(last_else.iter().map(|last_else| &last_else.body))
                .find_map(nested),
            Ast::Match {
                arms, last_else, ..
            } => arms
                .iter()
                .map(|arm| &arm.body)
                .chain(last_else.iter().map(|last_else| &last_else.body))
                .find_map(nested),
            Ast::For { body, .. } | Ast::ForEach { body, .. } | Ast::While { body, .. } => {
                nested(body)
            }
            Ast::Store { value, .. }
            | Ast::StoreInto { value, .. }
            | Ast::Print(value)
            | Ast::Return(Some(value))
            | Ast::Call(value) => under(value),
            Ast::Return(None)
            | Ast::Fail(_)
            | Ast::Break
            | Ast::Continue
            | Ast::Foreign(_)
            | Ast::Test { .. }
            | Ast::Check(_)
            | Ast::CheckFails { .. } => None,
        })
}

/// The lines under an `otherwise` at the end of a line.
fn block_under(value: &ast::Expression) -> Option<&ast::Block> {
    let ast::ExpressionKind::Otherwise(otherwise) = &value.kind else {
        return None;
    };
    match &otherwise.instead {
        ast::Instead::Value(value) => block_under(value),
        ast::Instead::Block(block) => Some(block),
    }
}
