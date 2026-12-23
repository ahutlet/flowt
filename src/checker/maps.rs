//! Checks maps and sets (SPEC.md section 20).

use super::*;

impl<'a> Checker<'a> {
    /// `Map of Text to Int`
    pub(super) fn map_type(&mut self, types: &[TypeId], span: Span) -> TypeId {
        let [key, value] = types else {
            let error = Diagnostic::new(
                Code::E0265,
                span,
                "Map is written \"Map of _ to _\", with the type of its keys and the type of its values.",
            );
            self.error(error);
            return Types::UNKNOWN;
        };
        if self.types.inside(*value).is_some() {
            let error = Diagnostic::new(
                Code::E0267,
                span,
                "The values of a map may always be missing, so they need no \"or nothing\".",
            );
            self.error(error.fix("leave it out."));
        }
        self.check_key(*key, span);
        self.types.map_of(*key, *value)
    }

    /// `Set of Text`
    pub(super) fn set_type(&mut self, types: &[TypeId], span: Span) -> TypeId {
        let [item] = types else {
            let message = "Set is written \"Set of _\", with the type of what is in it.";
            self.error(Diagnostic::new(Code::E0265, span, message));
            return Types::UNKNOWN;
        };
        self.check_key(*item, span);
        self.types.set_of(*item)
    }

    fn check_key(&mut self, key: TypeId, span: Span) {
        if self.types.can_be_key(key) {
            return;
        }
        let error = Diagnostic::new(
            Code::E0267,
            span,
            format!(
                "{} can't be a key or be in a set, because it is a map or a set, or has one inside.",
                self.types.with_article(key)
            ),
        );
        self.error(values::capitalized(error));
    }

    /// `["eggs": 3, "hay": 7]`
    pub(super) fn map(
        &mut self,
        span: Span,
        keys: &'a [ast::Expression],
        values: &'a [ast::Expression],
        wanted: Option<TypeId>,
    ) -> Expression {
        let wanted = wanted.map(|wanted| self.types.get(wanted));
        let (key, value) = match wanted {
            Some(Type::Map(key, value)) => (Some(key), Some(value)),
            _ => (None, None),
        };
        let (keys, key) = self.alike(span, keys, key, ("keys of a map", "Here each is"));
        let (values, value) = self.alike(span, values, value, ("values of a map", "Here each is"));
        self.check_key(key, span);
        let entries = keys.into_iter().zip(values).collect();
        Expression {
            kind: ExpressionKind::Map(entries),
            ty: self.types.map_of(key, value),
            span,
        }
    }

    /// `prices["eggs"]`, which may be missing.
    pub(super) fn entry(
        &mut self,
        span: Span,
        map: Expression,
        key: &'a ast::Expression,
    ) -> Expression {
        let Type::Map(holds, value) = self.types.get(map.ty) else {
            unreachable!("the caller looked");
        };
        let key = self.key_for(&map, holds, key);
        if key.ty == Types::UNKNOWN {
            return self.unknown(span);
        }
        let ty = self.types.maybe_of(value);
        self.narrowed(Expression {
            kind: ExpressionKind::Entry(Box::new(map), Box::new(key)),
            ty,
            span,
        })
    }

    /// A key, as the type of the keys that `within` has.
    fn key_for(
        &mut self,
        within: &Expression,
        holds: TypeId,
        key: &'a ast::Expression,
    ) -> Expression {
        let key = self.next_to(key, holds);
        if !self.types.accepts(holds, key.ty) && !self.only_unchecked(holds, &key) {
            let source = self.sources.text(within.span);
            let what = match self.types.get(within.ty) {
                Type::Set(_) => format!("{source} holds"),
                _ => format!("Each key of {source} is"),
            };
            let error = Diagnostic::new(
                Code::E0267,
                key.span,
                format!(
                    "{what} {}, but this is {}.",
                    self.types.described(holds),
                    self.types.described(key.ty)
                ),
            );
            self.error_with_conversion(error, holds, &key);
            return self.unknown(key.span);
        }
        self.fitted(key, holds)
    }

    /// `prices["eggs"] = 0.5`, or `= nothing` to take it out.
    pub(super) fn store_entry(
        &mut self,
        source: &str,
        place: Expression,
        value: &'a ast::Expression,
    ) -> StatementKind {
        let value = self.next_to(value, place.ty);
        self.check_field(source, place.ty, &value);
        let value = self.fitted(value, place.ty);
        let ExpressionKind::Entry(map, _) = &place.kind else {
            unreachable!("the caller looked");
        };
        self.still_there(map);
        self.stored(&place, &value);
        let ExpressionKind::Entry(map, key) = place.kind else {
            unreachable!("the caller looked");
        };
        StatementKind::StoreEntry {
            map: *map,
            key: *key,
            value,
        }
    }

    /// `remove "hen" from changing seen`
    pub(super) fn remove_value(
        &mut self,
        arguments: &'a [ast::Expression],
    ) -> Option<StatementKind> {
        let Some(set) = self.place(&arguments[1]) else {
            self.expression(&arguments[0]);
            return None;
        };
        let set = self.present(set);
        let Type::Set(item) = self.types.get(set.ty) else {
            self.expression(&arguments[0]);
            if set.ty != Types::UNKNOWN {
                let source = self.sources.text(set.span);
                let key = self.sources.text(arguments[0].span);
                let error = Diagnostic::new(
                    Code::E0223,
                    set.span,
                    format!(
                        "\"remove _ from\" takes a value out of a set, but this is {}.",
                        self.types.described(set.ty)
                    ),
                );
                self.error(match self.types.get(set.ty) {
                    Type::Map(..) => error.fix(format!("write \"{source}[{key}] = nothing\".")),
                    Type::List(_) => error.fix(format!(
                        "say which position it is at: \"remove at 0 from changing {source}\"."
                    )),
                    _ => error,
                });
            }
            return None;
        };
        let value = self.key_for(&set, item, &arguments[0]);
        Some(StatementKind::RemoveValue { set, value })
    }

    /// Whether a function can change this place. A value in a map may not be
    /// there, and then there is no place for a new one.
    pub(super) fn check_can_change(&mut self, place: &Expression) {
        if !matches!(place.kind, ExpressionKind::Entry(..)) {
            return;
        }
        let source = self.sources.text(place.span);
        let error = Diagnostic::new(
            Code::E0267,
            place.span,
            format!(
                "{source} may not be in the map, so a function can't put something in its place."
            ),
        );
        self.error(error.fix(format!(
            "store it in a name, change that, and store it back in {source}."
        )));
    }
}
