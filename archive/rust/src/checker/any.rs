//! Works out what the types are that can be anything (SPEC.md section 20).

use super::*;
use crate::ast::{FunctionTypeName, Name, TypeName, TypeNameKind};

/// What the names after `any` stand for.
pub(super) type TypeNames = HashMap<String, TypeId>;

impl<'a> Checker<'a> {
    /// A written type, if it is known what every name in it stands for.
    pub(super) fn known_type(
        &mut self,
        written: &TypeName,
        any: &[Name],
        known: &TypeNames,
    ) -> Option<TypeId> {
        let is_open =
            |name: &str| any.iter().any(|any| any.text == name) && !known.contains_key(name);
        if mentions(written, &is_open) {
            return None;
        }
        let outer = std::mem::replace(&mut self.frame.type_names, known.clone());
        let ty = self.written_type(written);
        self.frame.type_names = outer;
        Some(ty)
    }

    /// Whether a value of this type fits a written type. Learns what the names
    /// in it stand for.
    pub(super) fn fits_any(
        &mut self,
        written: &TypeName,
        ty: TypeId,
        any: &[Name],
        known: &mut TypeNames,
    ) -> bool {
        if self.types.is_unknown(ty) && self.types.get(ty) == Type::Unknown {
            return true;
        }
        match &written.kind {
            TypeNameKind::Any(name) | TypeNameKind::Named(name)
                if any.iter().any(|any| any.text == *name) =>
            {
                if ty == Types::NOTHING {
                    return false;
                }
                let first = *known.entry(name.clone()).or_insert(ty);
                self.types.same(first, ty)
            }
            TypeNameKind::Any(_) | TypeNameKind::Named(_) => {
                let holds = self.written_type(written);
                self.types.accepts(holds, ty)
            }
            TypeNameKind::Function(function) => {
                self.fits_function((written, function), ty, any, known)
            }
            TypeNameKind::List(item) => match self.types.item(ty) {
                Some(inner) => self.fits_any(item, inner, any, known),
                None => false,
            },
            TypeNameKind::Maybe(inner) => {
                if ty == Types::NOTHING {
                    return true;
                }
                let present = self.types.present(ty);
                self.fits_any(inner, present, any, known)
            }
            TypeNameKind::Made(name, parts) if matches!(&name[..], "Map" | "Set") => {
                let types = match self.types.get(ty) {
                    Type::Map(key, value) if name == "Map" => vec![key, value],
                    Type::Set(item) if name == "Set" => vec![item],
                    _ => return false,
                };
                parts.len() == types.len()
                    && (parts.iter().zip(types))
                        .all(|((_, part), ty)| self.fits_any(part, ty, any, known))
            }
            TypeNameKind::Made(name, parts) => {
                let Some((thing, types)) = self.types.made_from(ty).cloned() else {
                    return false;
                };
                let is_same = self.headers.thing_number(name, written.span.file) == Some(thing);
                is_same
                    && parts.len() == types.len()
                    && (parts.iter().zip(types))
                        .all(|((_, part), ty)| self.fits_any(part, ty, any, known))
            }
        }
    }

    /// The same for the type of a function. Its types have to be exactly the
    /// same, because its caller only knows the written ones.
    fn fits_function(
        &mut self,
        (written, function): (&TypeName, &FunctionTypeName),
        ty: TypeId,
        any: &[Name],
        known: &mut TypeNames,
    ) -> bool {
        let Some(signature) = self.types.function(ty).cloned() else {
            return false;
        };
        let returns = (signature.result != Types::NOTHING).then_some(signature.result);
        if function.can_fail != signature.can_fail
            || function.parameters.len() != signature.parameters.len()
            || function.result.is_some() != returns.is_some()
        {
            return false;
        }
        let parameters = function.parameters.iter().zip(&signature.parameters);
        let mut parts: Vec<(&TypeName, TypeId)> = Vec::new();
        for ((_, mode, part), (other, ty)) in parameters {
            if mode != other {
                return false;
            }
            parts.push((part, *ty));
        }
        parts.extend(function.result.as_ref().zip(returns));
        (parts.iter()).all(|(part, ty)| self.fits_any(part, *ty, any, known))
            && (self.known_type(written, any, known)).is_some_and(|all| self.types.same(all, ty))
    }

    /// Which types a thing for any type is for, where one is made. That comes
    /// from where it goes, or from its fields.
    pub(super) fn types_for(
        &mut self,
        at: usize,
        fields: std::ops::Range<usize>,
        name: &Name,
        written: &'a [(Name, ast::Expression)],
        wanted: Option<TypeId>,
    ) -> TypeId {
        if let Some(wanted) = wanted
            && let Some((thing, _)) = self.types.made_from(wanted)
            && *thing == at
        {
            return wanted;
        }
        let thing = &self.headers.things[at];
        let any: Vec<Name> = (thing.any.iter())
            .map(|(_, Name { text, span })| Name {
                text: text.clone(),
                span: *span,
            })
            .collect();
        let mut known = TypeNames::new();
        // What is only written, such as a number, adapts to the others.
        for adapts in [false, true] {
            for (field, value) in written {
                if self.natural(value).is_some() != adapts {
                    continue;
                }
                let holds = thing.fields[fields.clone()].iter();
                let mut same = holds.filter(|other| other.name.text == field.text);
                let Some(holds) = same.next().map(|field| &field.written_type) else {
                    continue;
                };
                if self.known_type(holds, &any, &known).is_some() {
                    continue;
                }
                // Its mistakes are found when it is checked with its type.
                let errors = self.errors.len();
                let value = self.expression(value);
                self.errors.truncate(errors);
                self.fits_any(holds, value.ty, &any, &mut known);
            }
        }
        let types: Option<Vec<TypeId>> = (any.iter())
            .map(|name| known.get(&name.text).copied())
            .collect();
        if let Some(types) = types {
            return self.make(at, types, name.span);
        }
        let missing = any.iter().find(|name| !known.contains_key(&name.text));
        let missing = missing.map_or("", |name| &name.text);
        let base = &thing.name.text;
        let form = (thing.any.iter()).map(|(word, _)| format!(" {} Int", word.text()));
        let form = form.collect::<String>();
        let error = Diagnostic::new(
            Code::E0265,
            name.span,
            format!("Nothing here says what {missing} is in this {base}."),
        );
        self.error(error.fix(format!(
            "write its type where it is stored, like \"name: {base}{form} = ...\", with the right type in place of Int."
        )));
        Types::UNKNOWN
    }

    /// Whether a function can work with these types. Reports it if not.
    pub(super) fn check_needs(&mut self, header: &Header, known: &TypeNames, span: Span) -> bool {
        let mut has_all = true;
        for name in &header.compares {
            let Some(ty) = known.get(&name.text) else {
                continue;
            };
            if self.types.has_order(*ty) || *ty == Types::UNKNOWN {
                continue;
            }
            let error = Diagnostic::new(
                Code::E0266,
                span,
                format!(
                    "{} has to compare values with <, and {} has no order.",
                    header.name,
                    self.types.with_article(*ty)
                ),
            );
            has_all = false;
            let error = match self.types.get(*ty) {
                Type::Any { .. } => error.fix(format!(
                    "write \"needs {} to compare\" at the end of the first line of this function.",
                    self.types.name(*ty)
                )),
                _ => error.fix("use it with numbers or text."),
            };
            self.error(error);
        }
        has_all
    }
}

/// Whether a written type has a name in it for which this is true.
fn mentions(written: &TypeName, is_one: &impl Fn(&str) -> bool) -> bool {
    match &written.kind {
        TypeNameKind::Named(name) | TypeNameKind::Any(name) => is_one(name),
        TypeNameKind::List(inner) | TypeNameKind::Maybe(inner) => mentions(inner, is_one),
        TypeNameKind::Made(_, parts) => parts.iter().any(|(_, part)| mentions(part, is_one)),
        TypeNameKind::Function(function) => {
            let parameters = function.parameters.iter().map(|(_, _, part)| part);
            let mut parts = parameters.chain(&function.result);
            parts.any(|part| mentions(part, is_one))
        }
    }
}
