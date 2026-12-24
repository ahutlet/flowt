//! Checks functions, once for each set of argument types they are called with.

use super::missing::Handles;
use super::*;

impl<'a> Checker<'a> {
    pub(super) fn read_signatures(&mut self) {
        for id in 0..self.headers.count_defined() {
            let header = self.headers.defined(FunctionId(id));
            // Each name after `any` is a type of its own here, to check the
            // function for every type at once.
            for name in &header.any {
                self.check_free(name);
                let compares = header.compares.iter().any(|other| other.text == name.text);
                let ty = self.types.add_any(&name.text, compares);
                self.frame.type_names.insert(name.text.clone(), ty);
            }
            let mut parameters = Vec::new();
            for parameter in &header.parameters {
                let written = parameter.written_type.as_ref();
                parameters.push(written.map(|written| self.written_type(written)));
            }
            let result = match &header.written_result {
                Some(written) => Some(self.written_type(written)),
                // It says `returns nothing or fails`.
                None => header.can_fail.then_some(Types::NOTHING),
            };
            self.signatures.push(Signature { parameters, result });
            self.frame.type_names.clear();
            if header.foreign.is_some() {
                self.check_types_for_c(header, id);
            }
            if header.is_public {
                let written = header
                    .parameters
                    .iter()
                    .filter_map(|p| p.written_type.as_ref());
                for written in written.chain(&header.written_result) {
                    self.check_public(written, &header.name);
                }
            }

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
            // The library has its own tests.
            let is_library = self.is_library(id);
            let is_any = !self.headers.defined(id).any.is_empty();
            if self.checked.contains(&id) && !is_any || is_library {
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

    /// Checks a call.
    pub(super) fn call(
        &mut self,
        span: Span,
        id: FunctionId,
        arguments: &'a [ast::Expression],
        handles: Handles,
    ) -> Expression {
        let header = self.headers.defined(id);
        let mut known = any::TypeNames::new();
        let mut checked: Vec<Option<(Argument, TypeId)>> = Vec::new();
        checked.resize_with(arguments.len(), || None);
        let mut order: Vec<usize> = (0..arguments.len()).collect();
        if !header.any.is_empty() {
            // What is only written, such as a number, adapts to the others, and
            // whole numbers to decimal ones.
            // A function without written types gets them from the others.
            order.sort_by_key(|at| match self.natural(&arguments[*at]) {
                None if self.named_function(&arguments[*at]).is_some() => 3,
                None => 0,
                Some(ty) if self.types.is_decimals(ty) => 1,
                Some(_) => 2,
            });
        }
        for at in order {
            let argument = &arguments[at];
            let written_type = header.parameters[at].written_type.as_ref();
            let is_any = !header.any.is_empty() && written_type.is_some();
            let written = match written_type {
                Some(written) if is_any => self.known_type(written, &header.any, &known),
                _ => self.signatures[id.0 as usize].parameters[at],
            };
            let mode = header.parameters[at].mode;
            // What a function changes it may look at too.
            if mode == Mode::Change
                && let ast::ExpressionKind::Name(name) = &argument.kind
            {
                self.frame.used.insert(name.clone());
            }
            let mut argument = match written {
                _ if mode == Mode::Change => match self.place(argument) {
                    // It gets the whole place if it may store nothing there.
                    Some(place) if written.is_some_and(|ty| self.types.inside(ty).is_some()) => {
                        let place = Self::whole_place(place);
                        self.check_can_change(&place);
                        place
                    }
                    Some(place) => place,
                    None => self.unknown(argument.span),
                },
                Some(written) => self.next_to(argument, written),
                None => match (
                    written_type.map(|written| &written.kind),
                    self.named_function(argument),
                ) {
                    (Some(ast::TypeNameKind::Function(function)), Some(id)) => {
                        let parameters = function.parameters.iter();
                        let takes: Vec<_> = parameters
                            .map(|(_, _, part)| self.known_type(part, &header.any, &known))
                            .collect();
                        self.function_value(argument.span, id, &takes)
                    }
                    _ => self.expression(argument),
                },
            };
            if written.is_none()
                && let Some(written) = written_type
            {
                if !self.fits_any(written, argument.ty, &header.any, &mut known) {
                    let error = Diagnostic::new(
                        Code::E0223,
                        argument.span,
                        format!(
                            "{} needs {} for {}, but this is {}.",
                            header.shown(),
                            match self.sources.text(written.span) {
                                name if name.starts_with("any ") => name.to_string(),
                                name => an(&with_anything(name)),
                            },
                            header.parameters[at].name,
                            self.types.described(argument.ty)
                        ),
                    );
                    self.error(error);
                    argument = self.unknown(argument.span);
                }
                let ty = self.known_type(written, &header.any, &known);
                let ty = ty.unwrap_or(Types::UNKNOWN);
                if mode != Mode::Change {
                    argument = self.fitted(argument, ty);
                }
                let value = argument;
                checked[at] = Some((Argument { mode, value }, ty));
                continue;
            }
            if written.is_none() && argument.ty == Types::NOTHING {
                let parameter = &header.parameters[at].name;
                let error = Diagnostic::new(
                    Code::E0248,
                    argument.span,
                    format!(
                        "{} doesn't say what {parameter} is when it is there.",
                        header.name
                    ),
                );
                self.error(error.fix(format!(
                    "write its type in the first line of {}, such as \"{parameter}: Int or nothing\".",
                    header.name
                )));
                argument = self.unknown(argument.span);
            }
            let ty = written.unwrap_or(argument.ty);
            let fits = match mode {
                // What is changed stays where it is, so it can't be fitted.
                Mode::Change => self.types.same(ty, argument.ty),
                _ => self.types.accepts(ty, argument.ty),
            };
            if !fits && !self.only_unchecked(ty, &argument) {
                let error = Diagnostic::new(
                    Code::E0223,
                    argument.span,
                    format!(
                        "{} needs {} for {}, but this is {}.",
                        header.shown(),
                        self.types.described(ty),
                        header.parameters[at].name,
                        self.types.described(argument.ty)
                    ),
                );
                // A converted number is a new one, so it can't be changed.
                let is_library = self.is_library(id);
                match mode {
                    _ if argument.ty == Types::NOTHING && !is_library => self.error(error.fix(format!(
                        "write \"{}: {} or nothing\" in the first line of {}, if it may be missing.",
                        header.parameters[at].name,
                        self.types.name(ty),
                        header.name
                    ))),
                    Mode::Change => self.error(error),
                    _ => self.error_with_conversion(error, ty, &argument),
                }
            }
            if mode != Mode::Change {
                argument = self.fitted(argument, ty);
            }
            let value = argument;
            checked[at] = Some((Argument { mode, value }, ty));
        }
        let (typed, types): (Vec<Argument>, Vec<TypeId>) = checked.into_iter().flatten().unzip();
        let has_needs = self.check_needs(header, &known, span);
        let is_unknown =
            !header.any.is_empty() && types.iter().any(|ty| self.types.is_unknown(*ty));
        if !has_needs || is_unknown {
            // What is wrong is reported, and its lines would only repeat it.
            return self.unknown(span);
        }
        for argument in typed
            .iter()
            .filter(|argument| argument.mode == Mode::Change)
        {
            self.changed(&argument.value);
        }
        let instance = self.instance(id, types, Some(span));
        let result = self.instances[instance.0 as usize].result;
        let name = &header.shown();
        let ty = self.result_type(name, result, header.can_fail, handles, span);
        Expression {
            kind: ExpressionKind::Call(instance, typed),
            ty,
            span,
        }
    }

    fn is_library(&self, id: FunctionId) -> bool {
        let span = self.headers.defined(id).span;
        span.is_some_and(|span| self.sources.file(span.file).is_library)
    }

    pub(super) fn call_statement(&mut self, call: &'a ast::Expression) -> Option<StatementKind> {
        if let ast::ExpressionKind::Otherwise(otherwise) = &call.kind {
            return self.otherwise_statement(call.span, otherwise);
        }
        let handles = Handles {
            no_value: true,
            ..Handles::default()
        };
        let ast::ExpressionKind::Call {
            function,
            arguments,
        } = &call.kind
        else {
            let value = self.any_call(call, handles);
            let is_unused = !matches!(value.ty, Types::NOTHING | Types::UNKNOWN);
            // The error about the failure comes first.
            if is_unused && !self.can_fail(call) && !self.changes_something(call) {
                self.unused_result(value.span, false);
            }
            let is_call = matches!(value.kind, ExpressionKind::CallValue(..));
            return is_call.then_some(StatementKind::Call(value));
        };
        let id = match function {
            Function::Defined(id) => id,
            Function::RemoveValue => return self.remove_value(arguments),
            Function::Remove => {
                let value = self.remove(call.span, arguments);
                return Some(StatementKind::Call(value));
            }
            _ => return self.add(arguments),
        };
        let value = self.call(call.span, *id, arguments, handles);
        let ExpressionKind::Call(instance, _) = value.kind else {
            // Its mistakes are reported.
            return None;
        };
        let changes = self.changes_something(call);
        let state = &mut self.instances[instance.0 as usize];
        match state.result {
            Some(Types::NOTHING | Types::UNKNOWN) => {}
            // The error about the failure comes first.
            Some(_) if self.headers.defined(*id).can_fail => {}
            Some(_) if changes => {}
            Some(_) => self.unused_result(value.span, false),
            None => state.unused_results.push(call.span),
        }
        Some(StatementKind::Call(value))
    }

    /// `changes` says whether the call also changes something.
    pub(super) fn unused_result(&mut self, span: Span, changes: bool) {
        let error = parser::does_nothing(span, self.frame.function.is_some());
        self.error(match changes {
            // Then it can't just go.
            true => error.fix("store it in a name."),
            false => error,
        });
    }

    /// The function checked for these argument types, checking it now if this
    /// is the first call with them.
    pub(super) fn instance(
        &mut self,
        id: FunctionId,
        types: Vec<TypeId>,
        call: Option<Span>,
    ) -> Instance {
        let key = (id, types);
        if let Some(known) = self.known_instances.get(&key) {
            return *known;
        }
        let types = key.1.clone();
        let instance = Instance(self.instances.len() as u32);
        self.known_instances.insert(key, instance);
        self.checked.insert(id);
        let header = self.headers.defined(id);
        let mut type_names = any::TypeNames::new();
        for (parameter, ty) in header.parameters.iter().zip(&types) {
            if let Some(written) = &parameter.written_type
                && !header.any.is_empty()
            {
                self.fits_any(written, *ty, &header.any, &mut type_names);
            }
        }
        let written_result = match &header.written_result {
            Some(written) if !header.any.is_empty() => {
                let result = self.known_type(written, &header.any, &type_names);
                Some(result.unwrap_or(Types::UNKNOWN))
            }
            _ => self.signatures[id.0 as usize].result,
        };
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
            type_names,
            ..Frame::default()
        };
        let outer = std::mem::replace(&mut self.frame, frame);
        let mut parameters = Vec::new();
        for (parameter, ty) in header.parameters.iter().zip(types) {
            let span = parameter.span.expect("it is written in a header");
            self.check_not_constant(&parameter.name, span);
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
        if let Some(foreign) = &header.foreign {
            let state = &mut self.instances[instance.0 as usize];
            let result = *state.result.get_or_insert(Types::NOTHING);
            let block = Block {
                id: self.block_id(),
                statements: Vec::new(),
            };
            let frame = std::mem::replace(&mut self.frame, outer);
            self.instances[instance.0 as usize].body = Some(Body {
                name: Some(name),
                name_text: header.name.clone(),
                parameters,
                types_written: true,
                result,
                can_fail: false,
                locals: frame.locals,
                block,
                foreign: Some(Foreign::Any(foreign.clone())),
                any: Vec::new(),
                constants: Vec::new(),
            });
            return instance;
        }
        let written = self.bodies[&id];
        let (block, foreign) = match &written.statements[..] {
            [
                ast::Statement {
                    kind: ast::StatementKind::Foreign(function),
                    ..
                },
            ] => {
                let id = self.block_id();
                let statements = Vec::new();
                (
                    Block { id, statements },
                    Some(Foreign::Library(function.clone())),
                )
            }
            _ => {
                let errors = self.errors.len();
                let (block, inside) = self.block(name, written, Vec::new());
                if self.errors.len() == errors {
                    self.check_seems_to_change(header, written, parameters.len());
                }
                if !inside.leaves {
                    self.check_end(header, instance, name);
                }
                (block, None)
            }
        };
        let state = &mut self.instances[instance.0 as usize];
        let result = *state.result.get_or_insert(Types::NOTHING);
        if !matches!(result, Types::NOTHING | Types::UNKNOWN) {
            for span in std::mem::take(&mut state.unused_results) {
                self.unused_result(span, header.changes_something());
            }
        }
        let frame = std::mem::replace(&mut self.frame, outer);
        self.instances[instance.0 as usize].body = Some(Body {
            name: Some(name),
            name_text: header.name.clone(),
            parameters,
            types_written: header.has_one_form(),
            result,
            can_fail: header.can_fail,
            locals: frame.locals,
            block,
            foreign,
            any: (header.any.iter())
                .map(|name| {
                    let compares = header.compares.iter().any(|other| other.text == name.text);
                    let ty = frame.type_names.get(&name.text);
                    (ty.copied().unwrap_or(Types::UNKNOWN), compares)
                })
                .collect(),
            constants: frame.constants.into_iter().collect(),
        });
        instance
    }

    /// `total = 5` in a function looks like it changes a total outside.
    /// What is stored into a parameter does go outside, if it is `changing`.
    fn check_seems_to_change(&mut self, header: &Header, body: &ast::Block, parameters: usize) {
        if header.span.is_none_or(|span| span.file != self.file) {
            return;
        }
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
            .fix(match self.types.inside(result) {
                Some(_) => "add \"return nothing\" as its last line.",
                None => "add a \"return\" as its last line.",
            }),
        );
    }

    pub(super) fn return_statement(
        &mut self,
        span: Span,
        value: Option<&'a ast::Expression>,
    ) -> StatementKind {
        let function = self.frame.function.as_ref().expect("the parser checked");
        let header = function.header;
        let at = function.instance.0 as usize;
        let known = self.instances[at].result;
        let value = value.map(|value| match known {
            Some(known) => self.next_to(value, known),
            None => self.expression(value),
        });
        let (mut ty, place) = match &value {
            Some(value) => (value.ty, value.span),
            None => (Types::NOTHING, span),
        };
        let states_result = header.written_result.is_some() || header.can_fail;
        let may_be_missing =
            value.is_some() && ty == Types::NOTHING || self.types.inside(ty).is_some();
        if !states_result && may_be_missing {
            self.unstated_nothing(header, known, ty, place);
            ty = Types::UNKNOWN;
        }
        // Working out the value can settle the type, through recursion.
        let expected = *self.instances[at].result.get_or_insert(ty);
        let returned = *self.instances[at].returned.get_or_insert(place);
        let public_needs_type =
            header.is_public && !states_result && !matches!(ty, Types::NOTHING | Types::UNKNOWN);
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
        } else if self.returns_wrong(expected, ty, value.is_some())
            && !value
                .as_ref()
                .is_some_and(|value| self.only_unchecked(expected, value))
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
        let value = value.map(|value| self.fitted(value, expected));
        StatementKind::Return(self.leave(), value)
    }

    /// Whether a `return` doesn't go with what the function returns. `return
    /// nothing` and `return` alone have the same type.
    fn returns_wrong(&self, expected: TypeId, ty: TypeId, has_value: bool) -> bool {
        match (expected, ty) {
            (Types::UNKNOWN, _) => false,
            (Types::NOTHING, Types::NOTHING) => has_value,
            (Types::NOTHING, _) => true,
            (_, Types::NOTHING) => !has_value || self.types.inside(expected).is_none(),
            _ => !self.types.accepts(expected, ty),
        }
    }

    /// The error for a function that can return `nothing`, when its first line
    /// doesn't say so.
    fn unstated_nothing(
        &mut self,
        header: &Header,
        known: Option<TypeId>,
        ty: TypeId,
        place: Span,
    ) {
        let error = Diagnostic::new(
            Code::E0252,
            place,
            format!(
                "{} can return nothing here, and its first line doesn't say so.",
                header.name
            ),
        );
        let example = match (self.types.inside(ty), known) {
            (Some(inner), _) => Some(inner),
            (None, Some(known)) if !matches!(known, Types::NOTHING | Types::UNKNOWN) => Some(known),
            _ => None,
        };
        self.error(match example {
            Some(inner) => error.fix(format!(
                "write \"returns {} or nothing\" at its end.",
                self.types.name(inner)
            )),
            None => error.fix(
                "write what it returns at its end, such as \"returns Int or nothing\". If it never returns a value, write \"return\" alone here.",
            ),
        });
    }

    fn wrong_return(
        &self,
        header: &Header,
        expected: TypeId,
        ty: TypeId,
        returned: Span,
        place: Span,
    ) -> Diagnostic {
        let promise = match header.written_result.is_some() || header.can_fail {
            true => format!("should return {}", self.types.described(expected)),
            false => format!(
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
        let is_decimal = self.types.is_whole(expected) && self.types.is_decimal(ty);
        match (expected, ty) {
            (Types::NOTHING, Types::NOTHING) => {
                let message = format!("{} never returns a value.", header.name);
                Diagnostic::new(Code::E0226, place, message).fix("write \"return\" alone.")
            }
            (Types::NOTHING, _) if header.can_fail => error.fix(format!(
                "write \"returns {} or fails\" at the end of its first line.",
                self.types.name(ty)
            )),
            (_, Types::NOTHING) if self.types.inside(expected).is_some() => {
                error.fix("write \"return nothing\".")
            }
            (_, Types::NOTHING) if header.can_fail => {
                error.fix("return a value, or write \"fail\" and a reason.")
            }
            (_, Types::NOTHING) if header.written_result.is_some() => error.fix(format!(
                "return a value, or write \"returns {} or nothing\" at the end of its first line.",
                self.types.name(expected)
            )),
            _ if is_decimal => error.fix(format!(
                "write \"returns {}\" at the end of its first line.",
                self.types.name(ty)
            )),
            _ => error.fix("return the same kind of value every time."),
        }
    }
}

/// "List of anything" for `List of any Item`, where the name of the type says
/// nothing.
fn with_anything(written: &str) -> String {
    let mut words = written.split(' ');
    let mut new = Vec::new();
    while let Some(word) = words.next() {
        if word == "any" {
            words.next();
            new.push("anything");
        } else {
            new.push(word);
        }
    }
    new.join(" ")
}
