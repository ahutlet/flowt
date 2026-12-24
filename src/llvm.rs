//! Writes the optimizer IR as textual LLVM IR.
//!
//! This is the only stage that knows how values look on the machine. The
//! functions it calls are in `runtime/flowt.c`.

use std::cmp::Ordering;
use std::collections::BTreeSet;
use std::fmt::Write;
use std::ops::Range;

use crate::ast::{BuiltIn, Compare, Math, Mode};
use crate::diagnostic::{Code, Diagnostic, Format};
use crate::driver::Sanitizer;
use crate::ir::*;
use crate::small_loops;
use crate::source::Sources;
use crate::types::{Field, Type, TypeId, Types};

pub struct Options {
    /// How a program that stops writes its error.
    pub format: Format,
    /// Mark functions for AddressSanitizer.
    pub sanitize: Option<Sanitizer>,
    /// The name of the library, if this is one for C programs.
    pub library: Option<String>,
}

/// The runtime only uses a pointer until it returns, which is what `nocapture`
/// says.
const RUNTIME: &str = "\
%Text = type { ptr, i64, i64 }
%List = type { ptr, i64, i64 }
%Map = type { ptr, i64, i64, i64, ptr }
%MapKind = type { i64, i64, i64, i64, i64, ptr, ptr, ptr, ptr, ptr, ptr, ptr, ptr, ptr, i64 }
%FieldDescription = type { ptr, i64, i64, ptr }
%ShapeDescription = type { ptr, i64, i64, i64 }
%Description = type { i64, i64, i64, ptr, ptr, ptr, i64, ptr, i64, ptr, ptr }


declare void @flowt_stop(ptr nocapture, i64) cold noreturn nounwind
declare void @flowt_stop_item(ptr nocapture, i64, i64, i64, i64, i1 zeroext, i64) cold noreturn nounwind
declare void @flowt_stop_reason(ptr nocapture, i64, i64, ptr nocapture, i1 zeroext) cold noreturn nounwind
declare void @flowt_print_letters(ptr nocapture, i64) nounwind
declare void @flowt_print_text(ptr nocapture) nounwind
declare void @flowt_print_whole(i64, i1 zeroext) nounwind
declare void @flowt_print_decimal(double, i1 zeroext) nounwind
declare void @flowt_print_rounded(double, i1 zeroext, i64) nounwind
declare void @flowt_print_bool(i1 zeroext) nounwind
declare void @flowt_print_end() nounwind
declare void @flowt_text_start(ptr nocapture) nounwind
declare void @flowt_text_add_letters(ptr nocapture, ptr nocapture, i64) nounwind
declare void @flowt_text_add_text(ptr nocapture, ptr nocapture) nounwind
declare void @flowt_text_add_whole(ptr nocapture, i64, i1 zeroext) nounwind
declare void @flowt_text_add_decimal(ptr nocapture, double, i1 zeroext) nounwind
declare void @flowt_text_add_rounded(ptr nocapture, double, i1 zeroext, i64) nounwind
declare void @flowt_text_add_bool(ptr nocapture, i1 zeroext) nounwind
declare void @flowt_text_copy(ptr nocapture, ptr nocapture) nounwind
declare void @flowt_text_free(ptr nocapture) nounwind
declare i1 @flowt_text_equal(ptr nocapture, ptr nocapture) nounwind
declare void @flowt_text_show(ptr nocapture, ptr nocapture) nounwind
declare i64 @flowt_text_order(ptr nocapture, ptr nocapture) nounwind
declare i1 @flowt_text_has(ptr nocapture, ptr nocapture) nounwind
declare i1 @flowt_text_next(ptr nocapture, ptr nocapture, ptr nocapture) nounwind
declare noalias nonnull ptr @flowt_list_memory(i64, i64) nounwind
declare void @flowt_list_grow(ptr nocapture, i64) nounwind
declare void @flowt_list_copy(ptr nocapture, ptr nocapture, i64, ptr nocapture) nounwind
declare void @flowt_list_free(ptr nocapture, i64, ptr nocapture) nounwind
declare i1 @flowt_list_equal(ptr nocapture, ptr nocapture, i64, ptr nocapture) nounwind
declare void @flowt_list_show(ptr nocapture, ptr nocapture, i64, ptr nocapture) nounwind
declare i1 @flowt_list_has(ptr nocapture, ptr nocapture, i64, ptr nocapture) nounwind
declare void @flowt_apart_copy(ptr nocapture, ptr nocapture, i64, ptr nocapture) nounwind
declare void @flowt_apart_free(ptr nocapture, i64, ptr nocapture) nounwind
declare i1 @flowt_apart_equal(ptr nocapture, ptr nocapture, i64, ptr nocapture) nounwind
declare void @flowt_apart_show(ptr nocapture, ptr nocapture, i64, ptr nocapture) nounwind
declare i64 @flowt_apart_hash(ptr nocapture, i64, ptr nocapture) nounwind
declare nonnull ptr @flowt_map_find(ptr nocapture, ptr nocapture, ptr nocapture) nounwind
declare ptr @flowt_map_next(ptr nocapture, ptr nocapture, ptr nocapture) nounwind
declare i1 @flowt_map_has(ptr nocapture, ptr nocapture, ptr nocapture) nounwind
declare void @flowt_map_store(ptr nocapture, ptr nocapture, ptr nocapture, ptr nocapture) nounwind
declare void @flowt_set_add(ptr nocapture, ptr nocapture, ptr nocapture) nounwind
declare void @flowt_map_remove(ptr nocapture, ptr nocapture, ptr nocapture) nounwind
declare void @flowt_map_copy(ptr nocapture, ptr nocapture, ptr nocapture) nounwind
declare void @flowt_map_free(ptr nocapture, ptr nocapture) nounwind
declare i1 @flowt_map_equal(ptr nocapture, ptr nocapture, ptr nocapture) nounwind
declare void @flowt_map_show(ptr nocapture, ptr nocapture, ptr nocapture) nounwind
declare i64 @flowt_hash_whole(i64) nounwind
declare i64 @flowt_hash_decimal(double) nounwind
declare i64 @flowt_hash_both(i64, i64) nounwind
declare i64 @flowt_text_hash(ptr nocapture) nounwind
declare i64 @flowt_list_hash(ptr nocapture, i64, ptr nocapture) nounwind
declare void @flowt_list_close(ptr nocapture, ptr nocapture, i64) nounwind
declare void @llvm.memcpy.p0.p0.i64(ptr, ptr, i64, i1 immarg)
";

/// Marks what is read and written, so that LLVM knows storing a number never
/// changes how many items a list has or where they are.
const HEADER: &str = ", !tbaa !0";
const NUMBER: &str = ", !tbaa !1";
const MARKS: &str = "\
!0 = !{!2, !2, i64 0}
!1 = !{!3, !3, i64 0}
!2 = !{!\"list header\", !4}
!3 = !{!\"number or Bool\", !4}
!4 = !{!\"Flowt\"}
";

/// Where the runtime puts the position and the count in an error about an
/// item that isn't there. No program has these letters in its own text there.
const POSITION: char = '\u{e000}';
const COUNT: char = '\u{e001}';
/// The same for the reason in an error from `fail`.
const REASON: char = '\u{e002}';

pub fn write(
    program: &Program,
    types: &Types,
    sources: &Sources,
    path: &str,
    options: &Options,
) -> String {
    let mut out = String::from(RUNTIME);
    // Each thread has a stack of its own.
    let is_each = if program.is_parallel() || program.gives_functions {
        "thread_local "
    } else {
        ""
    };
    let _ = writeln!(out, "@flowt_stack_limit = external {is_each}global ptr");

    // Two libraries in one program each have their own.
    let hidden = match options.library {
        Some(_) => "hidden ",
        None => "",
    };
    for (code, name, message) in [
        (
            Code::E0903,
            "memory",
            "The program ran out of memory, so it stopped.",
        ),
        (
            Code::E0904,
            "output",
            "The program's output couldn't be written, so it stopped.",
        ),
        (
            Code::E0909,
            "nested",
            "Lists are inside each other too deeply to follow, so the program stopped.",
        ),
    ] {
        let message = options.format.render_without_line(code, path, message);
        let _ = writeln!(
            out,
            "@flowt_{name}_message = {hidden}constant {}\n@flowt_{name}_message_length = {hidden}constant i64 {}",
            bytes(&message),
            message.len()
        );
    }
    for at in types.things() {
        write_type(at, types, &mut out);
    }
    for (at, ty) in program.constants.iter().enumerate() {
        let ty = type_name(types, *ty);
        let _ = writeln!(out, "@constant{at} = internal global {ty} zeroinitializer");
    }
    for (at, letters) in program.letters.iter().enumerate() {
        let _ = writeln!(
            out,
            "@letters{at} = private unnamed_addr constant {}",
            bytes(letters)
        );
    }

    let mut intrinsics = BTreeSet::new();
    let mut functions = String::new();
    let mut helpers = BTreeSet::new();
    let is_guarded = program.is_guarded();
    for (at, function) in program.functions.iter().enumerate() {
        Writer {
            program,
            is_guarded,
            at,
            function,
            types,
            sources,
            options,
            out: &mut functions,
            globals: &mut out,
            intrinsics: &mut intrinsics,
            helpers: &mut helpers,
            stops: Vec::new(),
            traps: false,
            extra: 0,
        }
        .function();
    }
    if let Some(library) = &options.library {
        for export in &program.exports {
            write_export(library, *export, program, types, &mut functions);
        }
        for function in [
            "ptr @flowt_c_text(ptr)",
            "void @flowt_c_free(ptr)",
            "void @flowt_c_text_back(ptr, ptr)",
        ] {
            intrinsics.insert(function.into());
        }
    }
    write_helpers(helpers, types, options, &mut functions);
    for intrinsic in intrinsics {
        let _ = writeln!(out, "declare {intrinsic}");
    }
    out + &functions + "\n" + MARKS
}

/// The function that C calls. It turns text from C into text of Flowt, and back.
fn write_export(
    library: &str,
    export: FunctionId,
    program: &Program,
    types: &Types,
    out: &mut String,
) {
    let at = export.0 as usize;
    let function = &program.functions[at];
    let name = &function.name;
    let mut taken = Vec::new();
    let mut passed = Vec::new();
    let mut before = String::new();
    let mut after = String::new();
    let returns_text = !function.result_slots.is_empty();
    if returns_text {
        before += "  %result = alloca %Text\n";
        passed.push("ptr %result".to_string());
    }
    for (number, (slot, mode)) in function.parameters.iter().enumerate() {
        let ty = function.slots[slot.0 as usize].ty;
        if ty == Types::TEXT {
            taken.push(format!("ptr %a{number}"));
            passed.push(format!("ptr %t{number}"));
            let _ = writeln!(
                before,
                "  %t{number} = alloca %Text\n  call void @flowt_c_text_back(ptr %t{number}, ptr %a{number})"
            );
            let _ = writeln!(after, "  call void @flowt_text_free(ptr %t{number})");
            continue;
        }
        let (shown, extension) = match types.is_single(ty) && *mode != Mode::Change {
            true => (type_name(types, ty), extension(types, ty)),
            false => ("ptr".into(), ""),
        };
        taken.push(format!("{shown} %a{number}"));
        passed.push(format!("{shown}{extension} %a{number}"));
    }
    let extended = extension(types, function.result).trim_start();
    let result = format!("{extended} {}", type_name(types, function.result));
    let (taken, passed) = (taken.join(", "), passed.join(", "));
    let (given, call, end) = match function.result {
        _ if returns_text => (
            "ptr",
            format!(
                "  call void @f{at}.{name}({passed})\n  %text = call ptr @flowt_c_text(ptr %result)\n  call void @flowt_text_free(ptr %result)\n"
            ),
            "  ret ptr %text".to_string(),
        ),
        Types::NOTHING => (
            "void",
            format!("  call void @f{at}.{name}({passed})\n"),
            "  ret void".into(),
        ),
        ty => (
            result.as_str(),
            format!(
                "  %value = call {} @f{at}.{name}({passed})\n",
                type_name(types, ty)
            ),
            format!("  ret {} %value", type_name(types, ty)),
        ),
    };
    let _ = writeln!(
        out,
        "\ndefine {given} @{library}_{name}({taken}) nounwind {{\n{before}{call}{after}{end}\n}}"
    );
}

/// What a person sees when the program stops.
fn explain(stop: Stop, types: &Types, sources: &Sources) -> Diagnostic {
    match stop.reason {
        StopReason::Overflow(ty) => {
            let name = types.with_article(ty);
            Diagnostic::new(
                Code::E0901,
                stop.span,
                format!(
                    "The answer doesn't fit in {name}, so the program stopped. {}",
                    limits(types, ty)
                ),
            )
        }
        StopReason::DoesNotFit(ty) => {
            let name = types.with_article(ty);
            Diagnostic::new(
                Code::E0907,
                stop.span,
                format!(
                    "This number doesn't fit in {name}, so the program stopped. {}",
                    limits(types, ty)
                ),
            )
        }
        StopReason::NotInList => Diagnostic::new(
            Code::E0906,
            stop.span,
            format!(
                "This asks for item {POSITION} of a list that holds {COUNT}, so the program stopped. The first item is number 0."
            ),
        ),
        StopReason::EmptyList(function) => {
            let what = match function {
                BuiltIn::Average => "average",
                BuiltIn::Smallest => "smallest number",
                _ => "largest number",
            };
            Diagnostic::new(
                Code::E0908,
                stop.span,
                format!("This list is empty, so it has no {what}, and the program stopped."),
            )
            .fix("check that the \"count of\" the list is not 0 first.")
        }
        StopReason::DivideByZero(math) => Diagnostic::new(
            Code::E0902,
            stop.span,
            "This divides by zero, which has no answer, so the program stopped.",
        )
        .fix(format!(
            "check that the number after {} is not 0 first.",
            math.symbol()
        )),
        StopReason::NoRoom => Diagnostic::new(
            Code::E0905,
            stop.span,
            format!(
                "{} kept calling itself until there was no room left, so the program stopped.",
                sources.text(stop.span)
            ),
        )
        .fix("make sure there is always a point where it stops calling itself, or use a loop."),
        StopReason::Failed | StopReason::Finished => Diagnostic::new(
            Code::E0910,
            stop.span,
            format!("The program stopped: {REASON}"),
        ),
        StopReason::Untrue => Diagnostic::new(Code::E0911, stop.span, REASON),
    }
}

/// How far a type of number goes, as a sentence.
fn limits(types: &Types, ty: TypeId) -> String {
    let name = types.with_article(ty);
    let name = name[..1].to_uppercase() + &name[1..];
    match types.range(ty) {
        Some((low, high)) => format!("{name} goes from {low} to {high}."),
        None => format!("{name} goes up to about 3.4e38."),
    }
}

fn type_name(types: &Types, ty: TypeId) -> String {
    match types.get(ty) {
        Type::Whole { bits, .. } => format!("i{bits}"),
        Type::Decimal { bits: 32 } => "float".into(),
        Type::Decimal { .. } => "double".into(),
        Type::Bool => "i1".into(),
        Type::Function | Type::Handle | Type::Apart(_) => "ptr".into(),
        Type::Text => "%Text".into(),
        Type::List(_) => "%List".into(),
        Type::Map(..) | Type::Set(_) => "%Map".into(),
        Type::Thing | Type::Choice => {
            let name = types.base_name(ty);
            format!("%thing.{name}.{}", ty.number())
        }
        // Whether it is there, and what it is.
        Type::Maybe(inner) => format!("{{ i1, {} }}", type_name(types, inner)),
        Type::Nothing => "void".into(),
        Type::Unknown | Type::Any { .. } => unreachable!("programs that run have real types"),
    }
}

/// A number that is smaller than a register fills all of it when a function here
/// gives it to another one or returns it, because C counts on that on some
/// machines. On others C leaves the rest of the register as it is. So nothing
/// here counts on it: what a function gets, or a call gives back, never has this.
fn extension(types: &Types, ty: TypeId) -> &'static str {
    match types.get(ty) {
        Type::Whole { bits: 64 | 32, .. } => "",
        Type::Whole { signed: true, .. } => " signext",
        Type::Whole { signed: false, .. } | Type::Bool => " zeroext",
        _ => "",
    }
}

/// Defines the type of a thing, or the types of a choice: one for each of its
/// shapes, and one that has room for all of them.
fn write_type(ty: TypeId, types: &Types, out: &mut String) {
    let name = type_name(types, ty);
    let names = |fields: &[Field]| {
        let names = fields.iter().map(|field| type_name(types, field.kept()));
        names.collect::<Vec<_>>().join(", ")
    };
    let fields = types.fields(ty);
    if types.get(ty) == Type::Thing {
        let _ = writeln!(out, "{name} = type {{ {} }}", names(fields));
        return;
    }
    let tag = tag(types, ty);
    let mut room = 0;
    for (at, shape) in types.shapes(ty).iter().enumerate() {
        let fields = &fields[shape.fields_range()];
        if fields.is_empty() {
            continue;
        }
        let _ = writeln!(out, "{name}.{at} = type {{ {tag}, {} }}", names(fields));
        let parts = fields.iter().map(|field| layout(types, field.kept()));
        room = room.max(laid_out(parts).0.div_ceil(8));
    }
    let _ = match room {
        0 => writeln!(out, "{name} = type {{ {tag} }}"),
        _ => writeln!(out, "{name} = type {{ {tag}, [{room} x i64] }}"),
    };
}

/// The number that says which shape a choice has. What is after it starts at a
/// multiple of 8 bytes.
fn tag(types: &Types, choice: TypeId) -> &'static str {
    match types.fields(choice).is_empty() {
        true => "i16",
        false => "i64",
    }
}

/// How many bytes a value takes, and what its place is a multiple of. LLVM lays
/// types out the same way on every machine that Flowt builds for.
fn layout(types: &Types, ty: TypeId) -> (u64, u64) {
    let single = |bytes| (bytes, bytes);
    match types.get(ty) {
        Type::Whole { bits, .. } | Type::Decimal { bits } => single(u64::from(bits / 8)),
        Type::Bool => single(1),
        Type::Function | Type::Handle | Type::Apart(_) => single(8),
        Type::Text | Type::List(_) => (24, 8),
        Type::Map(..) | Type::Set(_) => (40, 8),
        Type::Maybe(inner) => laid_out([single(1), layout(types, inner)].into_iter()),
        Type::Thing => {
            let fields = types.fields(ty).iter();
            laid_out(fields.map(|field| layout(types, field.kept())))
        }
        Type::Choice if types.fields(ty).is_empty() => single(2),
        Type::Choice => {
            let sizes = types.shapes(ty).iter().map(|shape| {
                let fields = types.fields(ty)[shape.fields_range()].iter();
                laid_out(fields.map(|field| layout(types, field.kept()))).0
            });
            (8 + sizes.max().unwrap_or(0).next_multiple_of(8), 8)
        }
        Type::Nothing | Type::Unknown | Type::Any { .. } => unreachable!("values have a size"),
    }
}

/// The layout of these parts, one after the other.
fn laid_out(parts: impl Iterator<Item = (u64, u64)>) -> (u64, u64) {
    let (size, largest) = parts.fold((0u64, 1), |(at, largest), (size, multiple)| {
        (at.next_multiple_of(multiple) + size, multiple.max(largest))
    });
    (size.next_multiple_of(largest), largest)
}

/// Where a field is: in what type, and at which place in it.
fn field_place(types: &Types, ty: TypeId, field: u32) -> (String, u32) {
    let name = type_name(types, ty);
    match types.shape_with(ty, field) {
        Some(shape) => {
            let first = types.shapes(ty)[shape as usize].fields.start;
            (format!("{name}.{shape}"), field - first + 1)
        }
        None => (name, field),
    }
}

/// How many bytes one item of this type takes in a list, for LLVM to work out.
fn size(types: &Types, ty: TypeId) -> String {
    let ty = type_name(types, ty);
    format!("i64 ptrtoint (ptr getelementptr ({ty}, ptr null, i64 1) to i64)")
}

/// What can be done with a value made of parts.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Action {
    Copy,
    Free,
    Equal,
    /// Adds it to a text, the way it is written in code.
    Show,
    /// Works out a number for a map to find it by.
    Hash,
    /// Which of two comes first.
    Order,
    /// Not a function, but a constant that says what a type is made of.
    Describe,
}

impl Action {
    fn name(self) -> &'static str {
        match self {
            Action::Copy => "copy",
            Action::Free => "free",
            Action::Equal => "equal",
            Action::Show => "show",
            Action::Hash => "hash",
            Action::Order => "order",
            Action::Describe => "described",
        }
    }
}

type Helpers = BTreeSet<(Action, TypeId)>;

/// The function that does this to one value of a type, given pointers to it.
fn helper(action: Action, ty: TypeId, helpers: &mut Helpers) -> String {
    helpers.insert((action, ty));
    format!("@{}.{}", action.name(), ty.number())
}

/// The call that does this to one value. `values` are pointers, such as
/// `ptr %a, ptr %b`.
fn action(
    action: Action,
    ty: TypeId,
    values: &str,
    types: &Types,
    helpers: &mut Helpers,
) -> String {
    let result = match action {
        Action::Equal => "i1",
        Action::Hash | Action::Order => "i64",
        _ => "void",
    };
    let name = action.name();
    match types.get(ty) {
        Type::Text => format!("call {result} @flowt_text_{name}({values})"),
        Type::List(item) => {
            // Without a function for its items, a list is one piece of memory.
            let is_memory = matches!(action, Action::Copy | Action::Free);
            let for_items = match is_memory && types.copies_freely(item) {
                true => "null".to_string(),
                false => helper(action, item, helpers),
            };
            let size = size(types, item);
            format!("call {result} @flowt_list_{name}({values}, {size}, ptr {for_items})")
        }
        Type::Apart(inner) => {
            let does = helper(action, inner, helpers);
            let size = size(types, inner);
            format!("call {result} @flowt_apart_{name}({values}, {size}, ptr {does})")
        }
        Type::Map(..) | Type::Set(_) => {
            helpers.insert((Action::Hash, ty));
            let kind = map_kind(ty);
            format!("call {result} @flowt_map_{name}({values}, ptr {kind})")
        }
        _ if action == Action::Copy && types.copies_freely(ty) => {
            let size = size(types, ty);
            format!("call void @llvm.memcpy.p0.p0.i64({values}, {size}, i1 false)")
        }
        _ => {
            let helper = helper(action, ty, helpers);
            format!("call {result} {helper}({values})")
        }
    }
}

/// The constant that says what is in a map or a set, and what to do with that.
fn map_kind(ty: TypeId) -> String {
    format!("@map.{}", ty.number())
}

/// The type of one entry: its hash, its key, and its value for a map.
fn entry_type(types: &Types, ty: TypeId) -> String {
    match types.get(ty) {
        Type::Map(key, value) => {
            let value = types.known_maybe(value);
            format!(
                "{{ i64, {}, {} }}",
                type_name(types, key),
                type_name(types, value)
            )
        }
        Type::Set(item) => format!("{{ i64, {} }}", type_name(types, item)),
        _ => unreachable!("only maps and sets have entries"),
    }
}

/// Defines `map_kind`, which is MapKind in `runtime/flowt.c`.
fn write_map_kind(ty: TypeId, types: &Types, helpers: &mut Helpers, out: &mut String) {
    let entry = entry_type(types, ty);
    let (key, value) = match types.get(ty) {
        Type::Map(key, value) => (key, Some(types.known_maybe(value))),
        Type::Set(item) => (item, None),
        _ => unreachable!("only maps and sets have entries"),
    };
    let offset = |field: u32| {
        format!("i64 ptrtoint (ptr getelementptr ({entry}, ptr null, i32 0, i32 {field}) to i64)")
    };
    let mut does = |what: Action, ty: TypeId| {
        let is_plain = matches!(what, Action::Copy | Action::Free) && types.copies_freely(ty);
        match is_plain {
            true => "ptr null".to_string(),
            false => format!("ptr {}", helper(what, ty, helpers)),
        }
    };
    let mut parts = vec![
        format!("i64 ptrtoint (ptr getelementptr ({entry}, ptr null, i64 1) to i64)"),
        offset(1),
        value.map_or("i64 0".into(), |_| offset(2)),
        size(types, key),
        value.map_or("i64 0".into(), |value| size(types, value)),
        does(Action::Hash, key),
        does(Action::Equal, key),
        does(Action::Copy, key),
        does(Action::Free, key),
        does(Action::Show, key),
    ];
    for what in [Action::Equal, Action::Copy, Action::Free, Action::Show] {
        parts.push(value.map_or("ptr null".into(), |value| does(what, value)));
    }
    let has_number_keys = matches!(types.get(key), Type::Whole { bits: 64, .. });
    parts.push(format!("i64 {}", i32::from(has_number_keys)));
    let _ = writeln!(
        out,
        "\n{} = internal constant %MapKind {{ {} }}",
        map_kind(ty),
        parts.join(", ")
    );
}

/// Defines what a type is made of, for JSON. That is Description in
/// `runtime/json.c`.
fn describe(ty: TypeId, types: &Types, helpers: &mut Helpers, out: &mut String) {
    let me = format!("@described.{}", ty.number());
    let mut also = |action: Action, ty: TypeId| helper(action, ty, helpers);
    let none = || "ptr null".to_string();
    let offset = |ty: &str, place: u32| {
        format!("i64 ptrtoint (ptr getelementptr ({ty}, ptr null, i32 0, i32 {place}) to i64)")
    };
    let (mut item, mut value, mut kind) = (none(), none(), none());
    let mut detail = "i64 0".to_string();
    // In the order of the names in C.
    let what = match types.get(ty) {
        Type::Whole { signed: true, .. } => 0,
        Type::Whole { signed: false, .. } => 1,
        Type::Decimal { .. } => 2,
        Type::Bool => 3,
        Type::Text => 4,
        Type::List(inner) => {
            item = format!("ptr {}", also(Action::Describe, inner));
            5
        }
        Type::Map(key, inner) => {
            item = format!("ptr {}", also(Action::Describe, key));
            let inner = types.known_maybe(inner);
            value = format!("ptr {}", also(Action::Describe, inner));
            also(Action::Hash, ty);
            kind = format!("ptr {}", map_kind(ty));
            6
        }
        Type::Set(inner) => {
            item = format!("ptr {}", also(Action::Describe, inner));
            also(Action::Hash, ty);
            kind = format!("ptr {}", map_kind(ty));
            7
        }
        Type::Maybe(inner) => {
            item = format!("ptr {}", also(Action::Describe, inner));
            detail = offset(&type_name(types, ty), 1);
            8
        }
        Type::Thing => 9,
        Type::Choice => {
            let bytes = if tag(types, ty) == "i16" { 2 } else { 8 };
            detail = format!("i64 {bytes}");
            10
        }
        Type::Apart(inner) => {
            item = format!("ptr {}", also(Action::Describe, inner));
            12
        }
        _ => 11,
    };
    let is_made = matches!(what, 9 | 10);
    let fields = if is_made { types.fields(ty) } else { &[] };
    let mut names = String::new();
    let mut named = |name: &str| {
        let at = format!("{me}.name.{}", names.matches('\n').count());
        let _ = writeln!(
            names,
            "{at} = private unnamed_addr constant {}",
            bytes(name)
        );
        format!("ptr {at}, i64 {}", name.len())
    };
    let mut described = Vec::new();
    for (at, field) in fields.iter().enumerate() {
        let (inside, place) = field_place(types, ty, at as u32);
        described.push(format!(
            "%FieldDescription {{ {}, {}, ptr {} }}",
            named(&field.name),
            offset(&inside, place),
            also(Action::Describe, field.kept())
        ));
    }
    let mut shapes = Vec::new();
    if what == 10 {
        for shape in types.shapes(ty) {
            let range = shape.fields_range();
            shapes.push(format!(
                "%ShapeDescription {{ {}, i64 {}, i64 {} }}",
                named(&shape.name),
                range.start,
                range.len()
            ));
        }
    }
    let free = match types.copies_freely(ty) {
        true => none(),
        false => format!("ptr {}", also(Action::Free, ty)),
    };
    let size = size(types, ty);
    out.push_str(&names);
    let mut list = |parts: &[String], what: &str, end: &str| {
        if parts.is_empty() {
            return none();
        }
        let _ = writeln!(
            out,
            "{me}.{end} = internal constant [{} x %{what}] [{}]",
            parts.len(),
            parts.join(", ")
        );
        format!("ptr {me}.{end}")
    };
    let field_list = list(&described, "FieldDescription", "fields");
    let shape_list = list(&shapes, "ShapeDescription", "shapes");
    let _ = writeln!(
        out,
        "{me} = internal constant %Description {{ i64 {what}, {size}, {detail}, {item}, {value}, {field_list}, i64 {}, {shape_list}, i64 {}, {kind}, {free} }}",
        described.len(),
        shapes.len()
    );
}

/// Writes the functions that copy, free and compare things, and the ones that
/// lists use for their items.
fn write_helpers(mut waiting: Helpers, types: &Types, options: &Options, out: &mut String) {
    let mut written = Helpers::new();
    while let Some((what, ty)) = waiting.pop_first() {
        if !written.insert((what, ty)) {
            continue;
        }
        if what == Action::Describe {
            describe(ty, types, &mut waiting, out);
            continue;
        }
        if what == Action::Hash && types.key(ty).is_some() {
            // A map is never a key itself. This asks for what it needs.
            write_map_kind(ty, types, &mut waiting, out);
            continue;
        }
        let sanitize = sanitize(options);
        let (result, parameters, pointers) = match what {
            Action::Free => ("void", "ptr %a", "ptr %a"),
            Action::Copy | Action::Show => ("void", "ptr %a, ptr %b", "ptr %a, ptr %b"),
            Action::Equal => ("zeroext i1", "ptr %a, ptr %b", "ptr %a, ptr %b"),
            Action::Hash => ("i64", "ptr %a", "ptr %a"),
            Action::Order => ("i64", "ptr %a, ptr %b", "ptr %a, ptr %b"),
            Action::Describe => unreachable!("that is no function"),
        };
        let _ = writeln!(
            out,
            "\ndefine internal {result} @{}.{}({parameters}) nounwind{sanitize} {{",
            what.name(),
            ty.number()
        );
        let name = type_name(types, ty);
        if types.get(ty) == Type::Choice {
            choice(what, ty, types, options, &mut waiting, out);
            continue;
        }
        if what == Action::Show && (types.is_single(ty) || types.get(ty) == Type::Thing) {
            show(ty, types, &mut waiting, out);
            continue;
        }
        if let Some(inner) = types.inside(ty) {
            maybe(what, ty, inner, types, &mut waiting, out);
            continue;
        }
        if types.is_single(ty) && what == Action::Hash {
            hash_single(ty, types, out);
            continue;
        }
        if types.is_single(ty) && what == Action::Order {
            order_single(ty, types, out);
            continue;
        }
        if types.is_single(ty) && what != Action::Equal {
            // Only lists and maps ask for this, for plain items.
            let _ = match what {
                Action::Copy => writeln!(
                    out,
                    "  %value = load {name}, ptr %b\n  store {name} %value, ptr %a\n  ret void\n}}"
                ),
                _ => writeln!(out, "  ret void\n}}"),
            };
            continue;
        }
        if types.is_single(ty) {
            let _ = writeln!(out, "  %left = load {name}, ptr %a");
            let _ = writeln!(out, "  %right = load {name}, ptr %b");
            let compare = comparison(types, Compare::Is, ty);
            let _ = writeln!(out, "  %equal = {compare} {name} %left, %right");
            let _ = writeln!(out, "  ret i1 %equal\n}}");
            continue;
        }
        if types.get(ty) != Type::Thing {
            let call = action(what, ty, pointers, types, &mut waiting);
            let _ = match what {
                Action::Equal => writeln!(out, "  %equal = {call}\n  ret i1 %equal\n}}"),
                Action::Hash | Action::Order => {
                    writeln!(out, "  %result = {call}\n  ret i64 %result\n}}")
                }
                _ => writeln!(out, "  {call}\n  ret void\n}}"),
            };
            continue;
        }
        let all = 0..types.fields(ty).len() as u32;
        parts(what, ty, all, types, &mut waiting, out);
    }
}

/// The rest of a helper for a choice. It finds out the shape, and leaves the
/// rest to a helper for that shape.
fn choice(
    what: Action,
    ty: TypeId,
    types: &Types,
    options: &Options,
    helpers: &mut Helpers,
    out: &mut String,
) {
    let tag = tag(types, ty);
    let (result, values, parameters) = match what {
        Action::Free => ("void", "ptr %a", "ptr %a"),
        Action::Equal => ("zeroext i1", "ptr %a, ptr %b", "ptr %a, ptr %b"),
        Action::Hash => ("i64", "ptr %a", "ptr %a"),
        _ => ("void", "ptr %a, ptr %b", "ptr %a, ptr %b"),
    };
    // Copying and showing take the value second.
    let from = match what {
        Action::Free | Action::Equal | Action::Hash => "a",
        Action::Copy | Action::Show => "b",
        Action::Order | Action::Describe => unreachable!("choices have no order"),
    };
    let _ = writeln!(out, "  %shape = load {tag}, ptr %{from}{NUMBER}");
    match what {
        Action::Copy => {
            let _ = writeln!(out, "  store {tag} %shape, ptr %a{NUMBER}");
        }
        Action::Equal => {
            let _ = writeln!(out, "  %other = load {tag}, ptr %b{NUMBER}");
            let _ = writeln!(out, "  %alike = icmp eq {tag} %shape, %other");
            let _ = writeln!(out, "  br i1 %alike, label %both, label %different");
            let _ = writeln!(out, "different:\n  ret i1 false\nboth:");
        }
        Action::Hash => {
            let wide = if tag == "i64" { "%shape" } else { "%wide" };
            if tag != "i64" {
                let _ = writeln!(out, "  %wide = zext {tag} %shape to i64");
            }
            let _ = writeln!(out, "  %first = call i64 @flowt_hash_whole(i64 {wide})");
        }
        Action::Free | Action::Show | Action::Order | Action::Describe => {}
    }
    let shapes = types.shapes(ty);
    // Every shape shows its name, but only fields need anything else.
    let has_work = |at: &usize| what == Action::Show || !shapes[*at].fields.is_empty();
    let busy: Vec<usize> = (0..shapes.len()).filter(has_work).collect();
    let cases = busy
        .iter()
        .map(|at| format!("{tag} {at}, label %shape{at}"));
    let cases = cases.collect::<Vec<_>>().join(" ");
    let _ = writeln!(out, "  switch {tag} %shape, label %done [ {cases} ]");
    let name = |at: usize| format!("@{}.{}.{at}", what.name(), ty.number());
    for at in &busy {
        let name = name(*at);
        let _ = match what {
            Action::Equal => writeln!(
                out,
                "shape{at}:\n  %equal{at} = call {result} {name}({values})\n  ret i1 %equal{at}"
            ),
            Action::Hash => writeln!(
                out,
                "shape{at}:\n  %hash{at} = call {result} {name}({values})\n  %both{at} = call i64 @flowt_hash_both(i64 %first, i64 %hash{at})\n  ret i64 %both{at}"
            ),
            _ => writeln!(
                out,
                "shape{at}:\n  call void {name}({values})\n  br label %done"
            ),
        };
    }
    let _ = match what {
        Action::Equal => writeln!(out, "done:\n  ret i1 true\n}}"),
        Action::Hash => writeln!(out, "done:\n  ret i64 %first\n}}"),
        _ => writeln!(out, "done:\n  ret void\n}}"),
    };
    for at in busy {
        let _ = writeln!(
            out,
            "\ndefine internal {result} {}({parameters}) nounwind{} {{",
            name(at),
            sanitize(options)
        );
        let fields = shapes[at].fields.clone();
        match what {
            Action::Show => {
                let shown = &shapes[at].name;
                show_parts(
                    shown,
                    &format!("{}.{at}", ty.number()),
                    ty,
                    fields,
                    types,
                    helpers,
                    out,
                );
            }
            _ => parts(what, ty, fields, types, helpers, out),
        }
    }
}

/// The rest of a helper that goes through fields: all of a thing, or the ones
/// of one shape.
fn parts(
    what: Action,
    ty: TypeId,
    range: Range<u32>,
    types: &Types,
    waiting: &mut Helpers,
    out: &mut String,
) {
    // The hash of the fields before this one.
    let mut so_far = "0".to_string();
    for at in range {
        let field = &types.fields(ty)[at as usize];
        let (name, place) = field_place(types, ty, at);
        if what == Action::Free && types.copies_freely(field.kept()) {
            continue;
        }
        for side in ["a", "b"] {
            if side == "b" && matches!(what, Action::Free | Action::Hash) {
                continue;
            }
            let _ = writeln!(
                out,
                "  %{side}{at} = getelementptr inbounds {name}, ptr %{side}, i32 0, i32 {place}"
            );
        }
        let field_name = type_name(types, field.kept());
        match what {
            Action::Equal if types.is_single(field.kept()) => {
                let compare = comparison(types, Compare::Is, field.kept());
                let _ = writeln!(out, "  %left{at} = load {field_name}, ptr %a{at}");
                let _ = writeln!(out, "  %right{at} = load {field_name}, ptr %b{at}");
                let _ = writeln!(
                    out,
                    "  %equal{at} = {compare} {field_name} %left{at}, %right{at}"
                );
            }
            Action::Copy if types.is_single(field.kept()) => {
                let _ = writeln!(out, "  %value{at} = load {field_name}, ptr %b{at}");
                let _ = writeln!(out, "  store {field_name} %value{at}, ptr %a{at}");
            }
            _ => {
                let values = match what {
                    Action::Free | Action::Hash => format!("ptr %a{at}"),
                    _ => format!("ptr %a{at}, ptr %b{at}"),
                };
                let call = action(what, field.kept(), &values, types, waiting);
                let _ = match what {
                    Action::Equal => writeln!(out, "  %equal{at} = {call}"),
                    Action::Hash => writeln!(
                        out,
                        "  %hash{at} = {call}\n  %both{at} = call i64 @flowt_hash_both(i64 {so_far}, i64 %hash{at})"
                    ),
                    _ => writeln!(out, "  {call}"),
                };
            }
        }
        so_far = format!("%both{at}");
        if what == Action::Equal {
            let _ = writeln!(
                out,
                "  br i1 %equal{at}, label %same{at}, label %different\nsame{at}:"
            );
        }
    }
    let _ = match what {
        Action::Equal => {
            writeln!(out, "  ret i1 true\ndifferent:\n  ret i1 false\n}}")
        }
        Action::Hash => writeln!(out, "  ret i64 {so_far}\n}}"),
        _ => writeln!(out, "  ret void\n}}"),
    };
}

/// The rest of the helper that compares two numbers.
fn order_single(ty: TypeId, types: &Types, out: &mut String) {
    let name = type_name(types, ty);
    let less = comparison(types, Compare::Less, ty);
    let more = comparison(types, Compare::Greater, ty);
    let _ = writeln!(out, "  %left = load {name}, ptr %a");
    let _ = writeln!(out, "  %right = load {name}, ptr %b");
    let _ = writeln!(out, "  %less = {less} {name} %left, %right");
    let _ = writeln!(out, "  %more = {more} {name} %left, %right");
    let _ = writeln!(out, "  %after = zext i1 %more to i64");
    let _ = writeln!(out, "  %order = select i1 %less, i64 -1, i64 %after");
    let _ = writeln!(out, "  ret i64 %order\n}}");
}

/// The rest of the helper that hashes one number or a `Bool`.
fn hash_single(ty: TypeId, types: &Types, out: &mut String) {
    let name = type_name(types, ty);
    let _ = writeln!(out, "  %value = load {name}, ptr %a");
    let call = match types.get(ty) {
        Type::Decimal { bits: 64 } => "@flowt_hash_decimal(double %value)".to_string(),
        Type::Decimal { .. } => {
            let _ = writeln!(out, "  %wide = fpext {name} %value to double");
            "@flowt_hash_decimal(double %wide)".into()
        }
        Type::Whole { bits: 64, .. } => "@flowt_hash_whole(i64 %value)".into(),
        Type::Function | Type::Handle => {
            let _ = writeln!(out, "  %wide = ptrtoint ptr %value to i64");
            "@flowt_hash_whole(i64 %wide)".into()
        }
        _ => {
            let _ = writeln!(out, "  %wide = zext {name} %value to i64");
            "@flowt_hash_whole(i64 %wide)".into()
        }
    };
    let _ = writeln!(out, "  %hash = call i64 {call}\n  ret i64 %hash\n}}");
}

/// The rest of a helper for a value that may be missing. Only what is there
/// matters, because the memory for what isn't can hold anything.
fn maybe(
    what: Action,
    ty: TypeId,
    inner: TypeId,
    types: &Types,
    helpers: &mut Helpers,
    out: &mut String,
) {
    let name = type_name(types, ty);
    // Copying and showing take the value second.
    let (from, values) = match what {
        Action::Free | Action::Hash => ("a", "ptr %a.inside"),
        Action::Copy => ("b", "ptr %a.inside, ptr %b.inside"),
        Action::Show => ("b", "ptr %a, ptr %b.inside"),
        Action::Equal => ("a", "ptr %a.inside, ptr %b.inside"),
        Action::Order | Action::Describe => unreachable!("choices have no order"),
    };
    let _ = writeln!(out, "  %there = load i1, ptr %{from}{NUMBER}");
    match what {
        Action::Copy => {
            let _ = writeln!(out, "  store i1 %there, ptr %a{NUMBER}");
        }
        Action::Equal => {
            let _ = writeln!(out, "  %other = load i1, ptr %b{NUMBER}");
            let _ = writeln!(out, "  %alike = icmp eq i1 %there, %other");
            let _ = writeln!(out, "  br i1 %alike, label %both, label %different");
            let _ = writeln!(out, "different:\n  ret i1 false\nboth:");
        }
        Action::Free | Action::Show | Action::Hash | Action::Order | Action::Describe => {}
    }
    let _ = writeln!(
        out,
        "  br i1 %there, label %inside, label %missing\ninside:"
    );
    for side in ["a", "b"] {
        if values.contains(&format!("%{side}.inside")) {
            let _ = writeln!(
                out,
                "  %{side}.inside = getelementptr inbounds {name}, ptr %{side}, i32 0, i32 1"
            );
        }
    }
    if what == Action::Equal && types.is_single(inner) {
        let inner_name = type_name(types, inner);
        let compare = comparison(types, Compare::Is, inner);
        let _ = writeln!(out, "  %left = load {inner_name}, ptr %a.inside");
        let _ = writeln!(out, "  %right = load {inner_name}, ptr %b.inside");
        let _ = writeln!(out, "  %equal = {compare} {inner_name} %left, %right");
        let _ = writeln!(out, "  ret i1 %equal\nmissing:\n  ret i1 true\n}}");
        return;
    }
    let call = action(what, inner, values, types, helpers);
    let _ = match what {
        Action::Equal => writeln!(
            out,
            "  %equal = {call}\n  ret i1 %equal\nmissing:\n  ret i1 true\n}}"
        ),
        Action::Hash => writeln!(
            out,
            "  %hash = {call}\n  ret i64 %hash\nmissing:\n  ret i64 1\n}}"
        ),
        Action::Show => {
            let letters = format!("@show.{}.nothing", ty.number());
            writeln!(
                out,
                "  {call}\n  ret void\nmissing:\n  call void @flowt_text_add_letters(ptr %a, ptr {letters}, i64 7)\n  ret void\n}}\n{letters} = private unnamed_addr constant {}",
                bytes("nothing")
            )
        }
        _ => writeln!(out, "  {call}\n  ret void\nmissing:\n  ret void\n}}"),
    };
}

/// The rest of a helper that adds a number, a `Bool` or a thing at `%b` to the
/// text at `%a`.
fn show(ty: TypeId, types: &Types, helpers: &mut Helpers, out: &mut String) {
    if types.is_pointer(ty) {
        let number = ty.number().to_string();
        show_parts(types.name(ty), &number, ty, 0..0, types, helpers, out);
        return;
    }
    if types.is_single(ty) {
        let name = type_name(types, ty);
        let _ = writeln!(out, "  %value = load {name}, ptr %b");
        let wide = match types.get(ty) {
            Type::Whole { bits: 64, .. } | Type::Decimal { bits: 64 } | Type::Bool => "%value",
            Type::Whole { signed, .. } => {
                let extend = if signed { "sext" } else { "zext" };
                let _ = writeln!(out, "  %wide = {extend} {name} %value to i64");
                "%wide"
            }
            _ => {
                let _ = writeln!(out, "  %wide = fpext {name} %value to double");
                "%wide"
            }
        };
        let call = match types.get(ty) {
            Type::Whole { signed, .. } => format!("whole(ptr %a, i64 {wide}, i1 zeroext {signed})"),
            Type::Decimal { bits } => {
                format!("decimal(ptr %a, double {wide}, i1 zeroext {})", bits == 32)
            }
            _ => format!("bool(ptr %a, i1 zeroext {wide})"),
        };
        let _ = writeln!(out, "  call void @flowt_text_add_{call}\n  ret void\n}}");
        return;
    }
    let all = 0..types.fields(ty).len() as u32;
    let number = ty.number().to_string();
    show_parts(types.base_name(ty), &number, ty, all, types, helpers, out);
}

/// Shows these fields after the name of their thing or shape. `number` is for
/// the names of the letters, which nothing else may have.
fn show_parts(
    shown: &str,
    number: &str,
    ty: TypeId,
    range: Range<u32>,
    types: &Types,
    helpers: &mut Helpers,
    out: &mut String,
) {
    let mut letters = Vec::new();
    let has_fields = !range.is_empty();
    let mut before = format!("{shown}(");
    let mut add = |shown: String, out: &mut String| {
        let at = format!("@shown.{number}.{}", letters.len());
        let _ = writeln!(
            out,
            "  call void @flowt_text_add_letters(ptr %a, ptr {at}, i64 {})",
            shown.len()
        );
        letters.push(format!(
            "{at} = private unnamed_addr constant {}",
            bytes(&shown)
        ));
    };
    if !has_fields {
        add(shown.into(), out);
    }
    for at in range {
        let field = &types.fields(ty)[at as usize];
        let (name, place) = field_place(types, ty, at);
        add(format!("{before}{}: ", field.name), out);
        before = ", ".into();
        let _ = writeln!(
            out,
            "  %b{at} = getelementptr inbounds {name}, ptr %b, i32 0, i32 {place}"
        );
        let values = format!("ptr %a, ptr %b{at}");
        let call = action(Action::Show, field.kept(), &values, types, helpers);
        let _ = writeln!(out, "  {call}");
    }
    if has_fields {
        add(")".into(), out);
    }
    let _ = writeln!(out, "  ret void\n}}\n{}", letters.join("\n"));
}

/// Whether a function has very many steps, and does each of them once at most.
/// LLVM would take ever longer to optimize it, for nothing.
fn is_long(function: &Function) -> bool {
    const LONG: usize = 1000;
    let steps = function.blocks.iter().map(|block| block.instructions.len());
    steps.sum::<usize>() > LONG && small_loops::loops(function).is_empty()
}

fn sanitize(options: &Options) -> &'static str {
    match options.sanitize {
        Some(Sanitizer::Memory) => " sanitize_address",
        Some(Sanitizer::Threads) => " sanitize_thread",
        None => "",
    }
}

/// The LLVM operation that compares two numbers or `Bool`s.
fn comparison(types: &Types, compare: Compare, ty: TypeId) -> String {
    if types.is_decimal(ty) {
        let test = match compare {
            Compare::Is => "oeq",
            Compare::IsNot => "une",
            Compare::Less => "olt",
            Compare::LessEqual => "ole",
            Compare::Greater => "ogt",
            Compare::GreaterEqual => "oge",
        };
        return format!("fcmp {test}");
    }
    let sign = if types.is_signed(ty) { 's' } else { 'u' };
    match compare {
        Compare::Is => "icmp eq".into(),
        Compare::IsNot => "icmp ne".into(),
        Compare::Less => format!("icmp {sign}lt"),
        Compare::LessEqual => format!("icmp {sign}le"),
        Compare::Greater => format!("icmp {sign}gt"),
        Compare::GreaterEqual => format!("icmp {sign}ge"),
    }
}

fn bytes(text: &str) -> String {
    let mut out = format!("[{} x i8] c\"", text.len());
    for byte in text.bytes() {
        match byte {
            b'"' | b'\\' | 0..0x20 | 0x7f.. => {
                let _ = write!(out, "\\{byte:02X}");
            }
            _ => out.push(byte as char),
        }
    }
    out.push('"');
    out
}

struct Writer<'a> {
    program: &'a Program,
    /// Whether the answers of a web site can stop without the program.
    is_guarded: bool,
    /// The number of this function.
    at: usize,
    function: &'a Function,
    types: &'a Types,
    sources: &'a Sources,
    options: &'a Options,
    out: &'a mut String,
    globals: &'a mut String,
    /// Declarations of the LLVM operations in use.
    intrinsics: &'a mut BTreeSet<String>,
    /// Functions for values made of parts that have to be written.
    helpers: &'a mut Helpers,
    /// The stops this function needs a block for.
    stops: Vec<NeededStop>,
    /// Whether this function needs a block for what can't happen.
    traps: bool,
    /// How many extra names this function has so far, to make each one new.
    extra: u32,
}

/// Whole-number math, with its two sides written out.
struct WholeMath {
    to: u32,
    math: Math,
    ty: TypeId,
    left: String,
    right: String,
    overflow: Option<StopId>,
    never_negative: bool,
}

struct NeededStop {
    id: StopId,
    /// For an item that isn't in its list: the position, whether it can be
    /// negative, and how many items there are.
    item: Option<(String, bool, String)>,
}

macro_rules! line {
    ($writer:expr, $($arguments:tt)*) => {
        { let _ = writeln!($writer.out, $($arguments)*); }
    };
}

impl Writer<'_> {
    fn function(&mut self) {
        let function = self.function;
        let sanitize = sanitize(self.options);
        let (scope, name) = self.name(self.at);
        // The ownership checker made sure of what these promise. A caller
        // always gives each result a new place, nothing else in a call can use
        // what is changed or taken, and nobody writes to what is looked at.
        let mut parameters: Vec<String> = function
            .result_slots
            .iter()
            .map(|slot| format!("ptr noalias %s{}", slot.0))
            .collect();
        for (slot, mode) in &function.parameters {
            let number = slot.0;
            parameters.push(match (function.slots[number as usize].is_view, mode) {
                (false, _) => format!("{} %p{number}", self.ty(self.slot_type(*slot))),
                (true, Mode::Look) => format!("ptr noalias readonly %s{number}"),
                (true, Mode::Change | Mode::Take) => format!("ptr noalias %s{number}"),
            });
        }
        let quickly = if self.at == 0 && is_long(function) {
            " noinline optnone"
        } else {
            ""
        };
        line!(
            self,
            "\ndefine {scope}{} {name}({}) nounwind{sanitize}{quickly} {{\nentry:",
            self.result(function),
            parameters.join(", ")
        );
        for (at, slot) in function.slots.iter().enumerate() {
            if !slot.is_view {
                line!(self, "  %s{at} = alloca {}", self.ty(slot.ty));
            }
        }
        if function.checks_room.is_some() && self.options.sanitize.is_none() {
            line!(self, "  %here = alloca i8");
        }
        for (slot, _) in &function.parameters {
            if !function.slots[slot.0 as usize].is_view {
                let ty = self.ty(self.slot_type(*slot));
                line!(self, "  store {ty} %p{}, ptr %s{}", slot.0, slot.0);
            }
        }
        for instruction in function.blocks.iter().flat_map(|block| &block.instructions) {
            if let Instruction::Parallel { number, added, .. } = instruction {
                let context = self.context(instruction);
                line!(self, "  %context{number} = alloca {context}");
                let count = added.len();
                line!(self, "  %added{number} = alloca [{count} x {{ ptr, i64 }}]");
            }
        }
        line!(self, "  br label %b0");
        for (at, block) in function.blocks.iter().enumerate() {
            line!(self, "b{at}:");
            for instruction in &block.instructions {
                self.instruction(instruction);
            }
            match &block.end {
                End::Jump(to) => line!(self, "  br label %b{}", to.0),
                End::Branch { condition, yes, no } => line!(
                    self,
                    "  br i1 {}, label %b{}, label %b{}",
                    self.operand(condition, Types::BOOL),
                    yes.0,
                    no.0
                ),
                End::Return(None) => line!(self, "  ret void"),
                End::Return(Some(value)) => line!(
                    self,
                    "  ret {} {}",
                    self.ty(function.result),
                    self.operand(value, function.result)
                ),
                End::Unreachable => line!(self, "  unreachable"),
            }
        }
        for NeededStop { id, item } in std::mem::take(&mut self.stops) {
            let id = id.0;
            let stop = self.program.stops[id as usize];
            let message = explain(stop, self.types, self.sources);
            let mut message = self.options.format.render(&message, self.sources);
            line!(self, "stop{id}:");
            if let Some((position, has_sign, count)) = item {
                // Both come after the source line, which could have them too.
                let mut cut = |mark: char| {
                    let at = message.rfind(mark).expect("it is in the message");
                    message.remove(at);
                    at
                };
                let count_at = cut(COUNT);
                let position_at = cut(POSITION);
                let count_at = count_at - POSITION.len_utf8();
                let length = message.len();
                line!(
                    self,
                    "  call void @flowt_stop_item(ptr @stop{id}, i64 {length}, i64 {position_at}, i64 {count_at}, i64 {position}, i1 zeroext {has_sign}, i64 {count})"
                );
            } else {
                let length = message.len();
                line!(self, "  call void @flowt_stop(ptr @stop{id}, i64 {length})");
            }
            line!(self, "  unreachable");
            self.global_stop(id, &message);
        }
        if self.traps {
            line!(self, "trap:\n  call void @llvm.trap()\n  unreachable");
        }
        line!(self, "}}");
    }

    fn global_stop(&mut self, id: u32, message: &str) {
        let _ = writeln!(
            self.globals,
            "@stop{id} = private unnamed_addr constant {}",
            bytes(message)
        );
    }

    /// How visible a function is, and its name. The runtime calls the first
    /// one, and nothing outside the program calls the others.
    fn name(&self, at: usize) -> (&'static str, String) {
        let name = &self.program.functions[at].name;
        match at {
            0 if self.options.library.is_some() => ("hidden ", format!("@flowt_{name}")),
            0 => ("", format!("@flowt_{name}")),
            _ => ("internal ", format!("@f{at}.{name}")),
        }
    }

    /// What a function says about its own result.
    fn result(&self, function: &Function) -> String {
        let extension = extension(self.types, function.result).trim_start();
        match extension {
            "" => self.ty(function.result),
            _ => format!("{extension} {}", self.ty(function.result)),
        }
    }

    /// The type of a value that a call hands over.
    fn taken(&self, ty: TypeId) -> String {
        self.ty(ty) + extension(self.types, ty)
    }

    fn ty(&self, ty: TypeId) -> String {
        type_name(self.types, ty)
    }

    fn is_float32(&self, ty: TypeId) -> bool {
        self.types.get(ty) == Type::Decimal { bits: 32 }
    }

    /// A name that nothing else in this function has.
    fn extra(&mut self) -> String {
        self.extra += 1;
        format!("%x{}", self.extra)
    }

    /// A whole number of any size as 64 bits.
    fn widened(&mut self, value: &Operand, ty: TypeId) -> String {
        if let Operand::Whole(n) = value {
            // What the number is, and not how its own type writes it.
            return (*n as i64).to_string();
        }
        let written = self.operand(value, ty);
        match self.types.get(ty) {
            Type::Whole { bits: 64, .. } => written,
            _ => {
                let to = self.extra();
                let extend = if self.is_signed(ty) { "sext" } else { "zext" };
                line!(self, "  {to} = {extend} {} {written} to i64", self.ty(ty));
                to
            }
        }
    }

    /// A decimal number of any size as 64 bits.
    fn widened_decimal(&mut self, value: &Operand, ty: TypeId) -> String {
        let written = self.operand(value, ty);
        // LLVM writes a constant of either size the same way.
        if !self.is_float32(ty) || matches!(value, Operand::Decimal(_)) {
            return written;
        }
        let to = self.extra();
        line!(self, "  {to} = fpext float {written} to double");
        to
    }

    fn operand(&self, operand: &Operand, ty: TypeId) -> String {
        match operand {
            Operand::Value(value) => format!("%v{}", value.0),
            // LLVM reads whole numbers as signed.
            Operand::Whole(n) => match self.types.get(ty) {
                Type::Whole { bits, .. } if *n >= 1 << (bits - 1) => (n - (1 << bits)).to_string(),
                _ => n.to_string(),
            },
            // LLVM writes both sizes as the bits of a double.
            Operand::Decimal(n) => match self.types.get(ty) {
                Type::Decimal { bits: 32 } => format!("0x{:016X}", f64::from(*n as f32).to_bits()),
                _ => format!("0x{:016X}", n.to_bits()),
            },
            Operand::Bool(value) => value.to_string(),
        }
    }

    fn is_signed(&self, ty: TypeId) -> bool {
        self.types.is_signed(ty)
    }

    /// Goes to the block for `stop` when `condition` holds.
    fn stop_if(&mut self, condition: &str, stop: StopId, go_on: &str) {
        self.stops.push(NeededStop {
            id: stop,
            item: None,
        });
        self.branch_to_stop(condition, stop, go_on);
    }

    fn branch_to_stop(&mut self, condition: &str, stop: StopId, go_on: &str) {
        line!(
            self,
            "  br i1 {condition}, label %stop{}, label %{go_on}",
            stop.0
        );
        line!(self, "{go_on}:");
    }

    fn instruction(&mut self, instruction: &Instruction) {
        match instruction {
            Instruction::Load { to, from } => {
                let ty = self.ty(self.slot_type(*from));
                line!(self, "  %v{} = load {ty}, ptr %s{}{NUMBER}", to.0, from.0);
            }
            Instruction::Store { to, value } => {
                let ty = self.slot_type(*to);
                let value = self.operand(value, ty);
                let ty = self.ty(ty);
                line!(self, "  store {ty} {value}, ptr %s{}{NUMBER}", to.0);
            }
            Instruction::WholeMath {
                to,
                math,
                ty,
                left,
                right,
                overflow,
                zero,
                never_negative,
            } => {
                let math = WholeMath {
                    to: to.0,
                    math: *math,
                    ty: *ty,
                    left: self.operand(left, *ty),
                    right: self.operand(right, *ty),
                    overflow: *overflow,
                    never_negative: *never_negative,
                };
                if self.options.sanitize.is_some() && math.never_negative && self.is_signed(math.ty)
                {
                    for (side, value) in [("left", &math.left), ("right", &math.right)] {
                        let below = format!("%v{}.{side}.below", math.to);
                        line!(self, "  {below} = icmp slt {} {value}, 0", self.ty(math.ty));
                        self.trap_when(&below, &format!("v{}.{side}.right", math.to));
                    }
                }
                match math.math {
                    Math::WholeDivide | Math::Remainder => self.divide(&math, *zero),
                    _ => self.add_subtract_multiply(&math),
                }
            }
            Instruction::DecimalMath {
                to,
                math,
                ty,
                left,
                right,
            } => {
                let operation = match math {
                    Math::Add => "fadd",
                    Math::Subtract => "fsub",
                    Math::Multiply => "fmul",
                    Math::Divide => "fdiv",
                    Math::WholeDivide | Math::Remainder => {
                        unreachable!("the type checker allows only whole numbers")
                    }
                };
                line!(
                    self,
                    "  %v{} = {operation} {} {}, {}",
                    to.0,
                    self.ty(*ty),
                    self.operand(left, *ty),
                    self.operand(right, *ty)
                );
            }
            Instruction::CountUp { to, ty, from } => {
                let wrap = if self.is_signed(*ty) { "nsw" } else { "nuw" };
                line!(
                    self,
                    "  %v{} = add {wrap} {} {}, 1",
                    to.0,
                    self.ty(*ty),
                    self.operand(from, *ty)
                );
            }
            Instruction::Negate { to, ty, from } => line!(
                self,
                "  %v{} = fneg {} {}",
                to.0,
                self.ty(*ty),
                self.operand(from, *ty)
            ),
            Instruction::Not { to, from } => line!(
                self,
                "  %v{} = xor i1 {}, true",
                to.0,
                self.operand(from, Types::BOOL)
            ),
            Instruction::Convert {
                to,
                ty,
                from,
                from_ty,
                too_large,
            } => self.convert(*to, *ty, from, *from_ty, *too_large),
            Instruction::Root { to, ty, from } => {
                let ty_name = self.ty(*ty);
                let bits = if self.is_float32(*ty) { 32 } else { 64 };
                let intrinsic = format!("{ty_name} @llvm.sqrt.f{bits}");
                self.intrinsics.insert(format!("{intrinsic}({ty_name})"));
                let from = self.operand(from, *ty);
                line!(self, "  %v{} = call {intrinsic}({ty_name} {from})", to.0);
            }
            Instruction::IsSmall { to, ty, number } => {
                let number = self.operand(number, *ty);
                let (low, _) = self.types.range(*ty).expect("it is a whole number");
                let number_type = self.ty(*ty);
                let (moved, most) = match low {
                    0 => (number, SMALL),
                    _ => {
                        let moved = self.extra();
                        line!(self, "  {moved} = add {number_type} {number}, {SMALL}");
                        (moved, 2 * SMALL)
                    }
                };
                line!(
                    self,
                    "  %v{} = icmp ule {number_type} {moved}, {most}",
                    to.0
                );
            }
            Instruction::StopIf { condition, stop } => {
                let condition = self.operand(condition, Types::BOOL);
                self.stop_if(&condition, *stop, &format!("after{}", stop.0));
            }
            Instruction::Compare {
                to,
                compare,
                ty,
                left,
                right,
            } => line!(
                self,
                "  %v{} = {} {} {}, {}",
                to.0,
                comparison(self.types, *compare, *ty),
                self.ty(*ty),
                self.operand(left, *ty),
                self.operand(right, *ty)
            ),
            Instruction::Equal { to, left, right } => {
                let values = format!("ptr %s{}, ptr %s{}", left.0, right.0);
                let call = self.action(Action::Equal, *left, &values);
                line!(self, "  %v{} = {call}", to.0);
            }
            Instruction::Call {
                to,
                into,
                function,
                arguments,
            } => self.call(*to, into, function.0 as usize, arguments),
            Instruction::Parallel { .. } => {
                self.check_room();
                self.parallel(instruction);
            }
            Instruction::FunctionValue { to, function, .. } => {
                let (_, name) = self.name(function.0 as usize);
                line!(self, "  %v{} = getelementptr i8, ptr {name}, i64 0", to.0);
            }
            Instruction::CallValue {
                to,
                into,
                function,
                ty,
                result,
                arguments,
            } => {
                self.check_room();
                let name = self.operand(function, *ty);
                let result = self.ty(*result);
                let passed = self.passed("", into, arguments);
                let to = to.map_or(String::new(), |to| format!("%v{} = ", to.0));
                // It may be a call to this function again, as in `call`.
                line!(self, "  {to}notail call {result} {name}({passed})");
            }
            Instruction::IsThere { to, maybe } => {
                line!(self, "  %v{} = load i1, ptr %s{}{NUMBER}", to.0, maybe.0);
            }
            Instruction::SetThere { maybe, there } => {
                line!(self, "  store i1 {there}, ptr %s{}{NUMBER}", maybe.0);
            }
            Instruction::Inside { to, maybe } => line!(
                self,
                "  %s{} = getelementptr inbounds {}, ptr %s{}, i32 0, i32 1",
                to.0,
                self.ty(self.slot_type(*maybe)),
                maybe.0
            ),
            Instruction::Apart { to, from, is_new } => {
                let to = to.0;
                if *is_new {
                    let size = size(self.types, self.slot_type(Slot(to)));
                    line!(
                        self,
                        "  %s{to} = call ptr @flowt_list_memory(i64 1, {size})"
                    );
                    line!(self, "  store ptr %s{to}, ptr %s{}{HEADER}", from.0);
                } else {
                    line!(self, "  %s{to} = load ptr, ptr %s{}{HEADER}", from.0);
                }
            }
            Instruction::FreeApart { slot } => {
                line!(
                    self,
                    "  call void @flowt_apart_free(ptr %s{}, i64 0, ptr null)",
                    slot.0
                );
            }
            Instruction::StopWith { stop, reason } => {
                // It comes last, so it needs no block of its own.
                let id = stop.0;
                let stop = self.program.stops[id as usize];
                let mut message = match (stop.reason, self.options.format) {
                    (StopReason::Finished, Format::Person) => format!("{REASON}\n"),
                    (_, format) => {
                        format.render(&explain(stop, self.types, self.sources), self.sources)
                    }
                };
                let at = message.rfind(REASON).expect("it is in the message");
                message.remove(at);
                line!(
                    self,
                    "  call void @flowt_stop_reason(ptr @stop{id}, i64 {}, i64 {at}, ptr %s{}, i1 zeroext {})",
                    message.len(),
                    reason.0,
                    self.options.format == Format::Json
                );
                self.global_stop(id, &message);
            }
            Instruction::SetShape { choice, shape } => {
                let tag = tag(self.types, self.slot_type(*choice));
                line!(self, "  store {tag} {shape}, ptr %s{}{NUMBER}", choice.0);
            }
            Instruction::IsShape { to, choice, shapes } => {
                let tag = tag(self.types, self.slot_type(*choice));
                let to = to.0;
                line!(
                    self,
                    "  %v{to}.shape = load {tag}, ptr %s{}{NUMBER}",
                    choice.0
                );
                let mut any = "false".to_string();
                for shape in shapes {
                    let next = format!("%v{to}.{shape}");
                    line!(self, "  {next}.is = icmp eq {tag} %v{to}.shape, {shape}");
                    line!(self, "  {next} = or i1 {any}, {next}.is");
                    any = next;
                }
                line!(self, "  %v{to} = or i1 {any}, false");
            }
            Instruction::Constant { to, constant } => line!(
                self,
                "  %s{} = getelementptr inbounds {}, ptr @constant{constant}, i32 0",
                to.0,
                self.ty(self.slot_type(*to))
            ),
            Instruction::TextLetters { to, letters } => {
                let length = self.program.letters[letters.0 as usize].len();
                line!(
                    self,
                    "  store %Text {{ ptr @letters{}, i64 {length}, i64 0 }}, ptr %s{}",
                    letters.0,
                    to.0
                );
            }
            Instruction::TextAdd { to, pieces } => {
                self.pieces(pieces, "text_add", &format!("ptr %s{}, ", to.0));
            }
            Instruction::Order { to, left, right } => line!(
                self,
                "  %v{} = call i64 @flowt_text_order(ptr %s{}, ptr %s{})",
                to.0,
                left.0,
                right.0
            ),
            Instruction::NextLetter {
                to,
                text,
                at,
                letter,
            } => line!(
                self,
                "  %v{} = call i1 @flowt_text_next(ptr %s{}, ptr %s{}, ptr %s{})",
                to.0,
                text.0,
                at.0,
                letter.0
            ),
            Instruction::MapMake { to } => {
                line!(self, "  store %Map zeroinitializer, ptr %s{}", to.0);
            }
            Instruction::Entry { to, map, key } => {
                let kind = self.map_kind(*map);
                line!(
                    self,
                    "  %s{} = call ptr @flowt_map_find(ptr %s{}, ptr %s{}, ptr {kind})",
                    to.0,
                    map.0,
                    key.0
                );
            }
            Instruction::MapStore { map, key, value } => {
                let kind = self.map_kind(*map);
                line!(
                    self,
                    "  call void @flowt_map_store(ptr %s{}, ptr %s{}, ptr %s{}, ptr {kind})",
                    map.0,
                    key.0,
                    value.0
                );
            }
            Instruction::SetAdd { set, item } | Instruction::SetRemove { set, item } => {
                let kind = self.map_kind(*set);
                let name = match instruction {
                    Instruction::SetAdd { .. } => "flowt_set_add",
                    _ => "flowt_map_remove",
                };
                line!(
                    self,
                    "  call void @{name}(ptr %s{}, ptr %s{}, ptr {kind})",
                    set.0,
                    item.0
                );
            }
            Instruction::NextEntry {
                to,
                map,
                at,
                key,
                value,
            } => {
                let kind = self.map_kind(*map);
                let entry = entry_type(self.types, self.slot_type(*map));
                let found = format!("%v{}.entry", to.0);
                line!(
                    self,
                    "  {found} = call ptr @flowt_map_next(ptr %s{}, ptr %s{}, ptr {kind})",
                    map.0,
                    at.0
                );
                line!(self, "  %v{} = icmp ne ptr {found}, null", to.0);
                // At the end these are never looked at.
                line!(
                    self,
                    "  %s{} = getelementptr {entry}, ptr {found}, i32 0, i32 1",
                    key.0
                );
                if let Some(value) = value {
                    line!(
                        self,
                        "  %s{} = getelementptr {entry}, ptr {found}, i32 0, i32 2, i32 1",
                        value.0
                    );
                }
            }
            Instruction::IsIn { to, wanted, within } => {
                if self.types.key(self.slot_type(*within)).is_some() {
                    let kind = self.map_kind(*within);
                    line!(
                        self,
                        "  %v{} = call i1 @flowt_map_has(ptr %s{}, ptr %s{}, ptr {kind})",
                        to.0,
                        within.0,
                        wanted.0
                    );
                    return;
                }
                let (to, wanted, within) = (to.0, wanted.0, within.0);
                let values = format!("ptr %s{within}, ptr %s{wanted}");
                let Some(item) = self.types.item(self.slot_type(Slot(within))) else {
                    line!(self, "  %v{to} = call i1 @flowt_text_has({values})");
                    return;
                };
                let equal = helper(Action::Equal, item, self.helpers);
                let size = size(self.types, item);
                line!(
                    self,
                    "  %v{to} = call i1 @flowt_list_has({values}, {size}, ptr {equal})"
                );
            }
            Instruction::CallForeign {
                to,
                into,
                function,
                arguments,
            } => {
                self.check_room();
                let result = to.map_or("void".into(), |(_, ty)| self.ty(ty));
                let mut types = vec!["ptr nocapture".to_string(); into.len()];
                types.extend(arguments.iter().map(|argument| match argument {
                    Argument::Value(_, ty) => self.taken(*ty),
                    Argument::Place(_) => "ptr nocapture".into(),
                    Argument::Type { .. } => "i64, ptr nocapture".into(),
                }));
                let types = types.join(", ");
                self.intrinsics
                    .insert(format!("{result} @{function}({types}) nounwind"));
                let to = to.map_or(String::new(), |(to, _)| format!("%v{} = ", to.0));
                let passed = self.passed(function, into, arguments);
                line!(self, "  {to}call {result} @{function}({passed})");
            }
            Instruction::CallC {
                to,
                into,
                function,
                arguments,
            } => self.call_c(*to, *into, function, arguments),
            Instruction::TextBuild { to, pieces } => {
                line!(self, "  call void @flowt_text_start(ptr %s{})", to.0);
                self.pieces(pieces, "text_add", &format!("ptr %s{}, ", to.0));
            }
            Instruction::Field { to, thing, field } => {
                let (ty, place) = field_place(self.types, self.slot_type(*thing), *field);
                line!(
                    self,
                    "  %s{} = getelementptr inbounds {ty}, ptr %s{}, i32 0, i32 {place}",
                    to.0,
                    thing.0
                );
            }
            Instruction::Item {
                to,
                list,
                position,
                position_ty,
                outside,
            } => self.item(*to, *list, position, *position_ty, *outside),
            Instruction::ListMake { to, count } => {
                let size = self.item_size(*to);
                let items = match count {
                    0 => "null".into(),
                    _ => self.extra(),
                };
                if *count != 0 {
                    line!(
                        self,
                        "  {items} = call ptr @flowt_list_memory(i64 {count}, {size})"
                    );
                }
                self.list_header(*to, &items, *count);
            }
            Instruction::ListKnown { to, items } => {
                let ty = self.item_type(*to);
                let (name, size, count) = (self.ty(ty), self.item_size(*to), items.len());
                let new = self.extra();
                let table = format!("@table{}.{}", self.at, self.extra);
                let values = items.iter().map(|item| match item {
                    Known::Value(value) => format!("{name} {}", self.operand(value, ty)),
                    Known::Letters(letters) => {
                        let length = self.program.letters[letters.0 as usize].len();
                        format!(
                            "{name} {{ ptr @letters{}, i64 {length}, i64 0 }}",
                            letters.0
                        )
                    }
                });
                let values = values.collect::<Vec<_>>().join(", ");
                let _ = writeln!(
                    self.globals,
                    "{table} = private unnamed_addr constant [{count} x {name}] [{values}]"
                );
                line!(
                    self,
                    "  {new} = call ptr @flowt_list_memory(i64 {count}, {size})"
                );
                self.list_header(*to, &new, count);
                line!(
                    self,
                    "  call void @llvm.memcpy.p0.p0.i64(ptr {new}, ptr {table}, i64 ptrtoint (ptr getelementptr ({name}, ptr null, i64 {count}) to i64), i1 false)"
                );
            }
            Instruction::ListCount { to, list } => {
                let place = self.count_place(*list);
                line!(self, "  %v{} = load i64, ptr {place}{HEADER}", to.0);
            }
            Instruction::ListAdd { to, list } => self.list_add(*to, *list),
            Instruction::ListClose { list, item } => line!(
                self,
                "  call void @flowt_list_close(ptr %s{}, ptr %s{}, {})",
                list.0,
                item.0,
                self.item_size(*list)
            ),
            Instruction::Copy { to, from } => {
                let values = format!("ptr %s{}, ptr %s{}", to.0, from.0);
                let call = self.action(Action::Copy, *to, &values);
                line!(self, "  {call}");
            }
            Instruction::Move { to, from } => line!(
                self,
                "  call void @llvm.memcpy.p0.p0.i64(ptr %s{}, ptr %s{}, {}, i1 false)",
                to.0,
                from.0,
                size(self.types, self.slot_type(*to))
            ),
            Instruction::Free { slot } => {
                let call = self.action(Action::Free, *slot, &format!("ptr %s{}", slot.0));
                line!(self, "  {call}");
            }
            Instruction::Print { pieces } => {
                self.pieces(pieces, "print", "");
                line!(self, "  call void @flowt_print_end()");
            }
        }
    }

    fn slot_type(&self, slot: Slot) -> TypeId {
        self.function.slots[slot.0 as usize].ty
    }

    fn action(&mut self, what: Action, slot: Slot, values: &str) -> String {
        action(what, self.slot_type(slot), values, self.types, self.helpers)
    }

    // Lists

    fn item_type(&self, list: Slot) -> TypeId {
        let item = self.types.item(self.slot_type(list));
        item.expect("only lists have items")
    }

    fn item_size(&self, list: Slot) -> String {
        size(self.types, self.item_type(list))
    }

    /// Fills in a new list. That is written out here, so that LLVM knows how many
    /// items there are.
    fn list_header(&mut self, to: Slot, items: &str, count: usize) {
        // The leak checker has to find it, even if the program stops before
        // anything reads it.
        let keep = if self.options.sanitize.is_some() {
            "volatile "
        } else {
            ""
        };
        line!(self, "  store {keep}ptr {items}, ptr %s{}{HEADER}", to.0);
        for place in [self.count_place(to), self.room_place(to)] {
            line!(self, "  store i64 {count}, ptr {place}{HEADER}");
        }
    }

    /// Where a list keeps how many items it has.
    fn count_place(&mut self, list: Slot) -> String {
        self.header_place(list, 1)
    }

    /// Where a list keeps how many items it has memory for.
    fn room_place(&mut self, list: Slot) -> String {
        self.header_place(list, 2)
    }

    fn header_place(&mut self, list: Slot, part: u32) -> String {
        let place = self.extra();
        line!(
            self,
            "  {place} = getelementptr inbounds %List, ptr %s{}, i32 0, i32 {part}",
            list.0
        );
        place
    }

    fn item(
        &mut self,
        to: Slot,
        list: Slot,
        position: &Operand,
        position_ty: TypeId,
        outside: Option<StopId>,
    ) {
        let position = self.widened(position, position_ty);
        if let Some(stop) = outside {
            let place = self.count_place(list);
            let count = self.extra();
            line!(self, "  {count} = load i64, ptr {place}{HEADER}");
            // Seen as unsigned, a negative position is a very large one.
            let is_outside = self.extra();
            line!(self, "  {is_outside} = icmp uge i64 {position}, {count}");
            self.branch_to_stop(&is_outside, stop, &format!("inside{}", stop.0));
            let has_sign = self.is_signed(position_ty);
            self.stops.push(NeededStop {
                id: stop,
                item: Some((position.clone(), has_sign, count)),
            });
        }
        let items = self.extra();
        line!(self, "  {items} = load ptr, ptr %s{}{HEADER}", list.0);
        line!(
            self,
            "  %s{} = getelementptr inbounds {}, ptr {items}, i64 {position}",
            to.0,
            self.ty(self.item_type(list))
        );
    }

    fn list_add(&mut self, to: Slot, list: Slot) {
        let (to, item) = (to.0, self.ty(self.item_type(list)));
        let count_place = self.count_place(list);
        let count = self.extra();
        line!(self, "  {count} = load i64, ptr {count_place}{HEADER}");
        let room_place = self.room_place(list);
        let (room, full) = (self.extra(), self.extra());
        line!(self, "  {room} = load i64, ptr {room_place}{HEADER}");
        line!(self, "  {full} = icmp eq i64 {count}, {room}");
        line!(self, "  br i1 {full}, label %grow{to}, label %ready{to}");
        line!(self, "grow{to}:");
        let size = self.item_size(list);
        line!(
            self,
            "  call void @flowt_list_grow(ptr %s{}, {size})",
            list.0
        );
        line!(self, "  br label %ready{to}");
        line!(self, "ready{to}:");
        let (items, more) = (self.extra(), self.extra());
        line!(self, "  {items} = load ptr, ptr %s{}{HEADER}", list.0);
        line!(self, "  {more} = add nuw nsw i64 {count}, 1");
        line!(self, "  store i64 {more}, ptr {count_place}{HEADER}");
        line!(
            self,
            "  %s{to} = getelementptr inbounds {item}, ptr {items}, i64 {count}"
        );
    }

    // Conversions

    fn convert(
        &mut self,
        Value(to): Value,
        ty: TypeId,
        from: &Operand,
        from_ty: TypeId,
        too_large: Option<StopId>,
    ) {
        let (whole, from_whole) = (self.types.range(ty), self.types.range(from_ty));
        let (Some((low, high)), Some((from_low, from_high))) = (whole, from_whole) else {
            match (whole, from_whole) {
                (None, Some(_)) => self.whole_to_decimal(to, ty, from, from_ty),
                (Some(range), None) => {
                    self.decimal_to_whole(to, ty, from, from_ty, range, too_large)
                }
                _ => self.resize_decimal(to, ty, from, from_ty, too_large),
            }
            return;
        };

        // Compare in the type it comes from, where both limits exist.
        let from_name = self.ty(from_ty);
        let value = self.operand(from, from_ty);
        if too_large.is_some() || self.options.sanitize.is_some() {
            let mut outside = Vec::new();
            for (limit, is_past, compare) in [
                (low, from_low < low, Compare::Less),
                (high, from_high > high, Compare::Greater),
            ] {
                if is_past {
                    let past = self.extra();
                    let compare = comparison(self.types, compare, from_ty);
                    let limit = self.operand(&Operand::Whole(limit), from_ty);
                    line!(self, "  {past} = {compare} {from_name} {value}, {limit}");
                    outside.push(past);
                }
            }
            if !outside.is_empty() {
                let condition = self.either(&outside);
                self.stop_or_trap(&condition, too_large, &format!("v{to}.fits"));
            }
        }
        let name = self.ty(ty);
        let bits = |ty| match self.types.get(ty) {
            Type::Whole { bits, .. } => bits,
            _ => unreachable!("both are whole numbers"),
        };
        let operation = match bits(ty).cmp(&bits(from_ty)) {
            Ordering::Less => "trunc",
            Ordering::Greater if self.is_signed(from_ty) => "sext",
            Ordering::Greater => "zext",
            // The same bits mean the same number, because it fits.
            Ordering::Equal => "bitcast",
        };
        line!(self, "  %v{to} = {operation} {from_name} {value} to {name}");
    }

    fn whole_to_decimal(&mut self, to: u32, ty: TypeId, from: &Operand, from_ty: TypeId) {
        let operation = match self.is_signed(from_ty) {
            true => "sitofp",
            false => "uitofp",
        };
        line!(
            self,
            "  %v{to} = {operation} {} {} to {}",
            self.ty(from_ty),
            self.operand(from, from_ty),
            self.ty(ty)
        );
    }

    /// Drops the part after the point.
    fn decimal_to_whole(
        &mut self,
        to: u32,
        ty: TypeId,
        from: &Operand,
        from_ty: TypeId,
        (low, high): (i128, i128),
        too_large: Option<StopId>,
    ) {
        let value = self.widened_decimal(from, from_ty);
        let stop = too_large.expect("not every decimal number fits");
        // Everything between these fits once the part after the point is gone.
        // One less than the lowest 64-bit number isn't a decimal of its own,
        // so that one is the limit itself. A nan is never between them.
        let below = (low - 1) as f64;
        let test = match below as i128 == low - 1 {
            true => "ogt",
            false => "oge",
        };
        let above = (high + 1) as f64;
        let (over_low, under_high, fits, outside) =
            (self.extra(), self.extra(), self.extra(), self.extra());
        line!(
            self,
            "  {over_low} = fcmp {test} double {value}, 0x{:016X}",
            below.to_bits()
        );
        line!(
            self,
            "  {under_high} = fcmp olt double {value}, 0x{:016X}",
            above.to_bits()
        );
        line!(self, "  {fits} = and i1 {over_low}, {under_high}");
        line!(self, "  {outside} = xor i1 {fits}, true");
        self.stop_if(&outside, stop, &format!("v{to}.fits"));
        let operation = match self.is_signed(ty) {
            true => "fptosi",
            false => "fptoui",
        };
        line!(
            self,
            "  %v{to} = {operation} double {value} to {}",
            self.ty(ty)
        );
    }

    /// Between the two sizes of decimal numbers.
    fn resize_decimal(
        &mut self,
        to: u32,
        ty: TypeId,
        from: &Operand,
        from_ty: TypeId,
        too_large: Option<StopId>,
    ) {
        let value = self.operand(from, from_ty);
        let (name, from_name) = (self.ty(ty), self.ty(from_ty));
        let Some(stop) = too_large else {
            line!(self, "  %v{to} = fpext {from_name} {value} to {name}");
            return;
        };
        line!(self, "  %v{to} = fptrunc {from_name} {value} to {name}");
        // It became infinity, and wasn't already.
        let infinity = f64::INFINITY.to_bits();
        let mut sizes = Vec::new();
        for (value, name) in [(value, from_name), (format!("%v{to}"), name)] {
            let bits = if name == "float" { 32 } else { 64 };
            let intrinsic = format!("{name} @llvm.fabs.f{bits}");
            self.intrinsics.insert(format!("{intrinsic}({name})"));
            let (size, infinite) = (self.extra(), self.extra());
            line!(self, "  {size} = call {intrinsic}({name} {value})");
            line!(
                self,
                "  {infinite} = fcmp oeq {name} {size}, 0x{infinity:016X}"
            );
            sizes.push(infinite);
        }
        let became = self.extra();
        line!(self, "  {became} = xor i1 {}, {}", sizes[0], sizes[1]);
        self.stop_if(&became, stop, &format!("v{to}.fits"));
    }

    /// Whether one of these conditions holds.
    fn either(&mut self, conditions: &[String]) -> String {
        match conditions {
            [one] => one.clone(),
            [one, other] => {
                let to = self.extra();
                line!(self, "  {to} = or i1 {one}, {other}");
                to
            }
            _ => unreachable!("a number is too low or too high"),
        }
    }

    /// Before a call that may lead back to this function: stops if there isn't
    /// much room left. Most calls of a function that calls itself return before
    /// they get here, and those are as fast as any others.
    fn check_room(&mut self) {
        let Some(stop) = self.function.checks_room else {
            return;
        };
        let [limit, full, room] = [(); 3].map(|()| self.extra());
        // The memory checker can keep what is on the stack somewhere else.
        // Asking for the address of the frame makes LLVM set one up for every
        // call, also for those that return right away.
        let here = match self.options.sanitize {
            None => "%here".to_string(),
            Some(_) => {
                self.intrinsics
                    .insert("ptr @llvm.frameaddress.p0(i32 immarg)".into());
                let frame = self.extra();
                line!(self, "  {frame} = call ptr @llvm.frameaddress.p0(i32 0)");
                frame
            }
        };
        // The limit is there before the program starts and never changes.
        line!(
            self,
            "  {limit} = load ptr, ptr @flowt_stack_limit, !invariant.load !{{}}"
        );
        line!(self, "  {full} = icmp ult ptr {here}, {limit}");
        let is_new = self.stops.iter().all(|needed| needed.id != stop);
        if is_new {
            self.stops.push(NeededStop {
                id: stop,
                item: None,
            });
        }
        self.branch_to_stop(&full, stop, &room[1..]);
    }

    fn call(&mut self, to: Option<Value>, into: &[Slot], at: usize, arguments: &[Argument]) {
        let function = &self.program.functions[at];
        if function.cycle == self.function.cycle {
            self.check_room();
        }
        let result = self.ty(function.result);
        let (_, name) = self.name(at);
        let passed = self.passed("", into, arguments);
        let to = to.map_or(String::new(), |to| format!("%v{} = ", to.0));
        // LLVM would turn some recursion into loops, and a loop never runs out
        // of room. Endless recursion has to stop, so it may not do that here.
        let keep = if function.checks_room.is_some() {
            "notail "
        } else {
            ""
        };
        line!(self, "  {to}{keep}call {result} {name}({passed})");
    }

    /// Calls a function in C that knows nothing about Flowt.
    fn call_c(
        &mut self,
        to: Option<(Value, TypeId)>,
        into: Option<Slot>,
        function: &str,
        arguments: &[Argument],
    ) {
        self.check_room();
        let mut types = Vec::new();
        let mut passed = Vec::new();
        let mut copies = Vec::new();
        for argument in arguments {
            let (ty, value) = match argument {
                Argument::Value(value, ty) => (self.taken(*ty), self.operand(value, *ty)),
                Argument::Place(slot) => {
                    ("ptr".to_string(), self.pointer_for_c(*slot, &mut copies))
                }
                Argument::Type { .. } => unreachable!("only the runtime gets types"),
            };
            passed.push(format!("{ty} {value}"));
            types.push(ty);
        }
        let result = match (to, into) {
            (Some((_, ty)), _) => self.ty(ty),
            (None, Some(_)) => "ptr".into(),
            (None, None) => "void".into(),
        };
        self.intrinsics
            .insert(format!("{result} @{function}({})", types.join(", ")));
        let back = match (to, into) {
            (Some((to, _)), _) => format!("%v{}", to.0),
            (None, Some(_)) => self.extra(),
            (None, None) => String::new(),
        };
        let start = if back.is_empty() { "" } else { " = " };
        let passed = passed.join(", ");
        // An answer of a web site can't be left while C is in the middle of
        // something.
        if self.is_guarded {
            self.intrinsics.insert("void @flowt_c_enter()".into());
            self.intrinsics.insert("void @flowt_c_leave()".into());
            line!(self, "  call void @flowt_c_enter()");
        }
        line!(self, "  {back}{start}call {result} @{function}({passed})");
        if self.is_guarded {
            line!(self, "  call void @flowt_c_leave()");
        }
        if let Some(into) = into {
            self.pointer_from_c(&back, into);
        }
        for copy in copies {
            line!(self, "  call void @flowt_c_free(ptr {copy})");
        }
    }

    /// What C gets for a value that Flowt keeps in a place. Copies have to be
    /// freed after the call.
    fn pointer_for_c(&mut self, slot: Slot, copies: &mut Vec<String>) -> String {
        let ty = self.slot_type(slot);
        let place = format!("%s{}", slot.0);
        match self.types.get(ty) {
            Type::Text => {
                self.intrinsics.insert("ptr @flowt_c_text(ptr)".into());
                self.intrinsics.insert("void @flowt_c_free(ptr)".into());
                let copy = self.extra();
                line!(self, "  {copy} = call ptr @flowt_c_text(ptr {place})");
                copies.push(copy.clone());
                copy
            }
            Type::List(_) => {
                let items = self.extra();
                line!(self, "  {items} = load ptr, ptr {place}");
                items
            }
            Type::Maybe(_) => {
                let [there, inner, value, pointer] = [(); 4].map(|()| self.extra());
                let ty = self.ty(ty);
                line!(self, "  {there} = load i1, ptr {place}");
                line!(
                    self,
                    "  {inner} = getelementptr inbounds {ty}, ptr {place}, i32 0, i32 1"
                );
                if self.types.present(self.slot_type(slot)) == Types::TEXT {
                    let function = "ptr @flowt_c_text_if_any(i1 zeroext, ptr)";
                    self.intrinsics.insert(function.into());
                    self.intrinsics.insert("void @flowt_c_free(ptr)".into());
                    line!(
                        self,
                        "  {pointer} = call ptr @flowt_c_text_if_any(i1 zeroext {there}, ptr {inner})"
                    );
                    copies.push(pointer.clone());
                    return pointer;
                }
                line!(self, "  {value} = load ptr, ptr {inner}");
                line!(
                    self,
                    "  {pointer} = select i1 {there}, ptr {value}, ptr null"
                );
                pointer
            }
            // A thing looks the same to both of them.
            _ => place,
        }
    }

    /// Keeps a text, or something that may be missing, from C.
    fn pointer_from_c(&mut self, pointer: &str, into: Slot) {
        let ty = self.slot_type(into);
        let mut place = format!("%s{}", into.0);
        if self.types.inside(ty).is_some() {
            let [there, inner] = [(); 2].map(|()| self.extra());
            line!(self, "  {there} = icmp ne ptr {pointer}, null");
            line!(self, "  store i1 {there}, ptr {place}");
            line!(
                self,
                "  {inner} = getelementptr inbounds {}, ptr {place}, i32 0, i32 1",
                self.ty(ty)
            );
            place = inner;
        }
        if self.types.present(ty) == Types::TEXT {
            self.intrinsics
                .insert("void @flowt_c_text_back(ptr, ptr)".into());
            line!(
                self,
                "  call void @flowt_c_text_back(ptr {place}, ptr {pointer})"
            );
        } else {
            line!(self, "  store ptr {pointer}, ptr {place}");
        }
    }

    /// The type of what the rounds of a parallel loop share: the arguments, and
    /// the number of the first round.
    fn context(&self, instruction: &Instruction) -> String {
        let Instruction::Parallel { ty, arguments, .. } = instruction else {
            unreachable!("only parallel loops have one");
        };
        let mut types: Vec<String> = (arguments.iter())
            .map(|argument| match argument {
                Argument::Value(_, ty) => self.ty(*ty),
                _ => "ptr".into(),
            })
            .collect();
        types.push(self.ty(*ty));
        format!("{{ {} }}", types.join(", "))
    }

    /// Hands the runtime a function that does one round.
    fn parallel(&mut self, instruction: &Instruction) {
        let context = self.context(instruction);
        let Instruction::Parallel {
            number,
            function,
            first,
            last,
            ty,
            arguments,
            added,
        } = instruction
        else {
            unreachable!("the caller checked");
        };
        let (_, name) = self.name(function.0 as usize);
        let type_name = self.ty(*ty);
        let mut round = String::new();
        let mut passed = Vec::new();
        let values = arguments.iter().map(|argument| match argument {
            Argument::Value(value, ty) => (self.ty(*ty), self.operand(value, *ty)),
            Argument::Place(slot) => ("ptr".to_string(), format!("%s{}", slot.0)),
            Argument::Type { .. } => unreachable!("only functions in C get types"),
        });
        let mut extensions: Vec<&str> = (arguments.iter())
            .map(|argument| match argument {
                Argument::Value(_, ty) => extension(self.types, *ty),
                _ => "",
            })
            .collect();
        extensions.push("");
        let start = self.operand(first, *ty);
        let values: Vec<(String, String)> = values.chain([(type_name.clone(), start)]).collect();
        for (at, (value_type, value)) in values.iter().enumerate() {
            let place = self.extra();
            line!(
                self,
                "  {place} = getelementptr inbounds {context}, ptr %context{number}, i32 0, i32 {at}"
            );
            line!(self, "  store {value_type} {value}, ptr {place}");
            let _ = writeln!(
                round,
                "  %p{at} = getelementptr inbounds {context}, ptr %context, i32 0, i32 {at}\n  %a{at} = load {value_type}, ptr %p{at}"
            );
            passed.push(format!("{value_type}{} %a{at}", extensions[at]));
        }
        passed.pop();
        for (at, slot) in added.iter().enumerate() {
            let size = self.item_size(*slot);
            let place = self.extra();
            line!(
                self,
                "  {place} = getelementptr inbounds {{ ptr, i64 }}, ptr %added{number}, i64 {at}"
            );
            line!(self, "  store ptr %s{}, ptr {place}", slot.0);
            let place = self.extra();
            line!(
                self,
                "  {place} = getelementptr inbounds {{ ptr, i64 }}, ptr %added{number}, i64 {at}, i32 1"
            );
            line!(self, "  store {size}, ptr {place}");
            let _ = writeln!(
                round,
                "  %l{at} = getelementptr inbounds %List, ptr %parts, i64 {at}"
            );
            passed.push(format!("ptr %l{at}"));
        }

        // The runtime counts the rounds from 0.
        let from = match self.types.get(*ty) {
            Type::Whole { bits: 64, .. } => "%round".to_string(),
            _ => {
                let _ = writeln!(round, "  %small = trunc i64 %round to {type_name}");
                "%small".into()
            }
        };
        let _ = writeln!(
            round,
            "  %number = add {type_name} %a{}, {from}",
            arguments.len()
        );
        passed.push(format!("{} %number", self.taken(*ty)));
        let sanitize = sanitize(self.options);
        let _ = writeln!(
            self.globals,
            "\ndefine internal void @round{number}(ptr %context, ptr %parts, i64 %round) nounwind{sanitize} {{\n{round}  call void {name}({})\n  ret void\n}}\n",
            passed.join(", ")
        );

        let (low, high) = (self.widened(first, *ty), self.widened(last, *ty));
        let [none, less, count, rounds] = [(); 4].map(|()| self.extra());
        let sign = if self.is_signed(*ty) { 's' } else { 'u' };
        line!(self, "  {none} = icmp {sign}gt i64 {low}, {high}");
        line!(self, "  {less} = sub i64 {high}, {low}");
        line!(self, "  {count} = add i64 {less}, 1");
        line!(self, "  {rounds} = select i1 {none}, i64 0, i64 {count}");
        self.intrinsics
            .insert("void @flowt_parallel(i64, ptr, ptr, i64, ptr)".into());
        line!(
            self,
            "  call void @flowt_parallel(i64 {rounds}, ptr @round{number}, ptr %context{number}, i64 {}, ptr %added{number})",
            added.len()
        );
    }

    /// What goes between the parentheses of a call.
    fn passed(&mut self, function: &str, into: &[Slot], arguments: &[Argument]) -> String {
        let into = into.iter().map(|slot| format!("ptr %s{}", slot.0));
        let arguments = arguments.iter().map(|argument| match argument {
            Argument::Value(value, ty) => {
                format!("{} {}", self.taken(*ty), self.operand(value, *ty))
            }
            Argument::Place(slot) => format!("ptr %s{}", slot.0),
            Argument::Type { ty, .. }
                if function.starts_with("flowt_json_")
                    || function.starts_with("flowt_database_") =>
            {
                let described = helper(Action::Describe, *ty, self.helpers);
                format!("{}, ptr {described}", size(self.types, *ty))
            }
            Argument::Type { ty, compares } => {
                let order = match compares {
                    true => helper(Action::Order, *ty, self.helpers),
                    false => "null".into(),
                };
                format!("{}, ptr {order}", size(self.types, *ty))
            }
        });
        into.chain(arguments).collect::<Vec<_>>().join(", ")
    }

    /// The constant for a map or a set, which has to be written then.
    fn map_kind(&mut self, map: Slot) -> String {
        let ty = self.slot_type(map);
        self.helpers.insert((Action::Hash, ty));
        map_kind(ty)
    }

    /// Hands each piece to the runtime function `flowt_<action>_<kind>`.
    fn pieces(&mut self, pieces: &[Piece], action: &str, first: &str) {
        for piece in pieces {
            let (kind, value) = match piece {
                Piece::Parts(slot) => {
                    let values = format!("{first}ptr %s{}", slot.0);
                    let call = self.action(Action::Show, *slot, &values);
                    line!(self, "  {call}");
                    continue;
                }
                Piece::Letters(letters) => {
                    let length = self.program.letters[letters.0 as usize].len();
                    (
                        "letters",
                        format!("ptr @letters{}, i64 {length}", letters.0),
                    )
                }
                Piece::Text(slot) => ("text", format!("ptr %s{}", slot.0)),
                Piece::Rounded(value, ty, decimals) => {
                    let value = self.widened_decimal(value, *ty);
                    let small = self.is_float32(*ty);
                    let value = format!("double {value}, i1 zeroext {small}, i64 {decimals}");
                    ("rounded", value)
                }
                Piece::Value(value, ty) if self.types.is_whole(*ty) => {
                    let value = self.widened(value, *ty);
                    let has_sign = self.is_signed(*ty);
                    ("whole", format!("i64 {value}, i1 zeroext {has_sign}"))
                }
                Piece::Value(value, ty) if self.types.is_decimal(*ty) => {
                    let value = self.widened_decimal(value, *ty);
                    let small = self.is_float32(*ty);
                    ("decimal", format!("double {value}, i1 zeroext {small}"))
                }
                Piece::Value(value, ty) => {
                    ("bool", format!("i1 zeroext {}", self.operand(value, *ty)))
                }
            };
            line!(self, "  call void @flowt_{action}_{kind}({first}{value})");
        }
    }

    /// `+`, `-` and `*`.
    fn add_subtract_multiply(&mut self, math: &WholeMath) {
        let WholeMath {
            to, left, right, ..
        } = math;
        let signed = self.is_signed(math.ty);
        let operation = match math.math {
            Math::Add => "add",
            Math::Subtract => "sub",
            _ => "mul",
        };
        let ty = self.ty(math.ty);
        if math.overflow.is_none() && self.options.sanitize.is_none() {
            let wrap = match signed {
                true if math.never_negative && math.math != Math::Subtract => "nuw nsw",
                true => "nsw",
                false => "nuw",
            };
            line!(self, "  %v{to} = {operation} {wrap} {ty} {left}, {right}");
            return;
        }
        let sign = if signed { 's' } else { 'u' };
        let intrinsic = format!("{{ {ty}, i1 }} @llvm.{sign}{operation}.with.overflow.{ty}");
        self.intrinsics.insert(format!("{intrinsic}({ty}, {ty})"));
        line!(
            self,
            "  %v{to}.both = call {intrinsic}({ty} {left}, {ty} {right})"
        );
        line!(
            self,
            "  %v{to} = extractvalue {{ {ty}, i1 }} %v{to}.both, 0"
        );
        line!(
            self,
            "  %v{to}.over = extractvalue {{ {ty}, i1 }} %v{to}.both, 1"
        );
        self.stop_or_trap(
            &format!("%v{to}.over"),
            math.overflow,
            &format!("v{to}.fits"),
        );
    }

    /// `//` and `%`.
    fn divide(&mut self, math: &WholeMath, zero: Option<StopId>) {
        let WholeMath {
            to, left, right, ..
        } = math;
        let is_remainder = math.math == Math::Remainder;
        let (lowest, _) = self.types.range(math.ty).expect("it is a whole number");
        let ty = self.ty(math.ty);
        if zero.is_some() || self.options.sanitize.is_some() {
            line!(self, "  %v{to}.zero = icmp eq {ty} {right}, 0");
            self.stop_or_trap(&format!("%v{to}.zero"), zero, &format!("v{to}.divides"));
        }
        if math.never_negative || !self.is_signed(math.ty) {
            let operation = if is_remainder { "urem" } else { "udiv" };
            line!(self, "  %v{to} = {operation} {ty} {left}, {right}");
            return;
        }
        if is_remainder {
            // Dividing by -1 leaves nothing over, but the machine's
            // instruction can fail on it. Dividing by 1 gives the same.
            line!(self, "  %v{to}.negates = icmp eq {ty} {right}, -1");
            line!(
                self,
                "  %v{to}.by = select i1 %v{to}.negates, {ty} 1, {ty} {right}"
            );
            line!(self, "  %v{to} = srem {ty} {left}, %v{to}.by");
            return;
        }
        if math.overflow.is_some() || self.options.sanitize.is_some() {
            line!(self, "  %v{to}.negates = icmp eq {ty} {right}, -1");
            line!(self, "  %v{to}.lowest = icmp eq {ty} {left}, {lowest}");
            line!(self, "  %v{to}.over = and i1 %v{to}.negates, %v{to}.lowest");
            self.stop_or_trap(
                &format!("%v{to}.over"),
                math.overflow,
                &format!("v{to}.fits"),
            );
        }
        line!(self, "  %v{to} = sdiv {ty} {left}, {right}");
    }

    /// Stops when the condition holds. The range analysis removed the stop if
    /// that can't happen, and in a sanitized build a trap makes sure of it.
    fn stop_or_trap(&mut self, condition: &str, stop: Option<StopId>, go_on: &str) {
        match stop {
            Some(stop) => self.stop_if(condition, stop, go_on),
            None => self.trap_when(condition, go_on),
        }
    }

    fn trap_when(&mut self, condition: &str, go_on: &str) {
        self.traps = true;
        self.intrinsics.insert("void @llvm.trap()".into());
        line!(self, "  br i1 {condition}, label %trap, label %{go_on}");
        line!(self, "{go_on}:");
    }
}
