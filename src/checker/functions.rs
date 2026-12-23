//! Checks functions, once for each set of argument types they are called with.

use super::*;

impl<'a> Checker<'a> {
    pub(super) fn read_signatures(&mut self) {
        for id in 0..self.headers.count_defined() {
            let header = self.headers.defined(FunctionId(id));
            let mut parameters = Vec::new();
            for parameter in &header.parameters {
                let written = parameter.written_type.as_ref();
                parameters.push(written.map(|written| self.written_type(written)));
            }
            let result = header
                .written_result
                .as_ref()
                .map(|written| self.written_type(written));
            self.signatures.push(Signature { parameters, result });

            let untyped = header.parameters.iter().find(|p| p.written_type.is_none());
            if let Some(parameter) = untyped.filter(|_| header.is_public) {
                let span = parameter.span.expect("it is written here");
                self.error(
                    Diagnostic::new(
                        Code::E0228,
                        span,
                        format!(
                            "{} is public, so {} needs a written type.",
                            header.name, parameter.name
                        ),
                    )
                    .fix(format!("add one, such as \"{}: Int\".", parameter.name)),
                );
            }
        }
    }

    /// Functions that nothing calls are checked too, as far as that is
    /// possible without knowing their argument types.
    pub(super) fn check_uncalled(&mut self) {
        for id in (0..self.headers.count_defined()).map(FunctionId) {
            if self.checked.contains(&id) {
                continue;
            }
            let written = &self.signatures[id.0 as usize].parameters;
            let types = written
                .iter()
                .map(|ty| ty.unwrap_or(Types::UNKNOWN))
                .collect();
            self.instance(id, types, None);
        }
    }

    /// Checks a call. `needs_value` is false when it stands on its own line.
    pub(super) fn call(
        &mut self,
        span: Span,
        id: FunctionId,
        arguments: &[ast::Expression],
        needs_value: bool,
    ) -> Expression {
        let header = self.headers.defined(id);
        let mut typed = Vec::new();
        let mut types = Vec::new();
        for (at, argument) in arguments.iter().enumerate() {
            let written = self.signatures[id.0 as usize].parameters[at];
            let mode = header.parameters[at].mode;
            let argument = match written {
                _ if mode == Mode::Change => match self.place(argument) {
                    Some(place) => place,
                    None => self.unknown(argument.span),
                },
                Some(written) => self.next_to(argument, written),
                None => self.expression(argument),
            };
            let ty = written.unwrap_or(argument.ty);
            if !self.types.accepts(ty, argument.ty) {
                let error = Diagnostic::new(
                    Code::E0223,
                    argument.span,
                    format!(
                        "{} needs {} for {}, but this is {}.",
                        header.name,
                        self.types.described(ty),
                        header.parameters[at].name,
                        self.types.described(argument.ty)
                    ),
                );
                // A converted number is a new one, so it can't be changed.
                match mode {
                    Mode::Change => self.error(error),
                    _ => self.error_with_conversion(error, ty, &argument),
                }
            }
            types.push(ty);
            typed.push(Argument {
                mode,
                value: argument,
            });
        }
        let instance = self.instance(id, types, Some(span));
        let result = self.instances[instance.0 as usize].result;
        let name = &header.name;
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
                Types::UNKNOWN
            }
            // Until a `return` says otherwise, it returns nothing.
            None => Types::NOTHING,
            Some(ty) => ty,
        };
        Expression {
            kind: ExpressionKind::Call(instance, typed),
            ty,
            span,
        }
    }

    pub(super) fn call_statement(&mut self, call: &ast::Expression) -> Option<StatementKind> {
        let ast::ExpressionKind::Call {
            function,
            arguments,
        } = &call.kind
        else {
            unreachable!("the parser allows only calls here");
        };
        let id = match function {
            Function::Defined(id) => id,
            Function::Remove => {
                let value = self.remove(call.span, arguments);
                return Some(StatementKind::Call(value));
            }
            _ => return self.add(arguments),
        };
        let value = self.call(call.span, *id, arguments, false);
        let ExpressionKind::Call(instance, _) = value.kind else {
            unreachable!("a call stays one");
        };
        let state = &mut self.instances[instance.0 as usize];
        match state.result {
            Some(Types::NOTHING | Types::UNKNOWN) => {}
            Some(_) => self.unused_result(value.span, *id),
            None => state.unused_results.push(call.span),
        }
        Some(StatementKind::Call(value))
    }

    fn unused_result(&mut self, span: Span, id: FunctionId) {
        let parameters = &self.headers.defined(id).parameters;
        let error = parser::does_nothing(span, self.frame.function.is_some());
        self.error(match parameters.iter().any(|p| p.mode == Mode::Change) {
            // The call also changes something, so it can't just go.
            true => error.fix("store it in a name."),
            false => error,
        });
    }

    /// The function checked for these argument types, checking it now if this
    /// is the first call with them.
    fn instance(&mut self, id: FunctionId, types: Vec<TypeId>, call: Option<Span>) -> Instance {
        let key = (id, types);
        if let Some(known) = self.known_instances.get(&key) {
            return *known;
        }
        let types = key.1.clone();
        let instance = Instance(self.instances.len() as u32);
        self.known_instances.insert(key, instance);
        self.checked.insert(id);
        let header = self.headers.defined(id);
        let written_result = self.signatures[id.0 as usize].result;
        self.instances.push(InstanceState {
            result: written_result,
            returned: None,
            unused_results: Vec::new(),
            body: None,
        });

        let origin = call.and_then(|call| self.origin(id, &types, call));
        let frame = Frame {
            function: Some(CurrentFunction {
                header,
                instance,
                origin,
            }),
            scopes: vec![Scope::new()],
            ..Frame::default()
        };
        let outer = std::mem::replace(&mut self.frame, frame);
        let mut parameters = Vec::new();
        for (parameter, ty) in header.parameters.iter().zip(types) {
            let local = self.local(&parameter.name, ty);
            let mode = parameter.mode;
            parameters.push(Parameter { local, mode });
            let binding = Binding {
                local,
                ty,
                span: parameter.span.expect("it is written in a header"),
                kind: Kind::Parameter(mode),
                type_written: parameter.written_type.is_some(),
                first_number: None,
                list: None,
            };
            self.bind(&parameter.name, binding);
        }
        let name = header.span.expect("defined functions have a place");
        let written = self.bodies[&id];
        let errors = self.errors.len();
        let (block, inside) = self.block(name, written, None);
        if self.errors.len() == errors {
            self.check_seems_to_change(header, written, parameters.len());
        }
        if !inside.leaves {
            self.check_end(header, instance, name);
        }
        let state = &mut self.instances[instance.0 as usize];
        let result = *state.result.get_or_insert(Types::NOTHING);
        if !matches!(result, Types::NOTHING | Types::UNKNOWN) {
            for span in std::mem::take(&mut state.unused_results) {
                self.unused_result(span, id);
            }
        }
        let frame = std::mem::replace(&mut self.frame, outer);
        self.instances[instance.0 as usize].body = Some(Body {
            name: Some(name),
            name_text: header.name.clone(),
            parameters,
            types_written: header.parameters.iter().all(|p| p.written_type.is_some()),
            result,
            locals: frame.locals,
            block,
        });
        instance
    }

    /// `total = 5` in a function looks like it changes a total outside.
    /// What is stored into a parameter does go outside, if it is `changing`.
    fn check_seems_to_change(&mut self, header: &Header, body: &ast::Block, parameters: usize) {
        for local in self.frame.locals.iter().skip(parameters) {
            let name = &local.name;
            if self.frame.used.contains(name) || find_store(self.top_level, name).is_none() {
                continue;
            }
            // Loop variables have no store.
            let Some(store) = find_store(&body.statements, name) else {
                continue;
            };
            let function = &header.name;
            let error = Diagnostic::new(
                Code::E0229,
                store.span,
                format!(
                    "This makes a new {name} that only exists inside {function}, and nothing uses it. The {name} outside doesn't change."
                ),
            );
            self.errors.push(error.fix(format!(
                "return the value instead, and store it where {function} is called."
            )));
        }
    }

    /// Which call a function without written types is being checked for.
    fn origin(&self, id: FunctionId, types: &[TypeId], call: Span) -> Option<String> {
        let header = self.headers.defined(id);
        let untyped: Vec<String> = header
            .parameters
            .iter()
            .zip(types)
            .filter(|(parameter, ty)| parameter.written_type.is_none() && **ty != Types::UNKNOWN)
            .map(|(parameter, ty)| format!("{} is {}", parameter.name, self.types.name(*ty)))
            .collect();
        (!untyped.is_empty()).then(|| {
            format!(
                " This comes from the call on line {}, where {}.",
                self.line(call),
                untyped.join(" and ")
            )
        })
    }

    /// The end of the function can be reached, so it can't promise a value.
    fn check_end(&mut self, header: &Header, instance: Instance, name: Span) {
        let state = &self.instances[instance.0 as usize];
        let Some(result) = state.result else { return };
        if matches!(result, Types::NOTHING | Types::UNKNOWN) {
            return;
        }
        let promise = match state.returned {
            Some(returned) => format!(
                "returns {} on line {}",
                self.types.name(result),
                self.line(returned)
            ),
            None => format!("should return {}", self.types.described(result)),
        };
        self.error(
            Diagnostic::new(
                Code::E0227,
                name,
                format!(
                    "{} {promise}, but it can also reach its end without returning anything.",
                    header.name
                ),
            )
            .fix("add a \"return\" as its last line."),
        );
    }

    pub(super) fn return_statement(
        &mut self,
        span: Span,
        value: Option<&ast::Expression>,
    ) -> StatementKind {
        let function = self.frame.function.as_ref().expect("the parser checked");
        let header = function.header;
        let at = function.instance.0 as usize;
        let known = self.instances[at].result;
        let value = value.map(|value| match known {
            Some(known) => self.next_to(value, known),
            None => self.expression(value),
        });
        let (ty, place) = match &value {
            Some(value) => (value.ty, value.span),
            None => (Types::NOTHING, span),
        };
        // Working out the value can settle the type, through recursion.
        let expected = *self.instances[at].result.get_or_insert(ty);
        let returned = *self.instances[at].returned.get_or_insert(place);
        let public_needs_type = header.is_public
            && header.written_result.is_none()
            && !matches!(ty, Types::NOTHING | Types::UNKNOWN);
        if public_needs_type {
            self.error(
                Diagnostic::new(
                    Code::E0228,
                    place,
                    format!(
                        "{} is public, so its first line has to state what it returns.",
                        header.name
                    ),
                )
                .fix(format!(
                    "add \"returns {}\" at the end of its first line.",
                    self.types.name(ty)
                )),
            );
        } else if !self.types.accepts(expected, ty)
            || (expected == Types::NOTHING) != (ty == Types::NOTHING)
        {
            let error = self.wrong_return(header, expected, ty, returned, place);
            let fix = value
                .as_ref()
                .and_then(|value| self.conversion(expected, value));
            self.error(match fix {
                Some(fix) => error.fix(fix),
                None => error,
            });
        }
        StatementKind::Return(self.leave(), value)
    }

    fn wrong_return(
        &self,
        header: &Header,
        expected: TypeId,
        ty: TypeId,
        returned: Span,
        place: Span,
    ) -> Diagnostic {
        let promise = match header.written_result {
            Some(_) => format!("should return {}", self.types.described(expected)),
            None => format!(
                "returns {} on line {}",
                match expected {
                    Types::UNKNOWN => "a value".to_string(),
                    _ => self.types.with_article(expected),
                },
                self.line(returned)
            ),
        };
        let this = match ty {
            Types::UNKNOWN => "this returns a value".to_string(),
            Types::NOTHING => "this returns nothing".to_string(),
            _ => format!("this is {}", self.types.described(ty)),
        };
        let error = Diagnostic::new(
            Code::E0226,
            place,
            format!("{} {promise}, but {this}.", header.name),
        );
        match self.types.is_whole(expected) && self.types.is_decimal(ty) {
            true => error.fix(format!(
                "write \"returns {}\" at the end of its first line.",
                self.types.name(ty)
            )),
            false => error.fix("return the same kind of value every time."),
        }
    }
}
