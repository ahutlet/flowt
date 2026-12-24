//! Checks choices, `match` and constants (SPEC.md section 19).

use super::facts::{What, shape_key};
use super::values::{capitalized, joined};
use super::*;

/// Something that every function can see.
pub(super) struct Constant<'a> {
    /// Missing if there is a mistake in it.
    value: Option<&'a ast::Expression>,
    ty: TypeId,
    span: Span,
    /// Where it is kept, if it is more than one number or a `Bool`. Those are
    /// worked out where they are used.
    place: Option<u32>,
    is_public: bool,
}

/// Something whose value has to be known before the program runs.
#[derive(Clone, Copy)]
pub(super) enum Fixed<'b> {
    /// The constant with this name.
    Constant(&'b ast::Name),
    /// The usual value of a field.
    Usual,
}

impl Constant<'_> {
    pub(super) fn span(&self) -> Span {
        self.span
    }
}

impl<'a> Checker<'a> {
    // Choices

    /// The choice that has a shape with this name, and which one it is.
    pub(super) fn shape_named(&self, name: &ast::Name) -> Option<(usize, u32)> {
        let choice = self.headers.choice_with(&name.text, name.span.file)?;
        let shapes = &self.headers.things[choice].shapes;
        let shape = (shapes.iter()).position(|shape| shape.name.text == name.text)?;
        Some((choice, shape as u32))
    }

    /// `Unpaid`, as a value.
    pub(super) fn lone_shape(&mut self, name: &ast::Name, wanted: Option<TypeId>) -> Expression {
        let Some((choice, shape)) = self.shape_named(name) else {
            return self.unknown(name.span);
        };
        let ty = match self.headers.things[choice].any.is_empty() {
            true => self.plain_thing(choice),
            false => self.types_for(choice, 0..0, name, &[], wanted),
        };
        if ty == Types::UNKNOWN {
            return self.unknown(name.span);
        }
        let info = &self.types.shapes(ty)[shape as usize];
        let range = info.fields_range();
        let fields = &self.types.fields(ty)[range.clone()];
        let known = &self.headers.things[choice].fields[range];
        if !fields.is_empty() && known.iter().all(|field| field.has_usual) {
            let message = format!("{} has fields, so it is made with parentheses.", name.text);
            let error = Diagnostic::new(Code::E0234, name.span, message);
            self.error(error.fix(format!("write \"{}()\".", name.text)));
        } else if !fields.is_empty() {
            let names: Vec<&str> = fields.iter().map(|field| field.name.as_str()).collect();
            let written: Vec<String> = names.iter().map(|name| format!("{name}: ...")).collect();
            let error = Diagnostic::new(
                Code::E0234,
                name.span,
                format!(
                    "{} needs a value for every field, and this leaves out {}.",
                    an(&name.text),
                    joined(&names)
                ),
            );
            let error = capitalized(error);
            self.error(error.fix(format!("write \"{}({})\".", name.text, written.join(", "))));
        }
        Expression {
            kind: ExpressionKind::Shape(shape, Vec::new()),
            ty,
            span: name.span,
        }
    }

    /// `payment is Cash`. Several names come from `match`.
    pub(super) fn is_shape(
        &mut self,
        span: Span,
        value: &'a ast::Expression,
        names: &[&ast::Name],
    ) -> Expression {
        let value = self.expression(value);
        self.has_shape(span, value, names)
    }

    /// The same for a value that is typed already.
    pub(super) fn has_shape(
        &mut self,
        span: Span,
        value: Expression,
        names: &[&ast::Name],
    ) -> Expression {
        let value = self.present(value);
        let shapes = self.types.shapes(value.ty);
        if shapes.is_empty() {
            if value.ty != Types::UNKNOWN {
                let described = self.types.described(value.ty);
                self.error(Diagnostic::new(
                    Code::E0258,
                    value.span,
                    format!("Only a choice has shapes, but this is {described}."),
                ));
            }
            return Expression {
                ty: Types::BOOL,
                ..self.unknown(span)
            };
        }
        let mut asked = Vec::new();
        for name in names {
            let shapes = self.types.shapes(value.ty);
            match shapes.iter().position(|shape| shape.name == name.text) {
                Some(at) => asked.push(at as u32),
                None => self.no_such_shape(value.ty, name),
            }
        }
        if asked.is_empty() {
            return Expression {
                ty: Types::BOOL,
                ..self.unknown(span)
            };
        }
        Expression {
            kind: ExpressionKind::IsShape(Box::new(value), asked),
            ty: Types::BOOL,
            span,
        }
    }

    fn no_such_shape(&mut self, ty: TypeId, name: &ast::Name) {
        let names: Vec<&str> = self.types.shapes(ty).iter().map(|s| &s.name[..]).collect();
        let error = Diagnostic::new(
            Code::E0259,
            name.span,
            format!(
                "{} has no shape called {}.",
                self.types.with_article(ty),
                name.text
            ),
        );
        let error = match similar(&name.text, names.iter().copied()) {
            Some(similar) => error.fix(format!("did you mean {similar}?")),
            None => error.fix(format!("use one it has: {}.", joined(&names))),
        };
        self.error(capitalized(error));
    }

    /// The shapes that a value can have here.
    pub(super) fn shapes_of(&self, value: &Expression) -> Vec<u32> {
        let fact = shape_key(value).and_then(|key| self.frame.facts.get(&key));
        match fact.map(|fact| &fact.what) {
            Some(What::Shapes(shapes)) => shapes.clone(),
            _ => (0..self.types.shapes(value.ty).len() as u32).collect(),
        }
    }

    /// The shapes a value can have if it has one of these, and if it doesn't.
    pub(super) fn divided(&self, value: &Expression, asked: &[u32]) -> (Vec<u32>, Vec<u32>) {
        let (these, others): (Vec<u32>, Vec<u32>) =
            (self.shapes_of(value).into_iter()).partition(|shape| asked.contains(shape));
        // If it can't have them, this never runs, and then anything goes.
        match these.is_empty() {
            true => (asked.to_vec(), others),
            false => (these, others),
        }
    }

    /// Whether this value is sure to have this field here.
    pub(super) fn has_field(&self, value: &Expression, field: u32) -> bool {
        self.types
            .shape_with(value.ty, field)
            .is_none_or(|shape| self.shapes_of(value) == [shape])
    }

    /// `payment.amount`, which depends on the shape. `inner` is there.
    pub(super) fn field_of_choice(
        &mut self,
        span: Span,
        inner: Expression,
        name: &ast::Name,
    ) -> Expression {
        let fields = self.types.fields(inner.ty);
        let shapes = self.types.shapes(inner.ty);
        let find = |shape: u32| {
            let range = shapes[shape as usize].fields_range();
            range.into_iter().find(|at| fields[*at].name == name.text)
        };
        let possible = self.shapes_of(&inner);
        if let [shape] = possible[..] {
            let Some(at) = find(shape) else {
                let shape = &shapes[shape as usize];
                let names = fields[shape.fields_range()].iter();
                let names: Vec<&str> = names.map(|field| &field.name[..]).collect();
                let message = format!("{} has no field called {}.", an(&shape.name), name.text);
                let error = capitalized(Diagnostic::new(Code::E0233, name.span, message));
                self.error(match similar(&name.text, names.iter().copied()) {
                    Some(similar) => error.fix(format!("did you mean {similar}?")),
                    None if names.is_empty() => error,
                    None => error.fix(format!("use one it has: {}.", joined(&names))),
                });
                return self.unknown(span);
            };
            return self.narrowed(Expression {
                ty: fields[at].ty,
                kind: ExpressionKind::Field(Box::new(inner), at as u32),
                span,
            });
        }
        let with: Vec<&str> = (0..shapes.len() as u32)
            .filter(|shape| find(*shape).is_some())
            .map(|shape| &shapes[shape as usize].name[..])
            .collect();
        let error = if with.is_empty() {
            let choice = self.types.name(inner.ty);
            Diagnostic::new(
                Code::E0233,
                name.span,
                format!("No shape of {choice} has a field called {}.", name.text),
            )
        } else {
            self.other_shape(&inner, &possible, &with, name)
        };
        self.error(error);
        self.unknown(span)
    }

    /// The error for a field of a value that may have another shape.
    fn other_shape(
        &self,
        inner: &Expression,
        possible: &[u32],
        with: &[&str],
        field: &ast::Name,
    ) -> Diagnostic {
        let source = self.sources.text(inner.span);
        let key = shape_key(inner);
        let lost = key.as_ref().and_then(|key| self.frame.lost.get(key));
        let shapes = self.types.shapes(inner.ty);
        let names: Vec<&str> = possible
            .iter()
            .map(|shape| &shapes[*shape as usize].name[..])
            .collect();
        let message = match lost {
            Some(lost) => format!(
                "{source} may have another shape here. Line {} makes sure of its shape, but line {} can change it after that.",
                self.line(lost.check),
                self.line(lost.change)
            ),
            None if key.is_none() => {
                "This can have several shapes, so its fields can't be used before a check.".into()
            }
            None => format!(
                "{source} can be {} here, so its fields can't be used before a check.",
                either(&names)
            ),
        };
        let error = Diagnostic::new(Code::E0262, field.span, message);
        error.fix(match (key, with) {
            (None, _) => {
                "store it in a name first, and check its shape with \"is\" or \"match\".".into()
            }
            (_, [only]) => format!("put this under \"if {source} is {only}\"."),
            _ => format!(
                "use \"match {source}\", with a block for each shape. {} have {}.",
                joined(with),
                field.text
            ),
        })
    }

    /// `match payment`, which becomes an `if` for each of its blocks.
    pub(super) fn match_statement(
        &mut self,
        span: Span,
        value: &'a ast::Expression,
        arms: &'a [ast::Arm],
        last_else: Option<&'a ast::Else>,
    ) -> (Option<StatementKind>, bool) {
        let looked_at = self.expression(value);
        let looked_at = self.present(looked_at);
        let ty = looked_at.ty;
        let count = self.types.shapes(ty).len() as u32;
        if count == 0 && ty != Types::UNKNOWN {
            let error = Diagnostic::new(
                Code::E0258,
                value.span,
                format!(
                    "\"match\" goes through the shapes of a choice, but this is {}.",
                    self.types.described(ty)
                ),
            );
            self.error(error.fix("compare it with \"if\" and \"else if\"."));
        } else if ty != Types::UNKNOWN && shape_key(&looked_at).is_none() {
            let error = Diagnostic::new(
                Code::E0258,
                value.span,
                "\"match\" needs a name here, so that the lines under it can use its fields.",
            );
            self.error(error.fix("store the value in a name first."));
        }
        let mut left = self.shapes_of(&looked_at);
        let has_type = count > 0;
        let mut seen: HashMap<u32, Span> = HashMap::new();
        let mut after = None;
        let mut checked = Vec::new();
        let mut typed = Vec::new();
        for (at, arm) in arms.iter().enumerate() {
            let names: Vec<&ast::Name> = arm.shapes.iter().collect();
            let condition = match has_type {
                true => self.is_shape(arm.start, value, &names),
                false => self.unknown(arm.start),
            };
            if let ExpressionKind::IsShape(_, asked) = &condition.kind {
                self.check_new_shapes(ty, asked, &arm.shapes, &mut seen);
                left.retain(|shape| !asked.contains(shape));
            }
            let (yes, no) = self.outcomes_of(&condition);
            self.frame.facts = yes;
            let (body, inside) = self.block(arm.start, &arm.body, Vec::new());
            let facts = std::mem::replace(&mut self.frame.facts, no);
            after = meet(after, (!inside.leaves).then_some(facts));
            checked.push(inside);
            typed.push((condition, body));
            // The last one needs no question.
            let is_last = at + 1 == arms.len() && last_else.is_none();
            if is_last && left.is_empty() && typed.len() > 1 {
                break;
            }
        }
        let mut typed_else = None;
        if let Some(last_else) = last_else {
            if seen.len() == count as usize && has_type {
                let error = Diagnostic::new(
                    Code::E0260,
                    last_else.start,
                    format!(
                        "This \"else\" never runs, because every shape of {} is above it.",
                        self.types.name(ty)
                    ),
                );
                self.error(error.fix("remove it."));
            }
            let (body, inside) = self.block(last_else.start, &last_else.body, Vec::new());
            let facts = std::mem::take(&mut self.frame.facts);
            after = meet(after, (!inside.leaves).then_some(facts));
            checked.push(inside);
            typed_else = Some(body);
        } else if !left.is_empty() && has_type {
            let facts = std::mem::take(&mut self.frame.facts);
            after = meet(after, Some(facts));
            let shapes = self.types.shapes(ty);
            let names: Vec<&str> = (left.iter())
                .map(|shape| &shapes[*shape as usize].name[..])
                .collect();
            let error = Diagnostic::new(
                Code::E0261,
                span,
                format!(
                    "This \"match\" has nothing for {}, which {} can also be.",
                    joined(&names),
                    self.sources.text(value.span)
                ),
            );
            self.error(error.fix(match &names[..] {
                [only] => format!("add a line \"{only}\" with what to do then."),
                _ => "add a line for each of them, or \"else\" for all of them.".into(),
            }));
        } else if typed.len() > 1 {
            typed_else = typed.pop().map(|(_, body)| body);
        }
        self.frame.facts = after.unwrap_or_default();
        let leaves = checked.iter().all(|branch| branch.leaves);
        let start = arms.first().map_or(span, |arm| arm.start);
        let keeps = self.join(start, &checked, true);
        if typed.is_empty() {
            return (None, leaves);
        }
        if typed_else.is_none() && typed.len() == 1 {
            let (condition, body) = typed.remove(0);
            let kind = StatementKind::Block {
                condition,
                body,
                keeps,
            };
            return (Some(kind), leaves);
        }
        let kind = StatementKind::If {
            branches: typed,
            last_else: typed_else,
            keeps,
        };
        (Some(kind), leaves)
    }

    /// Reports shapes that a block above already deals with.
    fn check_new_shapes(
        &mut self,
        ty: TypeId,
        asked: &[u32],
        names: &[ast::Name],
        seen: &mut HashMap<u32, Span>,
    ) {
        for shape in asked {
            let text = &self.types.shapes(ty)[*shape as usize].name;
            let Some(name) = names.iter().rfind(|name| name.text == *text) else {
                continue;
            };
            let Some(first) = seen.insert(*shape, name.span) else {
                continue;
            };
            let line = self.line(first);
            let message = format!("Line {line} already deals with {text}, so this never runs.");
            let error = Diagnostic::new(Code::E0260, name.span, message);
            self.error(error.fix("remove it."));
        }
    }

    // Constants

    pub(super) fn read_constants(&mut self, typed: &mut Vec<TypeId>) -> Vec<Statement> {
        let mut statements = Vec::new();
        for constant in self.all_constants {
            let ast::Name { text, span } = &constant.name;
            if let Some(first) = self.constant_for(text, *span) {
                let place = self.place_from(first.span, *span);
                let message = format!("There is already a constant called {text}, on {place}.");
                let error = Diagnostic::new(Code::E0263, *span, message);
                self.error(error.fix("give this one another name."));
                continue;
            }
            let written = constant.written_type.as_ref();
            let written = written.map(|written| self.written_type(written));
            self.reading_constant = Some(constant.value.span);
            let mut unknown = Vec::new();
            self.not_known(
                &constant.value,
                Fixed::Constant(&constant.name),
                &mut unknown,
            );
            let is_known = unknown.is_empty();
            let value = match is_known {
                true => self.expression_for(&constant.value, written),
                false => self.unknown(constant.value.span),
            };
            self.reading_constant = None;
            unknown.into_iter().for_each(|error| self.error(error));
            let value = match written {
                Some(_) => value,
                None => self.not_nothing(value),
            };
            let ty = written.unwrap_or(value.ty);
            if !self.types.accepts(ty, value.ty) && !self.only_unchecked(ty, &value) {
                let error = Diagnostic::new(
                    Code::E0203,
                    value.span,
                    format!(
                        "{text} is written as {}, but this value is {}.",
                        self.types.described(ty),
                        self.types.described(value.ty)
                    ),
                );
                self.error_with_conversion(error, ty, &value);
            }
            let value = self.fitted(value, ty);
            let place = match self.types.is_single(ty) || ty == Types::UNKNOWN {
                true => None,
                false => {
                    let place = typed.len() as u32;
                    typed.push(ty);
                    statements.push(Statement {
                        kind: StatementKind::SetConstant(place, value),
                        span: constant.value.span,
                    });
                    Some(place)
                }
            };
            let info = Constant {
                value: is_known.then_some(&constant.value),
                ty,
                span: *span,
                place,
                is_public: constant.is_public,
            };
            if constant.is_public {
                self.check_public_type(ty, *span, text);
            }
            let key = (span.file, text.clone());
            self.constants.insert(key, info);
        }
        statements
    }

    /// Finds what isn't known before the program runs in a value that has to be.
    pub(super) fn not_known(
        &self,
        value: &ast::Expression,
        what: Fixed,
        errors: &mut Vec<Diagnostic>,
    ) {
        use ast::ExpressionKind as Ast;
        let is_usual = matches!(what, Fixed::Usual);
        let mut inside = |values: &mut dyn Iterator<Item = &ast::Expression>| {
            values.for_each(|value| self.not_known(value, what, errors));
        };
        let (message, fix) = match &value.kind {
            Ast::Whole(_) | Ast::Decimal(_) | Ast::Bool(_) | Ast::Nothing | Ast::Shape(_) => return,
            Ast::Text(pieces) => {
                return inside(&mut pieces.iter().filter_map(|piece| match piece {
                    ast::TextPiece::Letters(_) => None,
                    ast::TextPiece::Insert(value) | ast::TextPiece::Rounded(value, _) => {
                        Some(value)
                    }
                }));
            }
            Ast::Negate(inner) | Ast::Not(inner) | Ast::Convert { value: inner, .. } => {
                return inside(&mut [&**inner].into_iter());
            }
            Ast::Binary { left, right, .. } => {
                return inside(&mut [&**left, &**right].into_iter());
            }
            Ast::List(items) => return inside(&mut items.iter()),
            Ast::Thing { fields, .. } => {
                return inside(&mut fields.iter().map(|(_, value)| value));
            }
            Ast::Field(inner, _) => return inside(&mut [&**inner].into_iter()),
            Ast::Item(list, position) => return inside(&mut [&**list, &**position].into_iter()),
            Ast::Call {
                function: Function::Copy | Function::BuiltIn(_),
                arguments,
            } => return inside(&mut arguments.iter()),
            Ast::Map { keys, values } if is_usual => {
                return inside(&mut keys.iter().chain(values));
            }
            Ast::Name(name) if self.constant_for(name, value.span).is_some() => return,
            Ast::Name(name) => {
                let mut here = self.all_constants.iter();
                let later = here.find(|other| {
                    other.name.text == *name && other.name.span.file == value.span.file
                });
                match (later, what) {
                    (Some(_), Fixed::Constant(constant)) if *name == constant.text => (
                        format!("{name} can't be used to work out its own value."),
                        "write its value here.".to_string(),
                    ),
                    (Some(later), Fixed::Constant(_)) => {
                        let line = self.line(later.name.span);
                        (
                            format!("{name} is only defined on line {line}."),
                            format!("move line {line} above this line."),
                        )
                    }
                    (Some(later), Fixed::Usual) => {
                        // A constant makes a thing with this value too early.
                        let Some(reading) = self.reading_constant else {
                            return;
                        };
                        let place = self.place_from(later.name.span, reading);
                        let error = Diagnostic::new(
                            Code::E0264,
                            reading,
                            format!("This needs {name}, which is only defined on {place}."),
                        );
                        errors.push(error.fix(format!(
                            "move the constant {name} above this one."
                        )));
                        return;
                    }
                    (None, _) if self.is_constant_elsewhere(name, value.span.file) => (
                        format!("{name} is worked out after the constants in this file, because the two files use each other."),
                        "write its value here, or move it to this file.".to_string(),
                    ),
                    (None, Fixed::Constant(_)) => (
                        format!("{name} isn't a constant, and a constant can only use others."),
                        format!("write \"constant {name} = ...\" above this line, if it never changes."),
                    ),
                    (None, Fixed::Usual) => (
                        format!("{name} isn't a constant, and a usual value can only use those."),
                        format!("write \"constant {name} = ...\", if it never changes. Otherwise give the field its value where the thing is made."),
                    ),
                }
            }
            Ast::Map { .. } => (
                "A constant can't be a map.".into(),
                "store it in a name when the program runs, or write a function that returns it.".into(),
            ),
            _ if is_usual => (
                "A usual value is known before the program runs, so it can't come from a function.".into(),
                "write the value here, or give the field its value where the thing is made.".into(),
            ),
            _ => (
                "A constant is known before the program runs, so its value can't come from a function.".into(),
                "write the value here, or store it in a name when the program runs.".into(),
            ),
        };
        let code = if is_usual { Code::E0274 } else { Code::E0264 };
        errors.push(Diagnostic::new(code, value.span, message).fix(fix));
    }

    /// Whether a file that this one uses will have a public constant with this
    /// name.
    fn is_constant_elsewhere(&self, name: &str, file: FileId) -> bool {
        let mut public = self.all_constants.iter().filter(|other| other.is_public);
        public.any(|other| {
            other.name.text == name && self.headers.is_used(other.name.span.file, file)
        })
    }

    /// The constant with this name, for code in this place: one in the same
    /// file, or a public one in a file that it uses.
    fn constant_for(&self, name: &str, place: Span) -> Option<&Constant<'a>> {
        let get = |file: FileId| self.constants.get(&(file, name.to_string()));
        get(place.file).or_else(|| {
            let uses = self.headers.uses(place.file).iter();
            let mut found = uses.filter_map(|used| get(used.file));
            found.find(|constant| constant.is_public)
        })
    }

    /// Reports constants with the same name from two files that one file uses.
    pub(super) fn check_constants_clash(&mut self) {
        let mut public: Vec<(&FileId, &String)> = (self.constants.iter())
            .filter(|(_, constant)| constant.is_public)
            .map(|((file, name), _)| (file, name))
            .collect();
        public.sort_unstable();
        let mut errors = Vec::new();
        for file in self.sources.ids() {
            let mut seen: HashMap<&String, FileId> = HashMap::new();
            for used in self.headers.uses(file) {
                let names = public.iter().filter(|(file, _)| **file == used.file);
                for (_, name) in names {
                    let Some(first) = seen.insert(name, used.file) else {
                        continue;
                    };
                    let span = used.span.expect("constants come from files that are used");
                    let message = format!(
                        "{} and {} both have a constant called {name}, so it isn't clear which one is meant.",
                        self.sources.file(first).path,
                        self.sources.file(used.file).path
                    );
                    let error = Diagnostic::new(Code::E0263, span, message);
                    errors.push(error.fix("rename one of them, or use only one of the files."));
                }
            }
        }
        self.errors.extend(errors);
    }

    /// The value of a constant, if there is one with this name.
    pub(super) fn constant(&mut self, name: &str, span: Span) -> Option<Expression> {
        let constant = self.constant_for(name, span)?;
        let (value, ty, place) = (constant.value, constant.ty, constant.place);
        let Some(place) = place else {
            let errors = self.errors.len();
            let value = match value {
                Some(value) => self.expression_for(value, Some(ty)),
                None => self.unknown(span),
            };
            self.errors.truncate(errors);
            return Some(Expression { span, ..value });
        };
        // Usual values bring constants from other files, and names that are
        // written the same can mean something else here.
        let mut known = self.frame.constants.iter();
        let local = match known.find(|(_, other)| **other == place) {
            Some((local, _)) => *local,
            None => {
                let local = Local(self.frame.locals.len() as u32);
                let name = name.to_string();
                self.frame.locals.push(LocalInfo { name, ty });
                self.frame.constants.insert(local, place);
                local
            }
        };
        Some(self.narrowed(Expression {
            kind: ExpressionKind::Local(local),
            ty,
            span,
        }))
    }

    /// Reports a value that gets the name of a constant.
    pub(super) fn check_not_constant(&mut self, name: &str, span: Span) -> bool {
        let Some(constant) = self.constant_for(name, span) else {
            return true;
        };
        let place = self.place_from(constant.span, span);
        let error = Diagnostic::new(
            Code::E0263,
            span,
            format!("{name} is a constant, from {place}, so it always keeps its value."),
        );
        self.error(error.fix("use another name here."));
        false
    }

    /// Whether this is the name of a constant, which can't change.
    pub(super) fn constant_changes(&mut self, name: &str, span: Span) -> bool {
        let Some(constant) = self.constant_for(name, span) else {
            return false;
        };
        let is_number = constant.place.is_none();
        let error = Diagnostic::new(
            Code::E0263,
            span,
            format!("{name} is a constant, so it can't change."),
        );
        self.error(match is_number {
            true => error.fix("store the new value in another name."),
            false => error.fix(format!("change a copy: \"new_{name} = copy of {name}\".")),
        });
        true
    }
}

/// `a, b or c`
fn either(names: &[&str]) -> String {
    match names {
        [first @ .., last] if !first.is_empty() => format!("{} or {last}", first.join(", ")),
        _ => names.concat(),
    }
}
