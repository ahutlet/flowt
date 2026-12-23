//! Functions as values: a function that is handed over by its name, and calls
//! to one that is in a name (SPEC.md section 21).

use super::missing::Handles;
use super::*;

impl<'a> Checker<'a> {
    /// The function that this name stands for, if it isn't called here and no
    /// value has the name.
    pub(super) fn named_function(&self, value: &'a ast::Expression) -> Option<FunctionId> {
        let ast::ExpressionKind::Name(name) = &value.kind else {
            return None;
        };
        let header = self.headers.get(name, value.span.file)?;
        match header.function {
            Function::Defined(id) if !header.parameters.is_empty() && header.foreign.is_none() => {
                self.binding(name).is_none().then_some(id)
            }
            _ => None,
        }
    }

    /// A function by its name, for a place that wants one. It `takes` values of
    /// these types, as far as they are known.
    pub(super) fn function_value(
        &mut self,
        span: Span,
        id: FunctionId,
        takes: &[Option<TypeId>],
    ) -> Expression {
        let header = self.headers.defined(id);
        let name = &header.name;
        if header.parameters.len() != takes.len() {
            let values = |count: usize| match count {
                1 => "1 value".to_string(),
                _ => format!("{count} values"),
            };
            let message = format!(
                "{name} is called with {}, and the function that is needed here with {}.",
                values(header.parameters.len()),
                takes.len()
            );
            self.error(Diagnostic::new(Code::E0268, span, message));
            return self.unknown(span);
        }
        let mut known = any::TypeNames::new();
        let mut parameters = Vec::new();
        for (at, (parameter, takes)) in header.parameters.iter().zip(takes).enumerate() {
            let ty = match &parameter.written_type {
                Some(written) if !header.any.is_empty() => {
                    if let Some(takes) = takes
                        && !self.fits_any(written, *takes, &header.any, &mut known)
                    {
                        let message = format!(
                            "{name} can't be used here, because it would be called with {}.",
                            self.types.described(*takes)
                        );
                        self.error(Diagnostic::new(Code::E0268, span, message));
                        return self.unknown(span);
                    }
                    self.known_type(written, &header.any, &known)
                }
                Some(_) => self.signatures[id.0 as usize].parameters[at],
                None => *takes,
            };
            let Some(ty) = ty else {
                let parameter = &parameter.name;
                let message = format!("Nothing here says what {parameter} is in {name}.");
                let error = Diagnostic::new(Code::E0268, span, message);
                self.error(error.fix(format!(
                    "write its type in the first line of {name}, such as \"{parameter}: Int\"."
                )));
                return self.unknown(span);
            };
            parameters.push((parameter.mode, ty));
        }
        let is_unknown = |(_, ty): &(Mode, TypeId)| self.types.is_unknown(*ty);
        if parameters.iter().any(is_unknown) || !self.check_needs(header, &known, span) {
            return self.unknown(span);
        }
        let types = parameters.iter().map(|(_, ty)| *ty).collect();
        let instance = self.instance(id, types, Some(span));
        let Some(result) = self.instances[instance.0 as usize].result else {
            self.result_not_known(&header.shown(), span);
            return self.unknown(span);
        };
        if self.types.is_unknown(result) {
            return self.unknown(span);
        }
        let ty = self.types.function_of(crate::types::Signature {
            parameters,
            result,
            can_fail: header.can_fail,
        });
        let kind = ExpressionKind::Function(instance);
        Expression { kind, ty, span }
    }

    /// `test of 3`, where `test` is a name that has a function.
    fn call_value(
        &mut self,
        span: Span,
        name: &'a ast::Name,
        arguments: &'a [ast::Expression],
        handles: Handles,
    ) -> Expression {
        let Some(binding) = self.binding(&name.text) else {
            let error = self.missing_name(&name.text, name.span);
            self.error(error);
            return self.unknown(span);
        };
        let (local, ty) = (binding.local, binding.ty);
        self.frame.used.insert(name.text.clone());
        let called = self.types.function(ty).cloned();
        let Some(signature) = called.filter(|s| s.parameters.len() == arguments.len()) else {
            if ty != Types::UNKNOWN {
                let message = format!(
                    "{} is {} here, so it can't be called like this.",
                    name.text,
                    self.types.with_article(ty)
                );
                self.error(Diagnostic::new(Code::E0218, name.span, message));
            }
            return self.unknown(span);
        };
        let mut typed = Vec::new();
        for (argument, (mode, ty)) in arguments.iter().zip(&signature.parameters) {
            let (mode, ty) = (*mode, *ty);
            let mut value = match mode {
                Mode::Change => match self.place(argument) {
                    Some(place) if self.types.inside(ty).is_some() => {
                        let place = Self::whole_place(place);
                        self.check_can_change(&place);
                        place
                    }
                    Some(place) => place,
                    None => self.unknown(argument.span),
                },
                _ => self.next_to(argument, ty),
            };
            let fits = match mode {
                Mode::Change => self.types.same(ty, value.ty),
                _ => self.types.accepts(ty, value.ty),
            };
            if !fits && !self.only_unchecked(ty, &value) {
                let error = Diagnostic::new(
                    Code::E0223,
                    value.span,
                    format!(
                        "{} is called with {}, but this is {}.",
                        name.text,
                        self.types.described(ty),
                        self.types.described(value.ty)
                    ),
                );
                match mode {
                    Mode::Change => self.error(error),
                    _ => self.error_with_conversion(error, ty, &value),
                }
            }
            if mode != Mode::Change {
                value = self.fitted(value, ty);
            }
            typed.push(Argument { mode, value });
        }
        for argument in &typed {
            if argument.mode == Mode::Change {
                self.changed(&argument.value);
            }
        }
        let function = Expression {
            kind: ExpressionKind::Local(local),
            ty,
            span: name.span,
        };
        let result = Some(signature.result);
        Expression {
            ty: self.result_type(&name.text, result, signature.can_fail, handles, span),
            kind: ExpressionKind::CallValue(Box::new(function), typed),
            span,
        }
    }

    /// A call to a function of the program or the library, or to one in a name.
    pub(super) fn any_call(&mut self, call: &'a ast::Expression, handles: Handles) -> Expression {
        match &call.kind {
            ast::ExpressionKind::Call {
                function: Function::Defined(id),
                arguments,
            } => self.call(call.span, *id, arguments, handles),
            ast::ExpressionKind::CallValue {
                name, arguments, ..
            } => self.call_value(call.span, name, arguments, handles),
            _ => unreachable!("only these are passed here"),
        }
    }

    /// Whether this is a call to a function that can fail.
    pub(super) fn can_fail(&self, value: &ast::Expression) -> bool {
        match &value.kind {
            ast::ExpressionKind::Call {
                function: Function::Defined(id),
                ..
            } => self.headers.defined(*id).can_fail,
            ast::ExpressionKind::CallValue { name, .. } => {
                let ty = self.binding(&name.text).map(|binding| binding.ty);
                let signature = ty.and_then(|ty| self.types.function(ty));
                signature.is_some_and(|signature| signature.can_fail)
            }
            _ => false,
        }
    }

    /// Whether a call changes one of the values it is given.
    pub(super) fn changes_something(&self, call: &ast::Expression) -> bool {
        match &call.kind {
            ast::ExpressionKind::Call {
                function: Function::Defined(id),
                ..
            } => self.headers.defined(*id).changes_something(),
            ast::ExpressionKind::CallValue { modes, .. } => modes.contains(&Mode::Change),
            _ => false,
        }
    }

    /// The type of what a call returns, if it can be used like this. There is
    /// no `result` yet for a function that is still being checked.
    pub(super) fn result_type(
        &mut self,
        name: &str,
        result: Option<TypeId>,
        can_fail: bool,
        handles: Handles,
        span: Span,
    ) -> TypeId {
        let needs_value = !handles.no_value;
        let ty = match result {
            Some(Types::NOTHING) if needs_value => {
                self.error(
                    Diagnostic::new(
                        Code::E0224,
                        span,
                        format!("{name} doesn't return anything, so there is no value here."),
                    )
                    .fix("call it on its own line, or make it return a value."),
                );
                Types::UNKNOWN
            }
            None if needs_value => {
                self.result_not_known(name, span);
                Types::UNKNOWN
            }
            // Until a `return` says otherwise, it returns nothing.
            None => Types::NOTHING,
            Some(ty) => ty,
        };
        if can_fail && !handles.failure {
            self.not_handled(name, span);
        }
        ty
    }

    fn result_not_known(&mut self, name: &str, span: Span) {
        self.error(
            Diagnostic::new(
                Code::E0225,
                span,
                format!(
                    "{name} calls itself here before its first \"return\", so what it returns isn't known yet."
                ),
            )
            .fix("write the type at the end of its first line, such as \"returns Int\"."),
        );
    }
}
