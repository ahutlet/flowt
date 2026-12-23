//! Checks types and the things a program defines.

use super::*;
use crate::ast::{TypeName, TypeNameKind};
use crate::library::Part;
use crate::types::{Field, Shape, Type};

/// The most bytes a thing can hold directly, counting 8 for a number and 24
/// for a list or text. Values this size sit on the stack.
const LARGEST_THING: u64 = 16 << 10;

/// How far looking inside a thing has come.
#[derive(Clone, Copy, PartialEq)]
enum Look {
    New,
    Open,
    Done { size: u64 },
}

impl<'a> Checker<'a> {
    pub(super) fn read_things(&mut self) {
        let things = &self.headers.things;
        let ids: Vec<TypeId> = things
            .iter()
            .map(|thing| {
                if thing.shapes.is_empty() {
                    return self.types.add_thing(&thing.name.text);
                }
                let shapes = thing.shapes.iter().map(|shape| Shape {
                    name: shape.name.text.clone(),
                    fields: shape.fields.start as u32..shape.fields.end as u32,
                });
                self.types.add_choice(&thing.name.text, shapes.collect())
            })
            .collect();
        let mut fields: Vec<Vec<TypeId>> = things
            .iter()
            .map(|thing| {
                let written = thing.fields.iter();
                written.map(|(_, ty)| self.written_type(ty)).collect()
            })
            .collect();

        let numbers: HashMap<TypeId, usize> = ids.iter().copied().zip(0..).collect();
        let mut looks = vec![Look::New; things.len()];
        for start in 0..things.len() {
            if looks[start] != Look::New {
                continue;
            }
            // Finish the things inside a thing before the thing itself. Each
            // entry is a thing and the field to look at next.
            looks[start] = Look::Open;
            let mut path = vec![(start, 0)];
            while let Some((thing, field)) = path.last_mut() {
                let (at, next) = (*thing, *field);
                *field += 1;
                let Some(&ty) = fields[at].get(next) else {
                    path.pop();
                    let size = self.finish_thing(at, ids[at], &fields[at], &looks, &numbers);
                    looks[at] = Look::Done { size };
                    continue;
                };
                let Some(&inner) = numbers.get(&self.types.present(ty)) else {
                    continue;
                };
                match looks[inner] {
                    Look::New => {
                        looks[inner] = Look::Open;
                        path.push((inner, 0));
                    }
                    Look::Open => {
                        let inside: Vec<usize> = path.iter().map(|(thing, _)| *thing).collect();
                        self.contains_itself(&inside, inner, next);
                        fields[at][next] = Types::UNKNOWN;
                    }
                    Look::Done { .. } => {}
                }
            }
        }
    }

    /// Gives a thing its fields, and returns its size.
    fn finish_thing(
        &mut self,
        at: usize,
        id: TypeId,
        fields: &[TypeId],
        looks: &[Look],
        numbers: &HashMap<TypeId, usize>,
    ) -> u64 {
        let thing = &self.headers.things[at];
        let sizes: Vec<u64> = fields
            .iter()
            .map(|ty| {
                let present = self.types.present(*ty);
                let size = match self.types.get(present) {
                    Type::List(_) | Type::Text => 24,
                    Type::Thing | Type::Choice => match looks[numbers[&present]] {
                        Look::Done { size } => size,
                        _ => 0,
                    },
                    _ => 8,
                };
                size + if present == *ty { 0 } else { 8 }
            })
            .collect();
        // The shapes of a choice take the same place.
        let size = match &thing.shapes[..] {
            [] => sizes.iter().sum(),
            shapes => {
                let sizes = shapes
                    .iter()
                    .map(|shape| sizes[shape.fields.clone()].iter().sum::<u64>());
                8 + sizes.max().unwrap_or(0)
            }
        };
        let names = thing.fields.iter().map(|(name, _)| name.text.clone());
        let fields = names
            .zip(fields)
            .map(|(name, ty)| Field { name, ty: *ty })
            .collect();
        self.types.set_fields(id, fields);
        if size <= LARGEST_THING {
            return size;
        }
        let error = Diagnostic::new(
            Code::E0245,
            thing.name.span,
            format!(
                "{} holds {} KB directly, and a thing can hold up to {} KB.",
                thing.name.text,
                size.div_ceil(1024),
                LARGEST_THING >> 10
            ),
        );
        self.error(error.fix("put some of it in a list, which doesn't count towards this."));
        // Things that contain this one don't need the same error.
        0
    }

    /// `path` leads to the thing whose `field` is `inner` again.
    fn contains_itself(&mut self, path: &[usize], inner: usize, field: usize) {
        let things = &self.headers.things;
        let start = path.iter().position(|thing| *thing == inner);
        let between: Vec<&str> = path[start.expect("it is open") + 1..]
            .iter()
            .map(|thing| things[*thing].name.text.as_str())
            .collect();
        let outer = &things[*path.last().expect("it has a field")];
        let (field_name, written) = &outer.fields[field];
        let name = &things[inner].name.text;
        let through = match between.is_empty() {
            true => String::new(),
            false => format!(" through {}", between.join(" and ")),
        };
        let message = match written.kind {
            TypeNameKind::Maybe(_) => format!(
                "This puts {name} inside itself{through}. A field is part of its thing, even when it may be missing, so that would never end."
            ),
            _ => format!("This puts {name} inside itself{through}, which would never end."),
        };
        let error = Diagnostic::new(Code::E0240, written.span, message);
        self.error(error.fix(format!(
            "use a list, which can be empty: \"{}: List of {name}\".",
            field_name.text
        )));
    }

    pub(super) fn written_type(&mut self, written: &TypeName) -> TypeId {
        match &written.kind {
            TypeNameKind::Named(name) => self.find_type(name, written.span),
            TypeNameKind::List(item) => {
                let item = self.written_type(item);
                self.types.list_of(item)
            }
            TypeNameKind::Maybe(inner) => {
                let inner = self.written_type(inner);
                self.types.maybe_of(inner)
            }
        }
    }

    /// The type called `name`. Reports an error if there is none.
    pub(super) fn find_type(&mut self, name: &str, span: Span) -> TypeId {
        if let Some(ty) = self.types.find(name) {
            return ty;
        }
        let meant = match name.to_lowercase().as_str() {
            "integer" | "long" | "number" | "int64" => Some("Int"),
            "double" | "real" | "decimal" | "float64" => Some("Float"),
            "boolean" => Some("Bool"),
            "string" | "str" | "char" => Some("Text"),
            "array" | "vector" | "vec" => Some("a type such as List of Int"),
            _ => similar(name, self.types.names()),
        };
        if let Some(choice) = self.headers.choice_with(name) {
            let choice = &choice.name.text;
            let message = format!("{name} is a shape of {choice}, and not a type by itself.");
            self.error(Diagnostic::new(Code::E0214, span, message).fix(format!("write {choice}.")));
            return Types::UNKNOWN;
        }
        let fix = match meant {
            _ if Part::with(name).is_some() => {
                Part::with(name).expect("just checked").missing_use(name)
            }
            Some(meant) => format!("write {meant}."),
            None => format!(
                "use a type such as Int, Float, Bool or Text, or define this one with \"thing {name}\"."
            ),
        };
        let error = Diagnostic::new(
            Code::E0214,
            span,
            format!("There is no type called {name}."),
        );
        self.error(error.fix(fix));
        Types::UNKNOWN
    }
}
