//! The header file for C programs that use a library in Flowt (SPEC.md section
//! 23).

use std::fmt::Write;

use crate::ast::Mode;
use crate::types::{Type, TypeId, Types};

/// A public function that C can call.
pub struct Export {
    pub name: String,
    /// The comment above it.
    pub about: Vec<String>,
    pub parameters: Vec<(String, Mode, TypeId)>,
    pub result: TypeId,
}

/// `library` is the start of every name. The `others` are public functions that
/// C can't call.
pub fn write(library: &str, exports: &[Export], others: &[String], types: &Types) -> String {
    let guard = format!("{}_H", library.to_uppercase());
    let mut out = format!("{}\n\n", first_line(library));
    let _ = writeln!(out, "#ifndef {guard}\n#define {guard}\n");
    let _ = writeln!(out, "#include <stdbool.h>\n#include <stdint.h>\n");
    let _ = writeln!(out, "#ifdef __cplusplus\nextern \"C\" {{\n#endif\n");
    let mut written = Vec::new();
    for export in exports {
        for (_, _, ty) in &export.parameters {
            write_thing(library, *ty, types, &mut written, &mut out);
        }
    }
    for export in exports {
        if !export.about.is_empty() {
            let about = export.about.join("\n * ").replace("*/", "* /");
            let _ = writeln!(out, "/* {about} */");
        }
        if export.result == Types::TEXT {
            let _ = writeln!(out, "/* What it returns has to be given to free(). */");
        }
        let result = match export.result {
            Types::NOTHING => "void ".to_string(),
            Types::TEXT => "char *".into(),
            ty => spaced(type_name(library, ty, types)),
        };
        let parameters = export.parameters.iter().map(|(name, mode, ty)| {
            let name = name_in_c(name);
            let is_changing = *mode == Mode::Change;
            let named = type_name(library, *ty, types);
            match types.get(*ty) {
                Type::Text => format!("const char *{name}"),
                Type::Thing if !is_changing => format!("const {named} *{name}"),
                _ if is_changing => format!("{}*{name}", spaced(named)),
                _ => format!("{}{name}", spaced(named)),
            }
        });
        let parameters = match export.parameters.is_empty() {
            true => "void".to_string(),
            false => parameters.collect::<Vec<_>>().join(", "),
        };
        let _ = writeln!(out, "{result}{library}_{}({parameters});\n", export.name);
    }
    if !others.is_empty() {
        let names: Vec<String> = (others.iter())
            .map(|name| format!("{library}_{name}"))
            .collect();
        let _ = writeln!(
            out,
            "/* C has nothing like the types of these, so they aren't here: {}. */\n",
            names.join(", ")
        );
    }
    let _ = writeln!(out, "#ifdef __cplusplus\n}}\n#endif\n\n#endif");
    out
}

/// What every one of these files starts with, so that no other file is ever
/// replaced by one.
pub fn first_line(library: &str) -> String {
    format!("/* Made by \"flowt build --library {library}.flowt\". */")
}

/// Words that C or C++ keep for themselves, and Flowt doesn't.
const KEPT: &str = " alignas alignof asm auto bool case catch char class const constexpr default delete do double enum explicit export extern final float friend goto inline int long mutable namespace new noexcept operator override private protected register restrict short signed sizeof static struct switch template this throw typedef typename union unsigned using virtual void volatile ";

fn name_in_c(name: &str) -> String {
    match KEPT.contains(&format!(" {name} ")) {
        true => format!("{name}_"),
        false => name.to_string(),
    }
}

/// With a space after it, unless it ends with a star.
fn spaced(name: String) -> String {
    match name.ends_with('*') {
        true => name,
        false => name + " ",
    }
}

fn type_name(library: &str, ty: TypeId, types: &Types) -> String {
    match types.get(ty) {
        Type::Whole { bits, signed } => {
            format!("{}int{bits}_t", if signed { "" } else { "u" })
        }
        Type::Decimal { bits: 32 } => "float".into(),
        Type::Decimal { .. } => "double".into(),
        Type::Bool => "bool".into(),
        Type::Handle => "void *".into(),
        _ => format!("{library}_{}", types.name(ty)),
    }
}

/// Describes a thing, after the ones inside it.
fn write_thing(
    library: &str,
    ty: TypeId,
    types: &Types,
    written: &mut Vec<TypeId>,
    out: &mut String,
) {
    if types.get(ty) != Type::Thing || written.contains(&ty) {
        return;
    }
    written.push(ty);
    for field in types.fields(ty) {
        write_thing(library, field.ty, types, written, out);
    }
    let _ = writeln!(out, "typedef struct {{");
    for field in types.fields(ty) {
        let name = spaced(type_name(library, field.ty, types));
        let _ = writeln!(out, "    {name}{};", name_in_c(&field.name));
    }
    let _ = writeln!(out, "}} {library}_{};\n", types.name(ty));
}
