//! Checks values: what type each one has, and whether they work together.

use super::missing::Handles;
use std::ops::Range;

use super::*;
use crate::headers::DEEPEST_TYPE;
use crate::types::Field;

impl<'a> Checker<'a> {
    pub(super) fn expression(&mut self, value: &'a ast::Expression) -> Expression {
        self.expression_for(value, None)
    }

    /// Checks a value that will be used as `wanted`. Only numbers written in
    /// the code, and lists of them, adapt to it (SPEC.md section 6).
    pub(super) fn expression_for(
        &mut self,
        value: &'a ast::Expression,
        wanted: Option<TypeId>,
    ) -> Expression {
        use ast::ExpressionKind as Ast;
        let span = value.span;
        // A number doesn't change because it is allowed to be missing.
        let wanted = wanted.map(|wanted| self.types.present(wanted));
        if let Some(function) = wanted.and_then(|wanted| self.types.function(wanted))
            && let Some(id) = self.named_function(value)
        {
            let takes = function.parameters.iter().map(|(_, ty)| Some(*ty));
            let takes: Vec<_> = takes.collect();
            return self.function_value(span, id, &takes);
        }
        if let Ast::Name(name) = &value.kind
            && self.binding(name).is_none()
            && let Some(header) = self.headers.get(name, span.file)
            && header.foreign.is_some()
        {
            let message = format!("{name} is a function in C, which can only be called.");
            let error = Diagnostic::new(Code::E0268, span, message);
            self.error(error.fix("write a function of your own that calls it, and use that."));
            return self.unknown(span);
        }
        let (kind, ty) = match &value.kind {
            Ast::Whole(n) => return self.whole(*n, span, wanted),
            Ast::Decimal(n) => return self.decimal(*n, span, wanted),
            Ast::Bool(value) => (ExpressionKind::Bool(*value), Types::BOOL),
            Ast::Text(_) => (ExpressionKind::Text(self.pieces_of(value)), Types::TEXT),
            Ast::Name(name) => match self.binding(name) {
                Some(binding) => {
                    let (local, ty) = (binding.local, binding.ty);
                    self.frame.used.insert(name.clone());
                    let kind = ExpressionKind::Local(local);
                    return self.narrowed(Expression { kind, ty, span });
                }
                None => {
                    if let Some(constant) = self.constant(name, span) {
                        return constant;
                    }
                    let error = self.missing_name(name, span);
                    self.error(error);
                    return self.unknown(span);
                }
            },
            Ast::Shape(name) => return self.lone_shape(name, wanted),
            Ast::Negate(inner) => return self.negate(span, inner),
            Ast::Nothing => (ExpressionKind::Nothing, Types::NOTHING),
            Ast::Problem => return self.problem(span),
            Ast::Otherwise(otherwise) => return self.otherwise(span, otherwise, wanted, true),
            Ast::Not(_) => return self.reasoned(value).0,
            Ast::Binary {
                operator,
                left,
                right,
            } => match operator {
                Operator::And | Operator::Or => return self.reasoned(value).0,
                Operator::IsIn => return self.is_in(span, left, right),
                Operator::IsNotIn => {
                    let is_in = self.is_in(span, left, right);
                    let kind = ExpressionKind::Not(Box::new(is_in));
                    let ty = Types::BOOL;
                    return Expression { kind, ty, span };
                }
                Operator::Compare(compare @ (Compare::Is | Compare::IsNot))
                    if matches!(left.kind, Ast::Shape(_))
                        != matches!(right.kind, Ast::Shape(_)) =>
                {
                    let (value, name) = match (&left.kind, &right.kind) {
                        (Ast::Shape(name), _) => (right, name),
                        (_, Ast::Shape(name)) => (left, name),
                        _ => unreachable!("one of them is a shape"),
                    };
                    let asked = self.is_shape(span, value, &[name]);
                    if *compare == Compare::Is {
                        return asked;
                    }
                    let kind = ExpressionKind::Not(Box::new(asked));
                    let ty = Types::BOOL;
                    return Expression { kind, ty, span };
                }
                Operator::Compare(compare @ (Compare::Is | Compare::IsNot))
                    if matches!(right.kind, Ast::Nothing) =>
                {
                    return self.check_for_nothing(span, *compare, left);
                }
                Operator::Compare(compare @ (Compare::Is | Compare::IsNot))
                    if matches!(left.kind, Ast::Nothing) =>
                {
                    return self.check_for_nothing(span, *compare, right);
                }
                Operator::Compare(compare) => {
                    let (left, right) = self.pair(left, right);
                    return self.compare(span, *compare, left, right);
                }
                Operator::Math(Math::Add) => return self.sum(value),
                Operator::Math(math) => {
                    // These places have the parentheses of both sides, if there
                    // are any, and what comes out of `pair` hasn't.
                    let span = left.span.to(right.span);
                    let (left, right) = self.pair(left, right);
                    return self.math(span, *math, left, right);
                }
            },
            Ast::Call {
                function,
                arguments,
            } => match function {
                Function::Copy => {
                    let inner = self.expression_for(&arguments[0], wanted);
                    let inner = self.not_nothing(inner);
                    let ty = inner.ty;
                    (ExpressionKind::Copy(Box::new(inner)), ty)
                }
                Function::BuiltIn(function) => {
                    return self.built_in(span, *function, &arguments[0], wanted);
                }
                Function::Add => {
                    self.error(
                        Diagnostic::new(
                            Code::E0224,
                            span,
                            "add changes a list and doesn't return anything, so there is no value here.",
                        )
                        .fix("put it on its own line, and use the list after it."),
                    );
                    return self.unknown(span);
                }
                Function::Remove => return self.remove(span, arguments),
                Function::RemoveValue => unreachable!("the parser makes it a line of its own"),
                Function::Defined(id) => {
                    return self.call(span, *id, arguments, Handles::default());
                }
                Function::Value | Function::Broken => {
                    unreachable!("the parser makes no such calls")
                }
            },
            Ast::CallValue { .. } => return self.any_call(value, Handles::default()),
            Ast::Give(inner) => {
                let inner = self.expression_for(inner, wanted);
                let inner = self.not_nothing(inner);
                let ty = inner.ty;
                (ExpressionKind::Give(Box::new(inner)), ty)
            }
            Ast::Convert { to, value } => return self.convert(span, to, value),
            Ast::List(items) => return self.list(span, items, wanted),
            Ast::Map { keys, values } => return self.map(span, keys, values, wanted),
            Ast::Thing { name, fields } => return self.thing(span, name, fields, wanted),
            Ast::Field(inner, name) => return self.field(span, inner, name),
            Ast::Item(list, position) => return self.item(span, list, position),
        };
        Expression { kind, ty, span }
    }

    // Written values

    fn whole(&mut self, n: i128, span: Span, wanted: Option<TypeId>) -> Expression {
        let ty = match wanted {
            Some(wanted) if self.types.is_number(wanted) => wanted,
            _ => Types::INT,
        };
        if !self.types.fits(n, ty) {
            let (low, high) = self
                .types
                .range(ty)
                .expect("only whole numbers have limits");
            let name = self.types.with_article(ty);
            self.error(Diagnostic::new(
                Code::E0204,
                span,
                format!("This number doesn't fit in {name}, which goes from {low} to {high}."),
            ));
        }
        let kind = match self.types.get(ty) {
            Type::Decimal { bits: 32 } => ExpressionKind::Decimal(f64::from(n as f32)),
            Type::Decimal { .. } => ExpressionKind::Decimal(n as f64),
            _ => ExpressionKind::Whole(n),
        };
        Expression { kind, ty, span }
    }

    fn decimal(&mut self, n: f64, span: Span, wanted: Option<TypeId>) -> Expression {
        let ty = match wanted {
            Some(wanted) if self.types.is_decimal(wanted) => wanted,
            _ => Types::FLOAT,
        };
        let mut n = n;
        let mut limit = "1.8e308";
        if self.types.get(ty) == (Type::Decimal { bits: 32 }) {
            // Read it again, because rounding twice can give another number.
            let written = self.sources.text(span);
            let written = written.replace([' ', '(', ')'], "");
            n = f64::from(written.parse().unwrap_or(n as f32));
            limit = "3.4e38";
        }
        if n.is_infinite() {
            let name = self.types.with_article(ty);
            self.error(Diagnostic::new(
                Code::E0204,
                span,
                format!("This number is too large for {name}, which goes up to about {limit}."),
            ));
        }
        Expression {
            kind: ExpressionKind::Decimal(n),
            ty,
            span,
        }
    }

    /// The type a value has by itself, if it can still take another one:
    /// numbers written in the code, `nothing`, and lists of them.
    pub(super) fn natural(&mut self, value: &'a ast::Expression) -> Option<TypeId> {
        match &value.kind {
            ast::ExpressionKind::Whole(_) => Some(Types::INT),
            ast::ExpressionKind::Decimal(_) => Some(Types::FLOAT),
            ast::ExpressionKind::Nothing => Some(Types::NOTHING),
            ast::ExpressionKind::Call {
                function: Function::Copy,
                arguments,
            } => self.natural(&arguments[0]),
            ast::ExpressionKind::List(items) => {
                let mut item = Types::UNKNOWN;
                for value in items {
                    let ty = self.natural(value)?;
                    item = self.common(item, ty)?;
                }
                Some(self.types.list_of(item))
            }
            _ => None,
        }
    }

    /// The type that fits two written values.
    fn common(&mut self, a: TypeId, b: TypeId) -> Option<TypeId> {
        match (self.types.get(a), self.types.get(b)) {
            _ if a == b => Some(a),
            (Type::Unknown | Type::Nothing, _) => Some(b),
            (_, Type::Unknown | Type::Nothing) => Some(a),
            (Type::List(a), Type::List(b)) => {
                let item = self.common(a, b)?;
                Some(self.types.list_of(item))
            }
            _ if self.types.is_number(a) && self.types.is_number(b) => Some(Types::FLOAT),
            _ => None,
        }
    }

    /// Whether a written value of type `natural` can become a `wanted`.
    fn adapts(&self, natural: TypeId, wanted: TypeId) -> bool {
        let wanted = self.types.present(wanted);
        match (self.types.get(natural), self.types.get(wanted)) {
            (Type::Unknown | Type::Nothing, _) | (_, Type::Unknown) => true,
            (Type::List(natural), Type::List(wanted) | Type::Set(wanted)) => {
                self.adapts(natural, wanted)
            }
            // An empty list can be an empty map.
            (Type::List(natural), Type::Map(..)) => natural == Types::UNKNOWN,
            (Type::Whole { .. }, _) => self.types.is_number(wanted),
            (Type::Decimal { .. }, _) => self.types.is_decimal(wanted),
            _ => false,
        }
    }

    /// Checks a value next to one of type `other`, which it adapts to if it can.
    pub(super) fn next_to(&mut self, value: &'a ast::Expression, other: TypeId) -> Expression {
        let natural = self.natural(value);
        let adapts = natural.is_none_or(|natural| self.adapts(natural, other));
        self.expression_for(value, adapts.then_some(other))
    }

    /// Checks both sides of an operator. A written side adapts to the other.
    pub(super) fn pair(
        &mut self,
        left: &'a ast::Expression,
        right: &'a ast::Expression,
    ) -> (Expression, Expression) {
        if self.natural(left).is_some() && self.natural(right).is_none() {
            let right = self.expression(right);
            return (self.next_to(left, right.ty), right);
        }
        let left = self.expression(left);
        let right = self.next_to(right, left.ty);
        (left, right)
    }

    // Lists

    fn list(
        &mut self,
        span: Span,
        items: &'a [ast::Expression],
        wanted: Option<TypeId>,
    ) -> Expression {
        let kind = wanted.map(|wanted| self.types.get(wanted));
        if let Some(Type::Map(key, value)) = kind
            && items.is_empty()
        {
            return Expression {
                kind: ExpressionKind::Map(Vec::new()),
                ty: self.types.map_of(key, value),
                span,
            };
        }
        let is_set = matches!(kind, Some(Type::Set(_)));
        let wanted = match kind {
            Some(Type::List(item) | Type::Set(item)) => Some(item),
            _ => None,
        };
        let what = match is_set {
            true => ("values of a set", "This set holds"),
            false => ("items of a list", "This list holds"),
        };
        let (items, item) = self.alike(span, items, wanted, what);
        if self.types.depth(item) >= DEEPEST_TYPE {
            self.error(
                Diagnostic::new(
                    Code::E0118,
                    span,
                    "This list has too many lists inside each other to follow.",
                )
                .fix("put the inner lists in a thing."),
            );
            return self.unknown(span);
        }
        Expression {
            kind: match is_set {
                true => ExpressionKind::Set(items),
                false => ExpressionKind::List(items),
            },
            ty: match is_set {
                true => self.types.set_of(item),
                false => self.types.list_of(item),
            },
            span,
        }
    }

    /// Values that all have to be of the same type, and that type. `what` says
    /// what they are, for the errors.
    pub(super) fn alike(
        &mut self,
        span: Span,
        items: &'a [ast::Expression],
        wanted: Option<TypeId>,
        (what, these): (&str, &str),
    ) -> (Vec<Expression>, TypeId) {
        let mut checked: Vec<Option<Expression>> = items.iter().map(|_| None).collect();
        let mut item = match wanted {
            Some(wanted) => wanted,
            None => match self.deciding_item(items) {
                // The first item that can't adapt decides for all of them.
                Some(at) => {
                    let first = self.expression(&items[at]);
                    let ty = first.ty;
                    checked[at] = Some(first);
                    ty
                }
                None => self.item_of_written(span, items),
            },
        };
        for (value, checked) in items.iter().zip(&mut checked) {
            if checked.is_none() {
                let value = self.next_to(value, item);
                if self.types.is_unknown(item) && self.types.accepts(item, value.ty) {
                    item = value.ty;
                }
                *checked = Some(value);
            }
        }
        let items: Vec<Expression> = checked.into_iter().flatten().collect();
        if let Some(first) = items.first()
            && !self.types.accepts(item, first.ty)
        {
            // When nothing fits what is wanted, this is another kind of list,
            // and whoever wanted the other one says so.
            let none_fit = !items.iter().any(|value| self.types.accepts(item, value.ty));
            if wanted.is_none() || none_fit {
                item = first.ty;
            }
        }
        for value in &items {
            if self.types.accepts(item, value.ty) || self.only_unchecked(item, value) {
                continue;
            }
            let error = Diagnostic::new(
                Code::E0238,
                value.span,
                format!(
                    "All {what} have the same type. {these} {}, but this is {}.",
                    self.types.described(item),
                    self.types.described(value.ty)
                ),
            );
            if value.ty == Types::NOTHING {
                let name = self.frame.storing.as_deref().unwrap_or("names");
                self.error(error.fix(format!(
                    "write its type where it is first stored, if items may be missing: \"{name}: List of ({} or nothing) = ...\".",
                    self.types.name(item)
                )));
                continue;
            }
            self.error_with_conversion(error, item, value);
        }
        let fitted = items.into_iter().map(|value| self.fitted(value, item));
        (fitted.collect(), item)
    }

    /// The first item whose type can't change.
    fn deciding_item(&mut self, items: &'a [ast::Expression]) -> Option<usize> {
        items.iter().position(|item| self.natural(item).is_none())
    }

    /// The type of the items when all of them are written numbers, or lists of
    /// them. One decimal number makes all of them decimal.
    fn item_of_written(&mut self, span: Span, items: &'a [ast::Expression]) -> TypeId {
        let mut item = Types::UNKNOWN;
        for value in items {
            let ty = self.natural(value).expect("no item decides the type");
            match self.common(item, ty) {
                Some(common) => item = common,
                // The items that differ get an error of their own.
                None => return item,
            }
        }
        if self.types.is_unknown(item) {
            let error = Diagnostic::new(
                Code::E0239,
                span,
                "This list is empty, so Flowt can't tell what it will hold.",
            );
            let name = self.frame.storing.as_deref().unwrap_or("names");
            let written = match items {
                [] => "List of Text = []",
                _ => "List of List of Text = [[]]",
            };
            let fix = format!("write its type where it is first stored: \"{name}: {written}\".");
            self.error(error.fix(fix));
        }
        if self.types.is_nothing(item) {
            let error = Diagnostic::new(
                Code::E0248,
                span,
                "This list only has nothing in it, so Flowt can't tell what else it will hold.",
            );
            let name = self.frame.storing.as_deref().unwrap_or("names");
            self.error(error.fix(format!(
                "write its type where it is first stored: \"{name}: List of (Text or nothing) = ...\"."
            )));
            // The lists inside it don't need the same error.
            let depth = self.types.depth(item);
            item = (0..depth).fold(Types::UNKNOWN, |item, _| self.types.list_of(item));
        }
        item
    }

    fn item(
        &mut self,
        span: Span,
        list: &'a ast::Expression,
        position: &'a ast::Expression,
    ) -> Expression {
        let list = self.expression(list);
        let list = self.present(list);
        if let Type::Map(..) = self.types.get(list.ty) {
            return self.entry(span, list, position);
        }
        let position = self.expression(position);
        let source = self.sources.text(list.span);
        if !matches!(self.types.get(list.ty), Type::List(_) | Type::Unknown) {
            let described = self.types.described(list.ty);
            let error = Diagnostic::new(
                Code::E0236,
                list.span,
                format!("Only lists and maps have items, but this is {described}."),
            );
            let at = self.as_position(&position);
            self.error(match list.ty {
                Types::TEXT if source.contains('\n') => {
                    error.fix("store it in a name first, and go through its letters with \"for\".")
                }
                Types::TEXT => error.fix(format!(
                    "go through its letters with \"for\", or write \"part of {source} from {at} to {at}\", which needs \"use text\"."
                )),
                _ => error,
            });
            return self.unknown(span);
        }
        let last = |back| format!("{source}[count of {source} - {back}]");
        let item = self.item_at(span, list, position, last);
        self.narrowed(item)
    }

    /// `remove at 0 from changing jobs`
    pub(super) fn remove(&mut self, span: Span, arguments: &'a [ast::Expression]) -> Expression {
        let position = self.expression(&arguments[0]);
        let Some(list) = self.place(&arguments[1]) else {
            return self.unknown(span);
        };
        let list = self.present(list);
        self.changed(&list);
        if !matches!(self.types.get(list.ty), Type::List(_) | Type::Unknown) {
            let described = self.types.described(list.ty);
            self.error(Diagnostic::new(
                Code::E0223,
                list.span,
                format!("\"remove\" takes an item out of a list, but this is {described}."),
            ));
            return self.unknown(span);
        }
        let source = self.sources.text(list.span);
        let last = |back| format!("remove at (count of {source} - {back}) from changing {source}");
        let item = self.item_at(span, list, position, last);
        Expression {
            ty: item.ty,
            span,
            kind: match item.kind {
                ExpressionKind::Item(..) => ExpressionKind::Remove(Box::new(item)),
                other => other,
            },
        }
    }

    /// An item of a list. `from_end` is how to write the last one, or the ones
    /// before it.
    fn item_at(
        &mut self,
        span: Span,
        list: Expression,
        position: Expression,
        from_end: impl Fn(i128) -> String,
    ) -> Expression {
        let item = self.types.item(list.ty).unwrap_or(Types::UNKNOWN);
        let position = self.present(position);
        let is_known = position.ty != Types::UNKNOWN && list.ty != Types::UNKNOWN;
        if !self.types.is_whole(position.ty) && is_known {
            self.error(Diagnostic::new(
                Code::E0237,
                position.span,
                format!(
                    "A position in a list is a whole number, but this is {}.",
                    self.types.described(position.ty)
                ),
            ));
            return self.unknown(span);
        }
        if let ExpressionKind::Whole(n) = position.kind
            && n < 0
        {
            let error = Diagnostic::new(
                Code::E0237,
                position.span,
                format!("Items are counted from 0 up, so there is no item {n}."),
            );
            self.error(error.fix(format!(
                "count back from the end with \"{}\".",
                from_end(-n)
            )));
        }
        Expression {
            kind: ExpressionKind::Item(Box::new(list), Box::new(position)),
            ty: item,
            span,
        }
    }

    // Things

    fn thing(
        &mut self,
        span: Span,
        name: &ast::Name,
        written: &'a [(ast::Name, ast::Expression)],
        wanted: Option<TypeId>,
    ) -> Expression {
        let shape = self.shape_named(name);
        let number = match shape {
            Some((thing, _)) => Some(thing),
            None => self.headers.thing_number(&name.text, name.span.file),
        };
        let thing = number.map(|at| (at, &self.headers.things[at]));
        let ty = match thing {
            Some((at, thing)) if !thing.any.is_empty() => {
                let fields = match shape {
                    Some((_, shape)) => thing.shapes[shape as usize].fields.clone(),
                    None => 0..thing.fields.len(),
                };
                self.types_for(at, fields, name, written, wanted)
            }
            Some((at, _)) => self.plain_thing(at),
            None => self.find_type(&name.text, name.span),
        };
        let shape = shape.filter(|_| ty != Types::UNKNOWN);
        // Which fields it has, and what to call it.
        let (range, what) = match shape {
            Some((_, shape)) => (
                self.types.shapes(ty)[shape as usize].fields_range(),
                an(&name.text),
            ),
            None => (0..self.types.fields(ty).len(), self.types.with_article(ty)),
        };
        if shape.is_some() && range.is_empty() && written.is_empty() {
            let message = format!("{} has no fields, so it needs no parentheses.", name.text);
            let error = Diagnostic::new(Code::E0121, span, message);
            self.error(error.fix(format!("write \"{}\".", name.text)));
        }
        if shape.is_none() && self.types.get(ty) != Type::Thing {
            let errors = self.errors.len();
            for (_, value) in written {
                self.expression(value);
            }
            // That a list has no type yet is the same mistake again.
            let later = self.errors.split_off(errors);
            let others = later.into_iter().filter(|error| error.code != Code::E0239);
            self.errors.extend(others);
            if ty != Types::UNKNOWN {
                let error = Diagnostic::new(
                    Code::E0121,
                    name.span,
                    format!(
                        "{} isn't a thing, so it can't be made from fields.",
                        name.text
                    ),
                );
                let shapes: Vec<&str> = self.types.shapes(ty).iter().map(|s| &s.name[..]).collect();
                self.error(match shapes.is_empty() {
                    true => error,
                    false => error.fix(format!(
                        "it is a choice, so make one of its shapes: {}.",
                        joined(&shapes)
                    )),
                });
            }
            return self.unknown(span);
        }

        let mut values: Vec<(u32, Expression)> = Vec::new();
        let mut unknown_field = false;
        for (field, value) in written {
            let fields = self.types.fields(ty);
            let known = (range.clone()).find(|at| fields[*at].name == field.text);
            let Some(at) = known else {
                let error = self.no_such_field(ty, range.clone(), &what, field);
                self.error(error);
                self.expression(value);
                unknown_field = true;
                continue;
            };
            let holds = self.types.fields(ty)[at].ty;
            let value = self.next_to(value, holds);
            if values.iter().any(|(other, _)| *other == at as u32) {
                self.error(
                    Diagnostic::new(
                        Code::E0232,
                        field.span,
                        format!("This gives {} a value twice.", field.text),
                    )
                    .fix("leave one of them out."),
                );
            }
            self.check_field(&field.text, holds, &value);
            values.push((at as u32, self.fitted(value, holds)));
        }

        let is_given = |at: &usize| values.iter().any(|(given, _)| *given as usize == *at);
        let left_out: Vec<usize> = range.filter(|at| !is_given(at)).collect();
        let (usual, missing): (Vec<usize>, Vec<usize>) = match thing {
            Some((_, thing)) => (left_out.into_iter()).partition(|at| thing.fields[*at].has_usual),
            None => (Vec::new(), left_out),
        };
        if let Some((at, _)) = thing {
            self.add_usual_values(at, ty, &usual, &mut values);
        }
        let missing: Vec<&Field> = (missing.iter().map(|at| &self.types.fields(ty)[*at])).collect();
        if !missing.is_empty() && !unknown_field {
            let error = Diagnostic::new(
                Code::E0234,
                span,
                format!(
                    "{what} needs a value for every field, and this leaves out {}.",
                    joined(&names_of(&missing))
                ),
            );
            let fields: Vec<String> = (names_of(&missing).iter())
                .map(|name| format!("{name}: ..."))
                .collect();
            let mut fix = format!("add \"{}\".", fields.join(", "));
            let mut optional = missing;
            optional.retain(|field| matches!(self.types.get(field.ty), Type::Maybe(_)));
            if !optional.is_empty() {
                fix += &format!(" {} can be nothing.", joined(&names_of(&optional)));
            }
            self.error(capitalized(error.fix(fix)));
        }
        Expression {
            kind: match shape {
                Some((_, shape)) => ExpressionKind::Shape(shape, values),
                None => ExpressionKind::Thing(values),
            },
            ty,
            span,
        }
    }

    pub(super) fn check_field(&mut self, name: &str, holds: TypeId, value: &Expression) {
        if !self.types.accepts(holds, value.ty) && !self.only_unchecked(holds, value) {
            let error = Diagnostic::new(
                Code::E0203,
                value.span,
                format!(
                    "{name} holds {}, but this is {}.",
                    self.types.described(holds),
                    self.types.described(value.ty)
                ),
            );
            if value.ty == Types::NOTHING {
                let ty = self.types.name(holds);
                self.error(error.fix(format!(
                    "write \"{ty} or nothing\" where {name} gets its type, if it may be missing."
                )));
                return;
            }
            self.error_with_conversion(error, holds, value);
        }
    }

    /// `what` is a thing, or a shape with these fields of a choice.
    fn no_such_field(
        &self,
        ty: TypeId,
        range: Range<usize>,
        what: &str,
        field: &ast::Name,
    ) -> Diagnostic {
        let names: Vec<&str> = self.types.fields(ty)[range]
            .iter()
            .map(|field| field.name.as_str())
            .collect();
        let error = Diagnostic::new(
            Code::E0233,
            field.span,
            format!("{what} has no field called {}.", field.text),
        );
        capitalized(match similar(&field.text, names.iter().copied()) {
            Some(similar) => error.fix(format!("did you mean {similar}?")),
            None if names.is_empty() => error,
            None => error.fix(format!("use one it has: {}.", joined(&names))),
        })
    }

    fn field(&mut self, span: Span, inner: &'a ast::Expression, name: &ast::Name) -> Expression {
        let inner = self.expression(inner);
        let inner = self.present(inner);
        match self.types.get(inner.ty) {
            Type::Thing => {}
            Type::Choice => return self.field_of_choice(span, inner, name),
            Type::Unknown => return self.unknown(span),
            _ => {
                let error = Diagnostic::new(
                    Code::E0235,
                    name.span,
                    format!(
                        "Only a thing has fields, but {} is {}.",
                        self.sources.text(inner.span),
                        self.types.described(inner.ty)
                    ),
                );
                let counts = matches!(&name.text[..], "count" | "len" | "length" | "size");
                let is_list = self.types.item(inner.ty).is_some();
                self.error(match counts && is_list {
                    true => error.fix(format!(
                        "write \"count of {}\".",
                        self.as_argument(inner.span)
                    )),
                    false => error,
                });
                return self.unknown(span);
            }
        }
        let fields = self.types.fields(inner.ty);
        let Some(at) = fields.iter().position(|field| field.name == name.text) else {
            let what = self.types.with_article(inner.ty);
            let error = self.no_such_field(inner.ty, 0..fields.len(), &what, name);
            self.error(error);
            return self.unknown(span);
        };
        self.narrowed(Expression {
            ty: fields[at].ty,
            kind: ExpressionKind::Field(Box::new(inner), at as u32),
            span,
        })
    }

    // Built-in functions and conversions

    fn built_in(
        &mut self,
        span: Span,
        function: BuiltIn,
        argument: &'a ast::Expression,
        wanted: Option<TypeId>,
    ) -> Expression {
        let name = function.name();
        if function == BuiltIn::Root {
            let wanted = wanted.filter(|wanted| self.types.is_decimal(*wanted));
            let number = self.expression_for(argument, wanted);
            let number = self.present(number);
            if !self.types.is_number(number.ty) {
                self.wrong_built_in(name, "a number", &number);
                return self.unknown(span);
            }
            let number = self.to_decimal(number);
            return Expression {
                ty: number.ty,
                kind: ExpressionKind::BuiltIn(function, Box::new(number)),
                span,
            };
        }

        let list = self.expression(argument);
        let list = self.present(list);
        let item = match self.types.get(list.ty) {
            Type::List(item) => item,
            Type::Map(..) | Type::Set(_) if function == BuiltIn::Count => Types::UNKNOWN,
            Type::Unknown => Types::UNKNOWN,
            _ => {
                self.wrong_built_in(name, "a list", &list);
                return self.unknown(span);
            }
        };
        let numbers = self.types.is_number(item) || item == Types::UNKNOWN;
        if function != BuiltIn::Count && !numbers {
            self.wrong_built_in(name, "a list of numbers", &list);
            return self.unknown(span);
        }
        let ty = match function {
            BuiltIn::Count => Types::INT,
            BuiltIn::Average if self.types.is_whole(item) => Types::FLOAT,
            _ => item,
        };
        Expression {
            kind: ExpressionKind::BuiltIn(function, Box::new(list)),
            ty,
            span,
        }
    }

    fn wrong_built_in(&mut self, name: &str, needs: &str, value: &Expression) {
        if value.ty != Types::UNKNOWN {
            let described = self.types.described(value.ty);
            let error = Diagnostic::new(
                Code::E0223,
                value.span,
                format!("\"{name} of\" needs {needs}, but this is {described}."),
            );
            let source = self.as_argument(value.span);
            self.error(match (name, value.ty) {
                ("count", Types::TEXT) => error.fix(format!(
                    "write \"length of {source}\" to count its letters, which needs \"use text\"."
                )),
                _ => error,
            });
        }
    }

    /// `Float of n`
    fn convert(&mut self, span: Span, to: &ast::Name, value: &'a ast::Expression) -> Expression {
        let ty = match &to.text[..] {
            "List" => None,
            name => Some(self.find_type(name, to.span)),
        };
        let source = self.sources.text(value.span);
        let ty = match ty {
            Some(ty) if self.types.is_number(ty) => ty,
            Some(Types::UNKNOWN) => {
                self.expression(value);
                return self.unknown(span);
            }
            _ => {
                self.expression(value);
                let error = Diagnostic::new(
                    Code::E0242,
                    to.span,
                    format!(
                        "Only numbers can be converted, and only to other numbers. {} isn't a number type.",
                        to.text
                    ),
                );
                self.error(match ty {
                    Some(Types::TEXT) if !source.contains('"') => error.fix(format!(
                        "put the value in a text: \"{{{source}}}\", with its quotes."
                    )),
                    Some(Types::BOOL) => error.fix(format!(
                        "compare the value with something: \"{source} is not 0\"."
                    )),
                    _ => error,
                });
                return self.unknown(span);
            }
        };
        let value = self.expression_for(value, Some(ty));
        let value = self.present(value);
        if !self.types.is_number(value.ty) {
            if value.ty != Types::UNKNOWN {
                let described = self.types.described(value.ty);
                let error = Diagnostic::new(
                    Code::E0242,
                    value.span,
                    format!("Only numbers can be converted, but this is {described}."),
                );
                self.error(match value.ty {
                    Types::TEXT => error.fix(format!(
                        "write \"{} from {}\" to read a number that is written in a text.",
                        to.text,
                        self.as_argument(value.span)
                    )),
                    _ => error,
                });
            }
            return Expression {
                ty,
                ..self.unknown(span)
            };
        }
        Expression {
            kind: match value.ty == ty {
                true => value.kind,
                false => ExpressionKind::Convert(Box::new(value)),
            },
            ty,
            span,
        }
    }

    // Text

    /// The parts of a text, or of any value on its way into one.
    pub(super) fn pieces_of(&mut self, value: &'a ast::Expression) -> Vec<Piece> {
        let ast::ExpressionKind::Text(written) = &value.kind else {
            let value = self.expression(value);
            return vec![Piece::Value(self.something(value))];
        };
        let mut pieces = Vec::new();
        for piece in written {
            match piece {
                ast::TextPiece::Rounded(value, decimals) => {
                    let value = self.expression(value);
                    let value = self.present(value);
                    if self.expect_number(&value, "\"with decimals\"") {
                        pieces.push(Piece::Rounded(value, *decimals));
                    }
                }
                ast::TextPiece::Letters(letters) => pieces.push(Piece::Letters(letters.clone())),
                ast::TextPiece::Insert(value) => pieces.extend(self.pieces_of(value)),
            }
        }
        pieces
    }

    // Operators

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

    fn negate(&mut self, span: Span, inner: &'a ast::Expression) -> Expression {
        let inner = self.expression(inner);
        let inner = self.present(inner);
        if !self.expect_number(&inner, "-") {
            return self.unknown(span);
        }
        let ty = inner.ty;
        if self.types.is_whole(ty) && !self.types.is_signed(ty) {
            let error = Diagnostic::new(
                Code::E0244,
                span,
                format!(
                    "This is {}, which has no negative numbers.",
                    self.types.with_article(ty)
                ),
            );
            self.error(error.fix(format!(
                "convert it first: \"-(Int of {})\".",
                self.as_argument(inner.span)
            )));
        }
        Expression {
            kind: ExpressionKind::Negate(Box::new(inner)),
            ty,
            span,
        }
    }

    /// Everything joined by `+`, checked together so that a mistake with text
    /// gets one error and one fix for the whole line.
    fn sum(&mut self, value: &'a ast::Expression) -> Expression {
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

        let (first, second) = self.pair(operands[0], operands[1]);
        let mut so_far = self.mixed(first.ty, second.ty);
        let mut checked = vec![first, second];
        for operand in &operands[2..] {
            let next = self.next_to(operand, so_far);
            so_far = self.mixed(so_far, next.ty);
            checked.push(next);
        }
        if let Some(error) = self.belongs_to_call(&checked[0], &checked[1], "+") {
            self.error(error);
            return self.unknown(value.span);
        }
        if let Some(first_text) = checked.iter().position(|value| value.ty == Types::TEXT) {
            let joined = self.joined_text(&checked, first_text);
            let error = Diagnostic::new(Code::E0205, value.span, "Text can't be joined with +.");
            // A text of several lines doesn't fit into the line of a fix.
            self.error(match joined.contains('\n') {
                true => error.fix("put the values inside one text, each between { and }."),
                false => error
                    .fix(format!("put the values inside one text: \"{joined}\"."))
                    .edit(Edit::Write(value.span, format!("\"{joined}\""))),
            });
            return self.unknown(value.span);
        }
        let mut values = checked.into_iter().zip(operands);
        let (mut sum, first) = values.next().expect("a sum has values");
        for (value, operand) in values {
            let span = first.span.to(operand.span);
            sum = self.math(span, Math::Add, sum, value);
        }
        sum
    }

    /// `part of word from 0 to n - 1` takes 1 from the text, and `n - 1` was
    /// meant. This is the error for that.
    fn belongs_to_call(
        &self,
        left: &Expression,
        right: &Expression,
        symbol: &str,
    ) -> Option<Diagnostic> {
        let ExpressionKind::Call(_, arguments) = &left.kind else {
            return None;
        };
        let is_number = |ty: TypeId| ty != Types::UNKNOWN && self.types.is_number(ty);
        let mut last = arguments.iter().map(|argument| &argument.value);
        let last = last.rfind(|last| last.span.end == left.span.end && is_number(last.ty))?;
        if left.ty == Types::UNKNOWN || is_number(left.ty) || !is_number(right.ty) {
            return None;
        }
        let math = last.span.to(right.span);
        let source = self.sources.text(math);
        let error = Diagnostic::new(
            Code::E0206,
            left.span,
            format!(
                "{symbol} works on numbers, but this is {}.",
                self.types.described(left.ty)
            ),
        );
        let error = error.fix(format!(
            "write \"({source})\" if that belongs together. Without ( ) the call comes first."
        ));
        Some(error.edit(Edit::Write(math, format!("({source})"))))
    }

    /// The type of two numbers added up.
    fn mixed(&self, left: TypeId, right: TypeId) -> TypeId {
        match self.types.is_whole(left) && self.types.is_decimal(right) {
            true => right,
            false => left,
        }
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

    fn math(&mut self, span: Span, math: Math, left: Expression, right: Expression) -> Expression {
        let symbol = math.symbol();
        let (left, right) = (self.present(left), self.present(right));
        if let Some(error) = self.belongs_to_call(&left, &right, symbol) {
            self.error(error);
            return self.unknown(span);
        }
        if !self.expect_number(&left, symbol) || !self.expect_number(&right, symbol) {
            return self.unknown(span);
        }
        let decimal = [&left, &right]
            .into_iter()
            .find(|value| self.types.is_decimal(value.ty));
        if let Some(decimal) = decimal
            && matches!(math, Math::WholeDivide | Math::Remainder)
        {
            let name = self.types.with_article(decimal.ty);
            let error = Diagnostic::new(
                Code::E0216,
                decimal.span,
                format!("{symbol} works on whole numbers only, but this is {name}."),
            );
            self.error(match math {
                Math::WholeDivide => error.fix("use / to divide decimal numbers."),
                _ => error,
            });
            return self.unknown(span);
        }
        if !self.check_sizes(span, &left, &right) {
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

    /// Whether two numbers can be used together. The only types that mix are a
    /// whole number and a `Float`. Reports an error if these don't.
    pub(super) fn check_sizes(
        &mut self,
        span: Span,
        left: &Expression,
        right: &Expression,
    ) -> bool {
        let mixes = |a: TypeId, b: TypeId| self.types.is_whole(a) && b == Types::FLOAT;
        if left.ty == right.ty || mixes(left.ty, right.ty) || mixes(right.ty, left.ty) {
            return true;
        }
        // Convert the one that surely fits in the other.
        let fits = |a: TypeId, b: TypeId| match (self.types.range(a), self.types.range(b)) {
            (Some((low, high)), Some(b)) => b.0 <= low && high <= b.1,
            (Some(_), None) => true,
            (None, None) => b == Types::FLOAT,
            (None, Some(_)) => false,
        };
        let (small, large) = match fits(right.ty, left.ty) {
            true => (right, left),
            false => (left, right),
        };
        let error = Diagnostic::new(
            Code::E0230,
            span,
            format!(
                "This mixes {} with {}, and Flowt doesn't choose which one the answer should be.",
                self.types.with_article(left.ty),
                self.types.with_article(right.ty)
            ),
        );
        self.error(error.fix(format!(
            "convert one of them: \"{} of {}\".",
            self.types.name(large.ty),
            self.as_argument(small.span)
        )));
        false
    }

    fn to_decimal(&self, value: Expression) -> Expression {
        if self.types.is_decimal(value.ty) {
            return value;
        }
        Expression {
            ty: Types::FLOAT,
            span: value.span,
            kind: ExpressionKind::Convert(Box::new(value)),
        }
    }

    /// `"ell" is in word` or `3 is in numbers`
    fn is_in(
        &mut self,
        span: Span,
        wanted: &'a ast::Expression,
        within: &'a ast::Expression,
    ) -> Expression {
        let within = self.expression(within);
        let within = self.present(within);
        let item = match within.ty {
            Types::TEXT => Some(Types::TEXT),
            ty => self.types.item(ty).or(self.types.key(ty)),
        };
        let wanted = self.next_to(wanted, item.unwrap_or(Types::UNKNOWN));
        if let Some(item) = item {
            if !self.types.accepts(item, wanted.ty) && !self.only_unchecked(item, &wanted) {
                let source = self.sources.text(within.span);
                let error = Diagnostic::new(
                    Code::E0257,
                    wanted.span,
                    format!(
                        "{source} holds {}, so {} can never be in it.",
                        self.types.described(item),
                        self.types.described(wanted.ty)
                    ),
                );
                self.error_with_conversion(error, item, &wanted);
            }
        } else if within.ty != Types::UNKNOWN {
            let error = Diagnostic::new(
                Code::E0257,
                within.span,
                format!(
                    "\"is in\" looks in a list, a map, a set or a text, but this is {}.",
                    self.types.described(within.ty)
                ),
            );
            self.error(error);
        }
        let wanted = self.fitted(wanted, item.unwrap_or(Types::UNKNOWN));
        Expression {
            kind: ExpressionKind::IsIn(Box::new(wanted), Box::new(within)),
            ty: Types::BOOL,
            span,
        }
    }

    pub(super) fn compare(
        &mut self,
        span: Span,
        compare: Compare,
        left: Expression,
        right: Expression,
    ) -> Expression {
        let (left, right) = match compare {
            Compare::Is | Compare::IsNot => self.fit_each_other(left, right),
            _ => (self.present(left), self.present(right)),
        };
        let known = left.ty != Types::UNKNOWN && right.ty != Types::UNKNOWN;
        let numbers = self.types.is_number(left.ty) && self.types.is_number(right.ty);
        let ordered = self.types.has_order(left.ty) && left.ty == right.ty;
        if known && !numbers && !ordered {
            let equality = matches!(compare, Compare::Is | Compare::IsNot);
            if equality && !self.types.accepts(left.ty, right.ty) {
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
                let has_order = self.types.has_order(left.ty);
                let wrong = match has_order {
                    true => &right,
                    false => &left,
                };
                self.error(Diagnostic::new(
                    Code::E0208,
                    wrong.span,
                    format!(
                        "{} compares two numbers or two texts, but this is {}.",
                        compare.symbol(),
                        self.types.described(wrong.ty)
                    ),
                ));
            }
        }
        let mixed = numbers && left.ty != right.ty && self.check_sizes(span, &left, &right);
        let (left, right) = match mixed {
            true => (self.to_decimal(left), self.to_decimal(right)),
            false => (left, right),
        };
        Expression {
            kind: ExpressionKind::Compare(compare, Box::new(left), Box::new(right)),
            ty: Types::BOOL,
            span,
        }
    }

    // Fixes

    /// Adds the fix that converts `value` to the type that is expected, unless
    /// that would lose the part after the point.
    pub(super) fn error_with_conversion(
        &mut self,
        error: Diagnostic,
        holds: TypeId,
        value: &Expression,
    ) {
        let fix = self.conversion(holds, value);
        self.error(match fix {
            Some(fix) => error.fix(fix),
            None => error,
        });
    }

    pub(super) fn conversion(&self, holds: TypeId, value: &Expression) -> Option<String> {
        let numbers = self.types.is_number(holds) && self.types.is_number(value.ty);
        let loses = self.types.is_whole(holds) && self.types.is_decimal(value.ty);
        (numbers && !loses).then(|| {
            format!(
                "write \"{} of {}\".",
                self.types.name(holds),
                self.as_argument(value.span)
            )
        })
    }

    /// The source of a position as a value of a call, which has to be an `Int`.
    fn as_position(&self, position: &Expression) -> String {
        let source = self.as_argument(position.span);
        match self.types.is_whole(position.ty) && position.ty != Types::INT {
            true => format!("(Int of {source})"),
            false => source,
        }
    }

    /// The source of a value, in parentheses if a call needs them around it.
    pub(super) fn as_argument(&self, span: Span) -> String {
        let source = self.sources.text(span);
        let mut depth = 0;
        let is_text = source.starts_with('"') && source.matches('"').count() == 2;
        let single = is_text
            || source.char_indices().all(|(at, c)| {
                match c {
                    '(' | '[' => depth += 1,
                    ')' | ']' => depth -= 1,
                    _ => {}
                }
                let inside = depth > 0 || matches!(c, ')' | ']' | '.' | '_');
                inside || c.is_ascii_alphanumeric() || (at == 0 && c == '-')
            });
        match single {
            true => source.to_string(),
            false => format!("({source})"),
        }
    }
}

/// `a`, `a and b`, or `a, b and c`.
pub(super) fn joined(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [name] => name.to_string(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    }
}

/// The message with a capital letter at its start.
pub(super) fn capitalized(mut error: Diagnostic) -> Diagnostic {
    error.message = error.message[..1].to_uppercase() + &error.message[1..];
    error
}

fn names_of<'a>(fields: &[&'a Field]) -> Vec<&'a str> {
    fields.iter().map(|field| field.name.as_str()).collect()
}
