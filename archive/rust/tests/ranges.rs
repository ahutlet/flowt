//! Makes random programs full of whole-number math and runs their IR here,
//! step by step. Where the range analysis removed a check, the number has to
//! be one that the check would have let through. And a program has to do the
//! same with a second version of its loops as without it.
//!
//! `FLOWT_RANDOM` is how many programs to try, and `FLOWT_RANDOM_SEED` where
//! to start.

use std::cell::RefCell;
use std::env;
use std::rc::Rc;

use flowt::ast::{Compare, Math};
use flowt::diagnostic::Format;
use flowt::driver::Compiler;
use flowt::ir::*;
use flowt::source::SourceFile;
use flowt::types::{TypeId, Types};

struct Random(u64);

impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 11) % limit as u64) as usize
    }

    fn pick<'a>(&mut self, from: &[&'a str]) -> &'a str {
        from[self.below(from.len())]
    }
}

/// Numbers near which mistakes hide.
const NUMBERS: &[&str] = &[
    "0",
    "0",
    "1",
    "1",
    "2",
    "3",
    "5",
    "10",
    "-1",
    "-2",
    "-7",
    "100",
    "127",
    "255",
    "256",
    "-128",
    "65536",
    "3037000500",
    "1152921504606846976",
    "4611686018427387904",
    "-4611686018427387904",
    "9223372036854775806",
    "9223372036854775807",
    "-9223372036854775807",
];

/// How many of them are small.
const SMALL: usize = 12;
const FUNCTIONS: usize = 3;

/// What a function can do in place of returning a number.
#[derive(Clone, Copy, PartialEq)]
enum Ends {
    Always,
    Missing,
    Fails,
}

struct Generator {
    random: Random,
    out: String,
    functions: Vec<Ends>,
    /// The function that is being written.
    current: Option<Ends>,
    /// The loops around this place, each with its own name.
    loops: Vec<String>,
    names: usize,
    /// Mostly small numbers, so that the program gets further.
    calm: bool,
}

impl Generator {
    fn program(seed: u64) -> String {
        let mut generator = Generator {
            random: Random(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1),
            out: String::new(),
            functions: Vec::new(),
            current: None,
            loops: Vec::new(),
            names: 0,
            calm: seed.is_multiple_of(2),
        };
        for _ in 0..FUNCTIONS {
            let ends = [Ends::Always, Ends::Missing, Ends::Fails];
            let ends = ends[generator.random.below(ends.len())];
            generator.functions.push(ends);
        }
        for at in 0..FUNCTIONS {
            let ends = generator.functions[at];
            generator.current = Some(ends);
            let or = match ends {
                Ends::Always => "",
                Ends::Missing => " or nothing",
                Ends::Fails => " or fails",
            };
            generator.line(
                0,
                &format!("to f{at} of a: Int by b: Int into changing c: Int returns Int{or}"),
            );
            generator.line(1, "d = 0");
            generator.line(1, "e = [a, b, 3]");
            generator.line(1, "u: UInt8 = 200");
            generator.line(1, "m: Int or nothing = b");
            generator.statements(1, 3);
            generator.line(1, "print \"{d} {u} {e[0]} {m otherwise 0}\"");
            let result = match ends {
                Ends::Missing if generator.random.below(3) == 0 => "m".into(),
                _ => generator.number(2),
            };
            generator.line(1, &format!("return {result}"));
        }
        generator.current = None;
        for (name, value) in [("a", None), ("b", None), ("c", None), ("d", Some("0"))] {
            let value = value.unwrap_or_else(|| generator.written());
            generator.line(0, &format!("{name} = {value}"));
        }
        generator.line(0, "e = [a, b, 3]");
        generator.line(0, "u: UInt8 = 7");
        generator.line(0, "m: Int or nothing = nothing");
        generator.statements(0, 3);
        generator.line(0, "print \"{a} {b} {c} {d} {u} {e[1]} {m otherwise 0}\"");
        generator.out
    }

    fn line(&mut self, depth: usize, text: &str) {
        self.out += &"    ".repeat(depth);
        self.out += text;
        self.out.push('\n');
    }

    fn statements(&mut self, depth: usize, room: usize) {
        for _ in 0..1 + self.random.below(4) {
            self.statement(depth, room);
        }
    }

    fn statement(&mut self, depth: usize, room: usize) {
        // Parameters that aren't `changing` can't be stored into.
        let names: &[&str] = if self.current.is_some() {
            &["c", "d", "d"]
        } else {
            &["a", "b", "c", "d"]
        };
        let kind = if room == 0 { 0 } else { self.random.below(16) };
        match kind {
            0..=1 => {
                let to = self.random.pick(names);
                let value = self.number(2);
                self.line(depth, &format!("{to} = {value}"));
            }
            // This adds up when it is in a loop.
            2..=3 => {
                let to = self.random.pick(names);
                let value = self.number(1);
                let math = self.random.pick(&["+", "-", "*", "//"]);
                self.line(depth, &format!("{to} = {to} {math} ({value})"));
            }
            4 => {
                // A number that is written out has to fit already.
                let value = self.number(1);
                let math = self.random.pick(&["% 256", "% 100", "// 2", "+ 1"]);
                self.line(depth, &format!("u = UInt8 of ((d + ({value})) {math})"));
            }
            5 => {
                let place = match self.random.below(4) {
                    3 => self.name(),
                    0 => self.random.pick(&["0", "1", "2"]).into(),
                    1 => format!("(d + ({})) % 3", self.number(1)),
                    _ => format!("d + ({})", self.number(1)),
                };
                let value = self.number(1);
                match self.random.below(3) {
                    0 => self.line(depth, &format!("add ({value}) to changing e")),
                    _ => self.line(depth, &format!("e[{place}] = {value}")),
                }
            }
            6 | 7 => {
                let condition = self.condition(1);
                self.line(depth, &format!("if {condition}"));
                self.statements(depth + 1, room - 1);
                if !self.loops.is_empty() && self.random.below(4) == 0 {
                    let leave = self.random.pick(&["break", "continue"]);
                    self.line(depth + 1, leave);
                } else if self.random.below(2) == 0 {
                    self.line(depth, "else");
                    self.statements(depth + 1, room - 1);
                }
            }
            8 | 9 => {
                self.names += 1;
                let name = format!("i{}", self.names);
                let from = self.number(1);
                let to = match self.random.below(3) {
                    0 => self.number(1),
                    1 => "(count of e - 1)".into(),
                    _ => self.random.pick(&["3", "10", "300"]).into(),
                };
                self.line(depth, &format!("for {name} in {from} to {to}"));
                self.loops.push(name);
                self.statements(depth + 1, room - 1);
                self.loops.pop();
            }
            10 => {
                let condition = self.condition(1);
                self.line(depth, &format!("while {condition}"));
                self.loops.push("d".into());
                self.statements(depth + 1, room - 1);
                self.loops.pop();
            }
            11 | 12 => {
                let function = self.random.below(FUNCTIONS);
                let (first, second) = (self.number(1), self.number(1));
                let call = format!("f{function} of ({first}) by ({second}) into changing c");
                match self.functions[function] {
                    Ends::Always => self.line(depth, &format!("d = {call}")),
                    Ends::Missing if self.random.below(2) == 0 => {
                        self.line(depth, &format!("m = {call}"));
                    }
                    _ => {
                        let to = self.random.pick(&["d", "d", "m"]);
                        self.otherwise(depth, room, &format!("{to} = {call}"));
                    }
                }
            }
            13 => {
                let value = match self.random.below(3) {
                    0 => "nothing".into(),
                    _ => self.number(1),
                };
                self.line(depth, &format!("m = {value}"));
            }
            14 => self.otherwise(depth, room, "d = m"),
            _ => {
                let value = self.number(1);
                let condition = match self.random.below(4) {
                    0 => format!("m is {value}"),
                    1 => format!("m is not nothing and m < {value}"),
                    2 => format!("not (m is nothing or {value} >= m)"),
                    _ => "m is not nothing".into(),
                };
                let word = match self.random.below(4) {
                    0 => "while",
                    _ => "if",
                };
                self.line(depth, &format!("{word} {condition}"));
                self.line(depth + 1, "d = d + m");
                if word == "while" {
                    self.loops.push("d".into());
                }
                self.statements(depth + 1, room - 1);
                if word == "while" {
                    self.loops.pop();
                }
            }
        }
    }

    /// Ends a line with `otherwise` and something that fits there.
    fn otherwise(&mut self, depth: usize, room: usize, line: &str) {
        let mut ways = vec!["fail \"no number\""];
        match self.current {
            Some(Ends::Always) => ways = vec!["return d"],
            Some(Ends::Missing) => ways = vec!["return d", "return nothing"],
            Some(Ends::Fails) => ways.push("return d"),
            None => {}
        }
        if !self.loops.is_empty() {
            ways.extend(["break", "continue", "break", "continue"]);
        }
        let leave = self.random.pick(&ways);
        match self.random.below(4) {
            0 => self.line(depth, &format!("{line} otherwise {leave}")),
            1 => {
                self.line(depth, &format!("{line} otherwise"));
                self.statements(depth + 1, room - 1);
                self.line(depth + 1, leave);
            }
            _ => {
                let value = self.number(1);
                self.line(depth, &format!("{line} otherwise {value}"));
            }
        }
    }

    fn written(&mut self) -> &'static str {
        let small = self.calm && self.random.below(20) != 0;
        let count = if small { SMALL } else { NUMBERS.len() };
        NUMBERS[self.random.below(count)]
    }

    /// The name of a loop around this place, if there is one.
    fn name(&mut self) -> String {
        match self.loops.len() {
            0 => "d".into(),
            count => self.loops[self.random.below(count)].clone(),
        }
    }

    fn number(&mut self, room: usize) -> String {
        if room == 0 || self.random.below(4) == 0 {
            return match self.random.below(8) {
                0..=2 => self.written().into(),
                3 => self.name(),
                4 if self.random.below(3) == 0 => format!("e[{}]", self.name()),
                4 => self
                    .random
                    .pick(&["Int of u", "count of e", "e[0]", "e[2]"])
                    .into(),
                _ => self.random.pick(&["a", "b", "c", "d"]).into(),
            };
        }
        let (left, right) = (self.number(room - 1), self.number(room - 1));
        let math = self.random.pick(&["+", "+", "-", "-", "*", "//", "%", "%"]);
        format!("(({left}) {math} ({right}))")
    }

    fn condition(&mut self, room: usize) -> String {
        if room > 0 && self.random.below(3) == 0 {
            let (left, right) = (self.condition(0), self.condition(0));
            return match self.random.below(3) {
                0 => format!("({left}) and ({right})"),
                1 => format!("({left}) or ({right})"),
                _ => format!("not ({left})"),
            };
        }
        // A bare name on one side is what the analysis can learn from.
        let left = match self.random.below(4) {
            0 => self.number(1),
            _ => self.random.pick(&["a", "b", "c", "d", "Int of u"]).into(),
        };
        let right = self.number(1);
        let compare = self.random.pick(&["<", "<=", ">", ">=", "is", "is not"]);
        format!("{left} {compare} {right}")
    }
}

/// Why a program ended before its last line.
enum End {
    /// A check that is still there found something.
    Stopped,
    /// It ran for long enough.
    Enough,
    /// A removed check would have found something.
    Wrong(String),
}

type Items = Rc<RefCell<Vec<i128>>>;

/// What a slot holds.
#[derive(Clone)]
enum Holds {
    /// No value yet, or a text, which doesn't matter here.
    Nothing,
    Number(i128),
    /// A value that may be missing, and whether it is there.
    Maybe(bool, Option<i128>),
    /// What is in a slot that may have nothing.
    Inside(Rc<RefCell<Holds>>),
    List(Items),
    Item(Items, usize),
    /// A slot of the caller.
    Shared(Rc<RefCell<Holds>>),
}

struct Machine<'a> {
    program: &'a Program,
    types: &'a Types,
    steps: usize,
    /// How many times a check was missing, and how many times it was there.
    removed: usize,
    kept: usize,
    /// How many times a loop started in its version for small numbers, and how
    /// many times a number was too large for that.
    small: usize,
    large: usize,
    /// The numbers it printed, and then why it stopped.
    shown: Vec<String>,
}

/// Where a value is before something makes it.
const NOT_MADE: i128 = i128::MIN + 7;

type Place = Rc<RefCell<Holds>>;

fn read(place: &Place) -> Holds {
    match &*place.borrow() {
        Holds::Shared(place) => read(place),
        Holds::Item(items, at) => Holds::Number(items.borrow()[*at]),
        Holds::Inside(place) => match read(place) {
            Holds::Maybe(true, Some(number)) => Holds::Number(number),
            _ => panic!("nothing is there"),
        },
        other => other.clone(),
    }
}

fn number(place: &Place) -> i128 {
    match read(place) {
        Holds::Number(number) => number,
        _ => panic!("a slot should hold a number"),
    }
}

fn list(place: &Place) -> Items {
    match read(place) {
        Holds::List(items) => items,
        _ => panic!("a slot should hold a list"),
    }
}

fn write(place: &Place, value: Holds) {
    let shared = match (&*place.borrow(), &value) {
        (Holds::Shared(place), _) => Some(place.clone()),
        (Holds::Inside(place), value) => {
            let number = match value {
                Holds::Number(number) => Some(*number),
                _ => None,
            };
            write(place, Holds::Maybe(true, number));
            return;
        }
        (Holds::Item(items, at), Holds::Number(number)) => {
            items.borrow_mut()[*at] = *number;
            return;
        }
        _ => None,
    };
    match shared {
        Some(place) => write(&place, value),
        None => *place.borrow_mut() = value,
    }
}

impl Machine<'_> {
    /// `into` are the places for results that aren't values.
    fn call(
        &mut self,
        at: usize,
        into: Vec<Place>,
        given: Vec<Holds>,
        depth: usize,
    ) -> Result<i128, End> {
        if depth > 60 {
            return Err(End::Enough);
        }
        let function = &self.program.functions[at];
        let slots: Vec<Place> = function
            .slots
            .iter()
            .map(|_| Rc::new(RefCell::new(Holds::Nothing)))
            .collect();
        for ((slot, _), given) in function.parameters.iter().zip(given) {
            *slots[slot.0 as usize].borrow_mut() = given;
        }
        for (slot, place) in function.result_slots.iter().zip(&into) {
            *slots[slot.0 as usize].borrow_mut() = Holds::Shared(place.clone());
        }
        let mut values = vec![NOT_MADE; function.values as usize];
        let mut block = 0;
        loop {
            for instruction in &function.blocks[block].instructions {
                self.steps += 1;
                if self.steps > 20_000 {
                    return Err(End::Enough);
                }
                self.step(instruction, &slots, &mut values, depth)?;
            }
            block = match &function.blocks[block].end {
                flowt::ir::End::Jump(to) => to.0 as usize,
                flowt::ir::End::Branch { condition, yes, no } => match get(condition, &values) {
                    0 => no.0 as usize,
                    _ => yes.0 as usize,
                },
                flowt::ir::End::Return(Some(value)) => {
                    let value = get(value, &values);
                    if value != 0 && into.len() == 2 {
                        // It failed, so nobody may use the result.
                        write(&into[0], Holds::Nothing);
                    }
                    return Ok(value);
                }
                flowt::ir::End::Return(None) => return Ok(0),
                flowt::ir::End::Unreachable => panic!("this should never run"),
            };
        }
    }

    /// Whether to go on, for a check that may have been removed.
    fn check(&mut self, right: bool, stop: Option<StopId>, what: &str) -> Result<(), End> {
        match stop {
            Some(_) => self.kept += 1,
            None => self.removed += 1,
        }
        match (right, stop) {
            (true, _) => Ok(()),
            (false, Some(stop)) => {
                self.stopped(stop);
                Err(End::Stopped)
            }
            (false, None) => Err(End::Wrong(what.into())),
        }
    }

    fn stopped(&mut self, stop: StopId) {
        let Stop { reason, span } = self.program.stops[stop.0 as usize];
        self.shown.push(format!("{reason:?} at {span:?}"));
    }

    fn fits(&self, number: i128, ty: TypeId) -> bool {
        let (low, high) = self.types.range(ty).expect("it is a whole number");
        (low..=high).contains(&number)
    }

    fn step(
        &mut self,
        instruction: &Instruction,
        slots: &[Place],
        values: &mut [i128],
        depth: usize,
    ) -> Result<(), End> {
        let slot = |slot: &Slot| &slots[slot.0 as usize];
        match instruction {
            Instruction::Load { to, from } => values[to.0 as usize] = number(slot(from)),
            Instruction::Store { to, value } => {
                write(slot(to), Holds::Number(get(value, values)));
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
                let (left, right) = (get(left, values), get(right, values));
                let divides = matches!(math, Math::WholeDivide | Math::Remainder);
                if divides {
                    self.check(right != 0, *zero, &format!("{left} {math:?} {right}"))?;
                }
                let answer = match math {
                    Math::Add => left + right,
                    Math::Subtract => left - right,
                    Math::Multiply => left * right,
                    Math::WholeDivide => left / right,
                    Math::Remainder => left % right,
                    Math::Divide => panic!("`/` makes a decimal number"),
                };
                let fits = self.fits(answer, *ty);
                self.check(fits, *overflow, &format!("{left} {math:?} {right}"))?;
                if *never_negative && (left < 0 || right < 0) {
                    return Err(End::Wrong(format!("a side is negative: {left}, {right}")));
                }
                values[to.0 as usize] = answer;
            }
            Instruction::CountUp { to, ty, from } => {
                let answer = get(from, values) + 1;
                assert!(self.fits(answer, *ty), "a loop counted past the end");
                values[to.0 as usize] = answer;
            }
            Instruction::Not { to, from } => values[to.0 as usize] = 1 - get(from, values),
            Instruction::Convert {
                to,
                ty,
                from,
                too_large,
                ..
            } => {
                let from = get(from, values);
                let fits = self.fits(from, *ty);
                self.check(fits, *too_large, &format!("converting {from}"))?;
                values[to.0 as usize] = from;
            }
            Instruction::Compare {
                to,
                compare,
                left,
                right,
                ..
            } => {
                let (left, right) = (get(left, values), get(right, values));
                values[to.0 as usize] = i128::from(match compare {
                    Compare::Is => left == right,
                    Compare::IsNot => left != right,
                    Compare::Less => left < right,
                    Compare::LessEqual => left <= right,
                    Compare::Greater => left > right,
                    Compare::GreaterEqual => left >= right,
                });
            }
            Instruction::IsSmall { to, number, .. } => {
                let is_small =
                    (-flowt::ir::SMALL..=flowt::ir::SMALL).contains(&get(number, values));
                match is_small {
                    true => self.small += 1,
                    false => self.large += 1,
                }
                values[to.0 as usize] = i128::from(is_small);
            }
            Instruction::StopIf { condition, stop } => {
                if get(condition, values) != 0 {
                    self.stopped(*stop);
                    return Err(End::Stopped);
                }
            }
            Instruction::StopWith { stop, .. } => {
                self.stopped(*stop);
                return Err(End::Stopped);
            }
            Instruction::IsThere { to, maybe } => {
                let Holds::Maybe(is_there, _) = read(slot(maybe)) else {
                    panic!("a slot should say whether its value is there");
                };
                values[to.0 as usize] = i128::from(is_there);
            }
            Instruction::SetThere { maybe, there } => {
                write(slot(maybe), Holds::Maybe(*there, None));
            }
            Instruction::Inside { to, maybe } => {
                *slot(to).borrow_mut() = Holds::Inside(slot(maybe).clone());
            }
            Instruction::Equal { to, left, right } => {
                let sides = [left, right].map(|side| match read(slot(side)) {
                    Holds::Maybe(true, number) => number,
                    Holds::Maybe(false, _) => None,
                    _ => panic!("only what may be missing is compared like this"),
                });
                values[to.0 as usize] = i128::from(sides[0] == sides[1]);
            }
            Instruction::Call {
                to,
                into,
                function,
                arguments,
            } => {
                let into = into.iter().map(|place| slot(place).clone()).collect();
                let given = arguments.iter().map(|argument| match argument {
                    Argument::Value(value, _) => Holds::Number(get(value, values)),
                    Argument::Place(place) => Holds::Shared(slot(place).clone()),
                    Argument::Type { .. } => panic!("these programs don't call C"),
                });
                let given = given.collect();
                let result = self.call(function.0 as usize, into, given, depth + 1)?;
                if let Some(to) = to {
                    values[to.0 as usize] = result;
                }
            }
            Instruction::Item {
                to,
                list: from,
                position,
                outside,
                ..
            } => {
                let items = list(slot(from));
                let at = get(position, values);
                let count = items.borrow().len() as i128;
                if !(0..count).contains(&at) {
                    let outside = outside.expect("a wrong position needs its check");
                    self.stopped(outside);
                    return Err(End::Stopped);
                }
                *slot(to).borrow_mut() = Holds::Item(items, at as usize);
            }
            Instruction::ListMake { to, count } => {
                let items = Rc::new(RefCell::new(vec![0; *count]));
                write(slot(to), Holds::List(items));
            }
            Instruction::ListKnown { to, items } => {
                let items = items.iter().map(|item| match item {
                    Known::Value(value) => get(value, values),
                    Known::Letters(_) => 0,
                });
                let items = Rc::new(RefCell::new(items.collect()));
                write(slot(to), Holds::List(items));
            }
            Instruction::ListCount { to, list: from } => {
                values[to.0 as usize] = list(slot(from)).borrow().len() as i128;
            }
            Instruction::ListAdd { to, list: from } => {
                let items = list(slot(from));
                items.borrow_mut().push(0);
                let last = items.borrow().len() - 1;
                *slot(to).borrow_mut() = Holds::Item(items, last);
            }
            Instruction::Move { to, from } | Instruction::Copy { to, from } => {
                write(slot(to), read(slot(from)));
            }
            Instruction::Print { pieces } => {
                for piece in pieces {
                    if let Piece::Value(value, _) = piece {
                        self.shown.push(get(value, values).to_string());
                    }
                }
            }
            Instruction::Free { .. }
            | Instruction::TextLetters { .. }
            | Instruction::TextBuild { .. } => {}
            Instruction::DecimalMath { .. }
            | Instruction::Negate { .. }
            | Instruction::Root { .. }
            | Instruction::Field { .. }
            | Instruction::Apart { .. }
            | Instruction::FreeApart { .. }
            | Instruction::IsShape { .. }
            | Instruction::MapMake { .. }
            | Instruction::FunctionValue { .. }
            | Instruction::CallValue { .. }
            | Instruction::Parallel { .. }
            | Instruction::CallC { .. }
            | Instruction::Entry { .. }
            | Instruction::MapStore { .. }
            | Instruction::SetAdd { .. }
            | Instruction::SetRemove { .. }
            | Instruction::NextEntry { .. }
            | Instruction::SetShape { .. }
            | Instruction::Constant { .. }
            | Instruction::IsIn { .. }
            | Instruction::Order { .. }
            | Instruction::NextLetter { .. }
            | Instruction::TextAdd { .. }
            | Instruction::CallForeign { .. }
            | Instruction::ListClose { .. } => panic!("these programs don't have this"),
        }
        Ok(())
    }
}

fn get(operand: &Operand, values: &[i128]) -> i128 {
    match operand {
        Operand::Value(value) => {
            let value = values[value.0 as usize];
            assert!(value != NOT_MADE, "nothing made this value yet");
            value
        }
        Operand::Whole(number) => *number,
        Operand::Bool(value) => i128::from(*value),
        Operand::Decimal(_) => panic!("these programs have no decimal numbers"),
    }
}

fn setting(name: &str, usual: u64) -> u64 {
    match env::var(name) {
        Ok(value) => value.parse().expect("it should be a number"),
        Err(_) => usual,
    }
}

/// Reads a program, with or without a second version of its loops.
fn compiled(source: &str, splits_loops: bool) -> Result<Program, String> {
    let mut compiler = Compiler::new(Format::Person);
    compiler.splits_loops = splits_loops;
    let file = SourceFile::new("random.flowt".into(), source.into());
    let file = compiler.sources.add(file);
    let program = compiler.check_file(file);
    program.map_err(|mistakes| Format::Person.render(&mistakes[0], &compiler.sources))
}

fn run<'a>(program: &'a Program, types: &'a Types) -> (Machine<'a>, Result<i128, End>) {
    let mut machine = Machine {
        program,
        types,
        steps: 0,
        removed: 0,
        kept: 0,
        small: 0,
        large: 0,
        shown: Vec::new(),
    };
    let end = machine.call(0, Vec::new(), Vec::new(), 0);
    (machine, end)
}

#[test]
fn removed_checks_were_not_needed() {
    let programs = setting("FLOWT_RANDOM", 150) * 20;
    let first = setting("FLOWT_RANDOM_SEED", 1);
    let types = Types::built_in();
    let (mut removed, mut kept, mut small, mut large) = (0, 0, 0, 0);
    let (mut finished, mut stopped, mut enough, mut rejected) = (0, 0, 0, 0);
    for seed in first..first + programs {
        let source = Generator::program(seed);
        let program = match compiled(&source, true) {
            Ok(program) => program,
            Err(mistake) => {
                rejected += 1;
                if env::var("FLOWT_RANDOM_SHOW").is_ok() {
                    eprintln!("{mistake}\n");
                }
                continue;
            }
        };
        // For a panic in the machine, which knows nothing about seeds.
        if env::var("FLOWT_RANDOM_SHOW").is_ok() {
            eprintln!("seed {seed}\n{source}");
        }
        let (machine, end) = run(&program, &types);
        match &end {
            Ok(_) => finished += 1,
            Err(End::Stopped) => stopped += 1,
            Err(End::Enough) => enough += 1,
            Err(End::Wrong(what)) => panic!("seed {seed}: no check for {what}\n\n{source}"),
        }
        removed += machine.removed;
        kept += machine.kept;
        small += machine.small;
        large += machine.large;

        // The second version of a loop takes a few steps more or less, so of a
        // program that doesn't end only the start is the same.
        let plain = compiled(&source, false).expect("it had no mistakes");
        let (plain, plain_end) = run(&plain, &types);
        let ends = !matches!(
            (&end, &plain_end),
            (Err(End::Enough), _) | (_, Err(End::Enough))
        );
        let count = match ends {
            true => usize::MAX,
            false => machine.shown.len().min(plain.shown.len()),
        };
        let shown = |machine: &Machine| -> Vec<String> {
            machine.shown.iter().take(count).cloned().collect()
        };
        assert_eq!(shown(&machine), shown(&plain), "seed {seed}\n\n{source}");
    }
    eprintln!(
        "{finished} finished, {stopped} stopped, {enough} ran long enough, {rejected} rejected; \
         {removed} checks removed, {kept} kept; {small} small numbers before loops, {large} large"
    );
    assert!(rejected * 10 < programs, "too many programs are wrong");
    assert!(finished * 10 > programs, "too few programs finish");
    assert!(removed > 0 && kept > 0, "nothing was tested");
    assert!(small > 0 && large > 0, "no loop has two versions");
}

/// Checks for numbers that are too large, in loops and in what they call.
#[test]
fn a_loop_on_small_numbers_has_no_checks() {
    let source = "\
to cell at row by column
    return (row + column) * (row + column + 1) // 2 + row

to filled into changing cells: List of Int by width: Int by height: Int
    for row in 0 to height - 1
        for column in 0 to width - 1
            cells[row * width + column] = cell at row by column

to squares from first: Int
    for n in first to first + 1
        print n * n

cells: List of Int = []
for i in 1 to 100
    add 0 to changing cells
sizes = [10, 10]
filled into changing cells by sizes[0] by sizes[1]
print cells[12]
starts = [5, 2000000000]
squares from starts[0]
squares from starts[1]
";
    let types = Types::built_in();
    let program = compiled(source, true).unwrap();
    let plain = compiled(source, false).unwrap();
    let (split, plain) = (run(&program, &types).0, run(&plain, &types).0);
    assert_eq!(split.shown, plain.shown);
    let large = ["4000000000000000000", "4000000004000000001"];
    assert_eq!(split.shown, ["7", "25", "36", large[0], large[1]]);
    // What is left comes before a loop, such as `height - 1`.
    assert!(split.kept <= 20, "{} checks are left", split.kept);
    assert!(plain.kept >= 100, "only {} checks were there", plain.kept);
    assert!(split.large > 0, "the other version ran too");
}

/// Numbers in things count too, also through a function, if the loop doesn't
/// change that thing.
#[test]
fn loops_look_at_numbers_in_things() {
    let start = "\
thing Grid
    width: Int
    cells: List of Int

to cell_at row: Int by column: Int in grid: Grid returns Int
    return grid.cells[row * grid.width + column]

to sum_of changing grid: Grid by last: Int returns Int
    sum = 0
    for row in 0 to last
        for column in 0 to last
            sum = (sum + cell_at row by column in grid) % 1000
";
    let end = "    return sum\n
sizes = [2, 1]
grid = Grid(width: sizes[0], cells: [1, 2, 3, 4])
print sum_of changing grid by sizes[1]
";
    // How many numbers it looks at before a loop.
    let looked_at = |line: &str| {
        let source = format!("{start}{line}{end}").replace(
            "print sum_of changing grid by sizes[1]",
            "sum = sum_of changing grid by sizes[1]\nprint sum",
        );
        let program = compiled(&source, true).unwrap_or_else(|mistake| panic!("{mistake}"));
        let steps = program.instructions();
        steps
            .filter(|step| matches!(step, Instruction::IsSmall { .. }))
            .count()
    };
    let all = looked_at("");
    assert!(all > 0, "this loop has a faster version");
    let without_width = looked_at("            grid.width = grid.width + 1\n");
    assert!(without_width < all, "{without_width} and {all} numbers");
}
