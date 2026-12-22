//! Writes the optimizer IR as textual LLVM IR.
//!
//! This is the only stage that knows how values look on the machine. The
//! functions it calls are in `runtime/flowt.c`.

use std::collections::BTreeSet;
use std::fmt::Write;

use crate::ast::{Compare, Math};
use crate::diagnostic::{Code, Diagnostic, Format};
use crate::ir::*;
use crate::source::Sources;
use crate::types::{Type, TypeId, Types};

pub struct Options {
    /// How a program that stops writes its error.
    pub format: Format,
    /// Mark functions for AddressSanitizer.
    pub sanitize: bool,
}

const RUNTIME: &str = "\
%Text = type { ptr, i64, i64 }

@flowt_stack_limit = external global ptr

declare void @flowt_stop(ptr, i64) cold noreturn nounwind
declare void @flowt_print_letters(ptr, i64) nounwind
declare void @flowt_print_text(ptr) nounwind
declare void @flowt_print_whole(i64) nounwind
declare void @flowt_print_decimal(double) nounwind
declare void @flowt_print_rounded(double, i64) nounwind
declare void @flowt_print_bool(i1 zeroext) nounwind
declare void @flowt_print_end() nounwind
declare void @flowt_text_start(ptr) nounwind
declare void @flowt_text_add_letters(ptr, ptr, i64) nounwind
declare void @flowt_text_add_text(ptr, ptr) nounwind
declare void @flowt_text_add_whole(ptr, i64) nounwind
declare void @flowt_text_add_decimal(ptr, double) nounwind
declare void @flowt_text_add_rounded(ptr, double, i64) nounwind
declare void @flowt_text_add_bool(ptr, i1 zeroext) nounwind
declare void @flowt_text_copy(ptr, ptr) nounwind
declare void @flowt_text_free(ptr) nounwind
declare zeroext i1 @flowt_text_equal(ptr, ptr) nounwind
";

pub fn write(
    program: &Program,
    types: &Types,
    sources: &Sources,
    path: &str,
    options: &Options,
) -> String {
    let mut out = String::from(RUNTIME);
    out.push('\n');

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
    ] {
        let message = options.format.render_without_line(code, path, message);
        let _ = writeln!(
            out,
            "@flowt_{name}_message = constant {}\n@flowt_{name}_message_length = constant i64 {}",
            bytes(&message),
            message.len()
        );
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
    for (at, function) in program.functions.iter().enumerate() {
        Writer {
            program,
            at,
            function,
            types,
            sources,
            options,
            out: &mut functions,
            globals: &mut out,
            intrinsics: &mut intrinsics,
            stops: Vec::new(),
            moves: 0,
        }
        .function();
    }
    for intrinsic in intrinsics {
        let _ = writeln!(out, "declare {intrinsic}");
    }
    out + &functions
}

/// What a person sees when the program stops.
fn explain(stop: Stop, types: &Types, sources: &Sources) -> Diagnostic {
    match stop.reason {
        StopReason::Overflow(ty) => {
            let name = types.name(ty);
            let (low, high) = types.range(ty).expect("only whole numbers overflow");
            Diagnostic::new(
                Code::E0901,
                stop.span,
                format!(
                    "The answer doesn't fit in an {name}, so the program stopped. An {name} goes from {low} to {high}."
                ),
            )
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
    /// The stops this function needs a block for.
    stops: Vec<StopId>,
    /// How many moves this function has so far, to name each one.
    moves: u32,
}

macro_rules! line {
    ($writer:expr, $($arguments:tt)*) => {
        { let _ = writeln!($writer.out, $($arguments)*); }
    };
}

impl Writer<'_> {
    fn function(&mut self) {
        let function = self.function;
        let sanitize = if self.options.sanitize {
            " sanitize_address"
        } else {
            ""
        };
        let (scope, name) = self.name(self.at);
        let parameters: Vec<String> = function
            .result_slot
            .iter()
            .chain(&function.parameters)
            .map(|slot| match function.slots[slot.0 as usize].is_callers {
                true => format!("ptr %s{}", slot.0),
                false => format!("{} %p{}", self.ty(self.slot_type(*slot)), slot.0),
            })
            .collect();
        line!(
            self,
            "\ndefine {scope}{} {name}({}) nounwind{sanitize} {{\nentry:",
            self.result(function),
            parameters.join(", ")
        );
        for (at, slot) in function.slots.iter().enumerate() {
            if !slot.is_callers {
                line!(self, "  %s{at} = alloca {}", self.ty(slot.ty));
            }
        }
        for slot in &function.parameters {
            if !function.slots[slot.0 as usize].is_callers {
                let ty = self.ty(self.slot_type(*slot));
                line!(self, "  store {ty} %p{}, ptr %s{}", slot.0, slot.0);
            }
        }
        if let Some(stop) = function.checks_room {
            self.intrinsics
                .insert("ptr @llvm.frameaddress.p0(i32 immarg)".into());
            line!(self, "  %frame = call ptr @llvm.frameaddress.p0(i32 0)");
            line!(self, "  %limit = load ptr, ptr @flowt_stack_limit");
            line!(self, "  %full = icmp ult ptr %frame, %limit");
            self.stop_if("%full", stop, "room");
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
        for StopId(id) in std::mem::take(&mut self.stops) {
            let stop = self.program.stops[id as usize];
            let message = explain(stop, self.types, self.sources);
            let message = self.options.format.render(&message, self.sources);
            let length = message.len();
            line!(self, "stop{id}:");
            line!(self, "  call void @flowt_stop(ptr @stop{id}, i64 {length})");
            line!(self, "  unreachable");
            let _ = writeln!(
                self.globals,
                "@stop{id} = private unnamed_addr constant {}",
                bytes(&message)
            );
        }
        line!(self, "}}");
    }

    /// How visible a function is, and its name. The runtime calls the first
    /// one, and nothing outside the program calls the others.
    fn name(&self, at: usize) -> (&'static str, String) {
        let name = &self.program.functions[at].name;
        match at {
            0 => ("", format!("@flowt_{name}")),
            _ => ("internal ", format!("@f{at}.{name}")),
        }
    }

    fn result(&self, function: &Function) -> String {
        match function.result_slot {
            Some(_) => "void".into(),
            None => self.ty(function.result),
        }
    }

    fn ty(&self, ty: TypeId) -> String {
        match self.types.get(ty) {
            Type::Whole { bits, .. } => format!("i{bits}"),
            Type::Decimal { bits: 32 } => "float".into(),
            Type::Decimal { .. } => "double".into(),
            Type::Bool => "i1".into(),
            Type::Text => "%Text".into(),
            Type::Nothing => "void".into(),
            Type::Unknown => unreachable!("programs with errors aren't built"),
        }
    }

    fn operand(&self, operand: &Operand, ty: TypeId) -> String {
        match operand {
            Operand::Value(value) => format!("%v{}", value.0),
            Operand::Whole(n) => n.to_string(),
            // LLVM writes both sizes as the bits of a double.
            Operand::Decimal(n) => match self.types.get(ty) {
                Type::Decimal { bits: 32 } => format!("0x{:016X}", f64::from(*n as f32).to_bits()),
                _ => format!("0x{:016X}", n.to_bits()),
            },
            Operand::Bool(value) => value.to_string(),
        }
    }

    fn is_signed(&self, ty: TypeId) -> bool {
        matches!(self.types.get(ty), Type::Whole { signed: true, .. })
    }

    /// Goes to the block for `stop` when `condition` holds.
    fn stop_if(&mut self, condition: &str, stop: StopId, go_on: &str) {
        self.stops.push(stop);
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
                line!(self, "  %v{} = load {ty}, ptr %s{}", to.0, from.0);
            }
            Instruction::Store { to, value } => {
                let ty = self.slot_type(*to);
                let value = self.operand(value, ty);
                line!(self, "  store {} {value}, ptr %s{}", self.ty(ty), to.0);
            }
            Instruction::WholeMath {
                to,
                math,
                ty,
                left,
                right,
                overflow,
                zero,
            } => {
                let left = self.operand(left, *ty);
                let right = self.operand(right, *ty);
                match zero {
                    Some(zero) => self.divide(*to, *math, *ty, &left, &right, *overflow, *zero),
                    None => self.checked(*to, *math, *ty, &left, &right, *overflow),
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
            Instruction::ToDecimal {
                to,
                ty,
                from,
                from_ty,
            } => {
                let operation = match self.is_signed(*from_ty) {
                    true => "sitofp",
                    false => "uitofp",
                };
                line!(
                    self,
                    "  %v{} = {operation} {} {} to {}",
                    to.0,
                    self.ty(*from_ty),
                    self.operand(from, *from_ty),
                    self.ty(*ty)
                );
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
                self.comparison(*compare, *ty),
                self.ty(*ty),
                self.operand(left, *ty),
                self.operand(right, *ty)
            ),
            Instruction::TextEqual { to, left, right } => line!(
                self,
                "  %v{} = call zeroext i1 @flowt_text_equal(ptr %s{}, ptr %s{})",
                to.0,
                left.0,
                right.0
            ),
            Instruction::Call {
                to,
                into,
                function,
                arguments,
            } => self.call(*to, *into, function.0 as usize, arguments),
            Instruction::TextLetters { to, letters } => {
                let length = self.program.letters[letters.0 as usize].len();
                line!(
                    self,
                    "  store %Text {{ ptr @letters{}, i64 {length}, i64 0 }}, ptr %s{}",
                    letters.0,
                    to.0
                );
            }
            Instruction::TextBuild { to, pieces } => {
                line!(self, "  call void @flowt_text_start(ptr %s{})", to.0);
                self.pieces(pieces, "text_add", &format!("ptr %s{}, ", to.0));
            }
            Instruction::TextCopy { to, from } => line!(
                self,
                "  call void @flowt_text_copy(ptr %s{}, ptr %s{})",
                to.0,
                from.0
            ),
            Instruction::Move { to, from } => {
                let ty = self.ty(self.slot_type(*to));
                let name = format!("%move{}", self.moves);
                self.moves += 1;
                line!(self, "  {name} = load {ty}, ptr %s{}", from.0);
                line!(self, "  store {ty} {name}, ptr %s{}", to.0);
            }
            Instruction::Free { slot } => {
                line!(self, "  call void @flowt_text_free(ptr %s{})", slot.0);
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

    fn call(&mut self, to: Option<Value>, into: Option<Slot>, at: usize, arguments: &[Argument]) {
        let function = &self.program.functions[at];
        let result = self.result(function);
        let (_, name) = self.name(at);
        let mut passed: Vec<String> = into
            .iter()
            .map(|slot| format!("ptr %s{}", slot.0))
            .collect();
        passed.extend(arguments.iter().map(|argument| match argument {
            Argument::Value(value, ty) => format!("{} {}", self.ty(*ty), self.operand(value, *ty)),
            Argument::Borrow(slot) => format!("ptr %s{}", slot.0),
        }));
        let to = to.map_or(String::new(), |to| format!("%v{} = ", to.0));
        // LLVM would turn some recursion into loops, and a loop never runs out
        // of room. Endless recursion has to stop, so it may not do that here.
        let keep = if function.checks_room.is_some() {
            "notail "
        } else {
            ""
        };
        line!(
            self,
            "  {to}{keep}call {result} {name}({})",
            passed.join(", ")
        );
    }

    /// Hands each piece to the runtime function `flowt_<action>_<kind>`.
    fn pieces(&mut self, pieces: &[Piece], action: &str, first: &str) {
        for piece in pieces {
            let (kind, value) = match piece {
                Piece::Letters(letters) => {
                    let length = self.program.letters[letters.0 as usize].len();
                    (
                        "letters",
                        format!("ptr @letters{}, i64 {length}", letters.0),
                    )
                }
                Piece::Text(slot) => ("text", format!("ptr %s{}", slot.0)),
                Piece::Rounded(value, decimals) => {
                    let value = self.operand(value, Types::FLOAT);
                    ("rounded", format!("double {value}, i64 {decimals}"))
                }
                Piece::Value(value, ty) => {
                    let value = self.operand(value, *ty);
                    match self.types.get(*ty) {
                        Type::Whole { .. } => ("whole", format!("i64 {value}")),
                        Type::Decimal { .. } => ("decimal", format!("double {value}")),
                        Type::Bool => ("bool", format!("i1 zeroext {value}")),
                        Type::Text | Type::Nothing | Type::Unknown => {
                            unreachable!("not a plain value")
                        }
                    }
                }
            };
            line!(self, "  call void @flowt_{action}_{kind}({first}{value})");
        }
    }

    fn comparison(&self, compare: Compare, ty: TypeId) -> String {
        if self.types.is_decimal(ty) {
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
        let sign = if self.is_signed(ty) { 's' } else { 'u' };
        match compare {
            Compare::Is => "icmp eq".into(),
            Compare::IsNot => "icmp ne".into(),
            Compare::Less => format!("icmp {sign}lt"),
            Compare::LessEqual => format!("icmp {sign}le"),
            Compare::Greater => format!("icmp {sign}gt"),
            Compare::GreaterEqual => format!("icmp {sign}ge"),
        }
    }

    /// `+`, `-` and `*`.
    fn checked(
        &mut self,
        Value(to): Value,
        math: Math,
        ty: TypeId,
        left: &str,
        right: &str,
        overflow: StopId,
    ) {
        let sign = if self.is_signed(ty) { 's' } else { 'u' };
        let operation = match math {
            Math::Add => "add",
            Math::Subtract => "sub",
            _ => "mul",
        };
        let ty = self.ty(ty);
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
        self.stop_if(&format!("%v{to}.over"), overflow, &format!("v{to}.fits"));
    }

    /// `//` and `%`.
    #[allow(clippy::too_many_arguments)]
    fn divide(
        &mut self,
        Value(to): Value,
        math: Math,
        ty: TypeId,
        left: &str,
        right: &str,
        overflow: StopId,
        zero: StopId,
    ) {
        let signed = self.is_signed(ty);
        let smallest = self.types.range(ty).map_or(0, |(low, _)| low);
        let ty = self.ty(ty);
        line!(self, "  %v{to}.zero = icmp eq {ty} {right}, 0");
        self.stop_if(&format!("%v{to}.zero"), zero, &format!("v{to}.divides"));
        if signed {
            line!(self, "  %v{to}.negates = icmp eq {ty} {right}, -1");
        }
        match (math, signed) {
            (Math::WholeDivide, true) => {
                line!(self, "  %v{to}.lowest = icmp eq {ty} {left}, {smallest}");
                line!(self, "  %v{to}.over = and i1 %v{to}.negates, %v{to}.lowest");
                self.stop_if(&format!("%v{to}.over"), overflow, &format!("v{to}.fits"));
                line!(self, "  %v{to} = sdiv {ty} {left}, {right}");
            }
            (Math::WholeDivide, false) => {
                line!(self, "  %v{to} = udiv {ty} {left}, {right}");
            }
            (_, true) => {
                // Dividing by -1 leaves nothing over, but the machine's
                // instruction can fail on it. Dividing by 1 gives the same.
                line!(
                    self,
                    "  %v{to}.by = select i1 %v{to}.negates, {ty} 1, {ty} {right}"
                );
                line!(self, "  %v{to} = srem {ty} {left}, %v{to}.by");
            }
            (_, false) => line!(self, "  %v{to} = urem {ty} {left}, {right}"),
        }
    }
}
