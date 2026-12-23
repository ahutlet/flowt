//! Checks the types of functions in C (SPEC.md section 23).

use super::*;
use crate::ast::TypeName;

/// What C sees of a value. Two descriptions of a function have to agree on it.
#[derive(Clone, PartialEq, Eq)]
pub(super) enum InC {
    Nothing,
    Value(TypeId),
    Pointer,
}

impl<'a> Checker<'a> {
    pub(super) fn check_types_for_c(&mut self, header: &'a Header, id: u32) {
        let mut seen = Vec::new();
        for (at, parameter) in header.parameters.iter().enumerate() {
            let Some(ty) = self.signatures[id as usize].parameters[at] else {
                continue;
            };
            let written = parameter.written_type.as_ref();
            let written = written.expect("the header pass made sure");
            match self.parameter_in_c(ty, parameter.mode) {
                Some(in_c) => seen.push(in_c),
                None => return self.not_for_c(written, ty, false),
            }
        }
        let result = self.signatures[id as usize].result;
        let result = result.unwrap_or(Types::NOTHING);
        match self.result_in_c(result) {
            Some(in_c) => seen.push(in_c),
            None => {
                let written = header.written_result.as_ref();
                return self.not_for_c(written.expect("it returns something"), result, true);
            }
        }
        let symbol = header.foreign.clone().expect("it is one");
        let span = header.span.expect("it is written here");
        let entry = self.in_c.entry(symbol).or_insert((span, seen.clone()));
        let (first, is_same) = (entry.0, entry.1 == seen);
        if !is_same {
            let place = self.place_from(first, span);
            let message = format!(
                "This is the same function in C as on {place}, and the types there are different."
            );
            self.error(Diagnostic::new(Code::E0272, span, message).fix("describe it once."));
        }
    }

    fn not_for_c(&mut self, written: &TypeName, ty: TypeId, is_result: bool) {
        if self.types.is_unknown(ty) {
            return;
        }
        let described = self.types.with_article(ty);
        let error = match is_result {
            true => Diagnostic::new(
                Code::E0271,
                written.span,
                format!("A function in C can't return {described}."),
            )
            .fix("use a number, a Bool, a Text or a Handle. The last two can also be \"or nothing\"."),
            false => Diagnostic::new(
                Code::E0271,
                written.span,
                format!("A function in C can't get {described} like this."),
            )
            .fix("use a number, a Bool, a Text, a Handle, a thing or a list of numbers, or a function that works with these. A Text and a Handle can also be \"or nothing\"."),
        };
        self.error(error);
    }

    /// The public functions of the program that C can call too.
    pub(super) fn exports(&mut self) -> Vec<Instance> {
        let ids = (0..self.headers.count_defined()).map(FunctionId);
        let mut exports = Vec::new();
        for id in ids {
            let header = self.headers.defined(id);
            let is_here = header.span.is_some_and(|span| span.file == self.file);
            let is_simple = header.has_one_form() && !header.can_fail && header.foreign.is_none();
            if !header.is_public || !is_here || !is_simple {
                continue;
            }
            let signature = &self.signatures[id.0 as usize];
            let types: Vec<TypeId> = signature.parameters.iter().flatten().copied().collect();
            let result = signature.result.unwrap_or(Types::NOTHING);
            let returns =
                result == Types::NOTHING || result == Types::TEXT || self.is_value_in_c(result);
            let modes = header.parameters.iter().map(|parameter| parameter.mode);
            let takes = types.iter().zip(modes).all(|(ty, mode)| match mode {
                Mode::Take => false,
                Mode::Look if *ty == Types::TEXT => true,
                Mode::Look | Mode::Change => self.is_laid_out_in_c(*ty),
            });
            if returns && takes {
                exports.push(self.instance(id, types, None));
            }
        }
        exports
    }

    fn parameter_in_c(&self, ty: TypeId, mode: Mode) -> Option<InC> {
        let is_changing = mode == Mode::Change;
        match self.types.get(ty) {
            _ if self.is_value_in_c(ty) => Some(match is_changing || ty == Types::HANDLE {
                true => InC::Pointer,
                false => InC::Value(ty),
            }),
            Type::Text if !is_changing => Some(InC::Pointer),
            Type::Maybe(Types::HANDLE | Types::TEXT) if !is_changing => Some(InC::Pointer),
            Type::Thing => self.is_laid_out_in_c(ty).then_some(InC::Pointer),
            Type::List(item) => self.is_laid_out_in_c(item).then_some(InC::Pointer),
            Type::Function if !is_changing => {
                let signature = self.types.function(ty).expect("it is a function");
                let fits = !signature.can_fail
                    && (signature.result == Types::NOTHING || self.is_value_in_c(signature.result))
                    && (signature.parameters.iter())
                        .all(|(mode, ty)| *mode != Mode::Take && self.is_laid_out_in_c(*ty));
                fits.then_some(InC::Pointer)
            }
            _ => None,
        }
    }

    fn result_in_c(&self, ty: TypeId) -> Option<InC> {
        match self.types.get(self.types.present(ty)) {
            Type::Nothing => Some(InC::Nothing),
            Type::Text => Some(InC::Pointer),
            Type::Handle => Some(InC::Pointer),
            _ => self.is_value_in_c(ty).then_some(InC::Value(ty)),
        }
    }

    /// Numbers, a `Bool` and a handle, which C passes the same way.
    fn is_value_in_c(&self, ty: TypeId) -> bool {
        self.types.is_number(ty) || matches!(self.types.get(ty), Type::Bool | Type::Handle)
    }

    /// Whether C finds the same parts in the same places.
    fn is_laid_out_in_c(&self, ty: TypeId) -> bool {
        let is_thing = self.types.get(ty) == Type::Thing;
        let mut fields = self.types.fields(ty).iter();
        self.is_value_in_c(ty) || (is_thing && fields.all(|field| self.is_laid_out_in_c(field.ty)))
    }
}
