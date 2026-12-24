//! Writes random programs full of whole numbers and positions in lists, and
//! compares them with a small interpreter. The compiler leaves out each check
//! that can never fail. If it leaves out one that was needed, a program goes on
//! where it has to stop, or prints another number.
//!
//! `FLOWT_RANDOM=2000 ./test.sh --test ranges` tries more of them, and
//! `FLOWT_RANDOM_SEED` starts somewhere else.

use std::fmt::Write;
use std::fs;
use std::path::Path;
use std::process::{Command, Output};
use std::sync::Mutex;

// Programs. A variable is a number: v0, v1 and so on.

enum Value {
    Number(i64),
    Variable(usize),
    /// The item at a position of `list` or `other`.
    Item(bool, Box<Value>),
    Count(bool),
    Math(char, Box<Value>, Box<Value>),
}

enum Question {
    Compare(&'static str, Value, Value),
    Both(Box<Question>, Box<Question>),
    Either(Box<Question>, Box<Question>),
    Not(Box<Question>),
}

enum Line {
    Store(usize, Value),
    StoreItem(Value, Value),
    Add(Value),
    If(Question, Vec<Line>, Vec<Line>),
    For(usize, Value, Value, Vec<Line>),
    /// Counts this variable down, so that it ends.
    While(usize, Question, Vec<Line>),
    /// Adds up a table in rows of this width. It has this many rows more than
    /// fit into the list, and starts this far into it. The compiler looks once
    /// before such a loop whether all of its positions are there.
    Table {
        sum: usize,
        width: i64,
        more: i64,
        start: i64,
    },
    Break,
    Continue,
}

// Making them

struct Maker {
    state: u64,
    variables: usize,
    /// Those that a loop counts with. Nothing else stores into them.
    counting: Vec<usize>,
    loops: usize,
}

const EDGES: [i64; 12] = [
    i64::MAX,
    i64::MAX - 1,
    -i64::MAX,
    i64::MAX / 2,
    -i64::MAX / 3,
    1 << 31,
    -(1 << 31),
    1 << 32,
    3_037_000_500,
    -3_037_000_500,
    1_000_000_000,
    999_999_999,
];

impl Maker {
    fn random(&mut self, below: usize) -> usize {
        self.state ^= self.state << 13;
        self.state ^= self.state >> 7;
        self.state ^= self.state << 17;
        (self.state >> 11) as usize % below
    }

    fn number(&mut self) -> i64 {
        match self.random(12) {
            0 => EDGES[self.random(EDGES.len())],
            1..=2 => self.random(2000) as i64 - 1000,
            _ => self.random(12) as i64 - 2,
        }
    }

    fn variable(&mut self) -> Value {
        // The newest ones are what loops count with.
        match !self.counting.is_empty() && self.random(2) == 0 {
            true => {
                let at = self.random(self.counting.len());
                Value::Variable(self.counting[at])
            }
            false => Value::Variable(self.random(self.variables)),
        }
    }

    fn value(&mut self, depth: usize) -> Value {
        match self.random(if depth == 0 { 5 } else { 12 }) {
            0..=1 => Value::Number(self.number()),
            2..=4 => self.variable(),
            5 => Value::Count(self.random(3) == 0),
            6 => Value::Item(self.random(3) == 0, Box::new(self.position())),
            _ => {
                let math = ['+', '+', '-', '-', '*', '/', '%'][self.random(7)];
                let left = self.value(depth - 1);
                let mut right = self.value(depth - 1);
                // A written 0 there is an error before the program runs.
                if (math == '/' || math == '%') && matches!(right, Value::Number(0)) {
                    right = Value::Number(3);
                }
                Value::Math(math, Box::new(left), Box::new(right))
            }
        }
    }

    /// Mostly one that a person would write.
    fn position(&mut self) -> Value {
        let one = |sign, by| (sign, Box::new(Value::Number(by)));
        match self.random(8) {
            0..=2 => self.variable(),
            3..=4 => {
                let (sign, by) = one(['+', '-'][self.random(2)], self.random(3) as i64);
                Value::Math(sign, Box::new(self.variable()), by)
            }
            5 => {
                let count = Value::Count(false);
                Value::Math('-', Box::new(count), Box::new(self.variable()))
            }
            6 => {
                let (sign, by) = one('*', self.random(4) as i64);
                let left = Value::Math(sign, Box::new(self.variable()), by);
                Value::Math('+', Box::new(left), Box::new(self.variable()))
            }
            _ => self.value(1),
        }
    }

    fn question(&mut self, depth: usize) -> Question {
        match self.random(if depth == 0 { 4 } else { 7 }) {
            0..=3 => {
                let compare = ["<", ">", "<=", ">=", "is", "is not"][self.random(6)];
                // Positions are often compared with how long the list is.
                let right = match self.random(3) {
                    0 => Value::Count(false),
                    _ => self.value(1),
                };
                Question::Compare(compare, self.variable(), right)
            }
            4 => Question::Both(
                Box::new(self.question(depth - 1)),
                Box::new(self.question(depth - 1)),
            ),
            5 => Question::Either(
                Box::new(self.question(depth - 1)),
                Box::new(self.question(depth - 1)),
            ),
            _ => Question::Not(Box::new(self.question(depth - 1))),
        }
    }

    fn stored(&mut self) -> usize {
        loop {
            let variable = self.random(self.variables);
            if !self.counting.contains(&variable) {
                return variable;
            }
        }
    }

    fn lines(&mut self, depth: usize) -> Vec<Line> {
        let count = 1 + self.random(4);
        let mut lines = Vec::new();
        for _ in 0..count {
            if self.random(8) == 0 {
                lines.push(Line::Table {
                    sum: self.stored(),
                    width: 1 + self.random(4) as i64,
                    more: self.random(3) as i64 - 1,
                    start: self.random(3) as i64 - self.random(2) as i64,
                });
                continue;
            }
            let line = match self.random(if depth == 0 { 7 } else { 12 }) {
                0..=3 => Line::Store(self.stored(), self.value(2)),
                4 => Line::StoreItem(self.position(), self.value(1)),
                5 => Line::Add(self.value(1)),
                6 if self.loops > 0 && self.random(3) == 0 => {
                    let line = match self.random(2) {
                        0 => Line::Break,
                        _ => Line::Continue,
                    };
                    Line::If(self.question(0), vec![line], Vec::new())
                }
                6..=8 => {
                    let question = self.question(2);
                    let yes = self.lines(depth.saturating_sub(1));
                    let no = match self.random(2) {
                        0 => self.lines(depth.saturating_sub(1)),
                        _ => Vec::new(),
                    };
                    Line::If(question, yes, no)
                }
                9 => {
                    let variable = self.stored();
                    let question = self.question(1);
                    self.counting.push(variable);
                    self.loops += 1;
                    let body = self.lines(depth - 1);
                    self.loops -= 1;
                    self.counting.pop();
                    Line::While(variable, question, body)
                }
                _ => {
                    let first = match self.random(3) {
                        0 => self.value(1),
                        _ => Value::Number(self.random(3) as i64),
                    };
                    let last = match self.random(4) {
                        0 => self.value(1),
                        1 => Value::Number(self.random(9) as i64),
                        _ => Value::Math(
                            '-',
                            Box::new(Value::Count(self.random(4) == 0)),
                            Box::new(Value::Number(self.random(3) as i64)),
                        ),
                    };
                    let variable = self.variables;
                    self.variables += 1;
                    self.counting.push(variable);
                    self.loops += 1;
                    let body = self.lines(depth - 1);
                    self.loops -= 1;
                    self.counting.pop();
                    self.variables -= 1;
                    Line::For(variable, first, last, body)
                }
            };
            lines.push(line);
        }
        lines
    }
}

// Writing them

fn write_value(value: &Value) -> String {
    match value {
        Value::Number(number) if *number < 0 => format!("({number})"),
        Value::Number(number) => number.to_string(),
        Value::Variable(variable) => format!("v{variable}"),
        Value::Item(other, position) => format!("{}[{}]", name(*other), write_value(position)),
        Value::Count(other) => format!("(count of {})", name(*other)),
        Value::Math(math, left, right) => {
            let sign = if *math == '/' {
                "//"
            } else {
                &math.to_string()
            };
            format!("({} {sign} {})", write_value(left), write_value(right))
        }
    }
}

fn name(other: bool) -> &'static str {
    if other { "other" } else { "list" }
}

fn write_question(question: &Question) -> String {
    match question {
        Question::Compare(compare, left, right) => {
            format!("{} {compare} {}", write_value(left), write_value(right))
        }
        Question::Both(a, b) => format!("({}) and ({})", write_question(a), write_question(b)),
        Question::Either(a, b) => format!("({}) or ({})", write_question(a), write_question(b)),
        Question::Not(inner) => format!("not ({})", write_question(inner)),
    }
}

/// The number at the end of a loop's name is how deep it is, so that names of
/// loops after each other don't clash.
fn write_lines(lines: &[Line], level: usize, out: &mut String) {
    let spaces = "    ".repeat(level);
    for line in lines {
        match line {
            Line::Store(variable, value) => {
                writeln!(out, "{spaces}v{variable} = {}", write_value(value)).unwrap();
            }
            Line::StoreItem(position, value) => {
                let (position, value) = (write_value(position), write_value(value));
                writeln!(out, "{spaces}list[{position}] = {value}").unwrap();
            }
            Line::Add(value) => {
                writeln!(out, "{spaces}add {} to changing list", write_value(value)).unwrap();
            }
            Line::If(question, yes, no) => {
                writeln!(out, "{spaces}if {}", write_question(question)).unwrap();
                write_lines(yes, level + 1, out);
                if !no.is_empty() {
                    writeln!(out, "{spaces}else").unwrap();
                    write_lines(no, level + 1, out);
                }
            }
            Line::For(variable, first, last, body) => {
                let (first, last) = (write_value(first), write_value(last));
                writeln!(out, "{spaces}for v{variable} in {first} to {last}").unwrap();
                // Long loops say nothing more than short ones.
                writeln!(out, "{spaces}    rounds = rounds + 1").unwrap();
                writeln!(out, "{spaces}    if rounds > {MOST_ROUNDS}, break").unwrap();
                write_lines(body, level + 1, out);
            }
            Line::While(variable, question, body) => {
                let question = write_question(question);
                writeln!(out, "{spaces}while v{variable} > 0 and ({question})").unwrap();
                writeln!(out, "{spaces}    v{variable} = v{variable} - 1").unwrap();
                writeln!(out, "{spaces}    rounds = rounds + 1").unwrap();
                writeln!(out, "{spaces}    if rounds > {MOST_ROUNDS}, break").unwrap();
                write_lines(body, level + 1, out);
            }
            Line::Table {
                sum,
                width,
                more,
                start,
            } => {
                let last = format!("(count of list) // {width} - 1 + ({more})");
                let position = format!("row * {width} + column + ({start})");
                writeln!(out, "{spaces}for row in 0 to {last}").unwrap();
                writeln!(out, "{spaces}    for column in 0 to {}", width - 1).unwrap();
                writeln!(
                    out,
                    "{spaces}        v{sum} = v{sum} + list[{position}] % 100"
                )
                .unwrap();
            }
            Line::Break => writeln!(out, "{spaces}break").unwrap(),
            Line::Continue => writeln!(out, "{spaces}continue").unwrap(),
        }
    }
}

const MOST_ROUNDS: i64 = 400;
const FIRST_VARIABLES: usize = 4;

fn write_program(body: &[Line], calls: &[Call]) -> String {
    let mut out = String::new();
    let parameters: Vec<String> = (0..FIRST_VARIABLES)
        .zip(["of", "with", "by", "from"])
        .map(|(at, word)| format!("{word} p{at}: Int"))
        .collect();
    writeln!(
        out,
        "to work {} in given: List of Int about other: List of Int",
        parameters.join(" ")
    )
    .unwrap();
    out += "    list = copy of given\n    rounds = 0\n";
    for at in 0..FIRST_VARIABLES {
        writeln!(out, "    v{at} = p{at}").unwrap();
    }
    write_lines(body, 1, &mut out);
    out += "    print \"{v0} {v1} {v2} {v3} {list} {rounds}\"\n\n";
    for call in calls {
        let numbers: Vec<String> = (call.numbers.iter())
            .map(|number| write_value(&Value::Number(*number)))
            .collect();
        writeln!(
            out,
            "work of {} with {} by {} from {} in {:?} about {:?}",
            numbers[0], numbers[1], numbers[2], numbers[3], call.list, call.other
        )
        .unwrap();
    }
    out
}

// Working out what they do

struct Call {
    numbers: [i64; FIRST_VARIABLES],
    list: Vec<i64>,
    other: Vec<i64>,
}

enum Exit {
    Stop(&'static str),
    Break,
    Continue,
}

struct Machine {
    variables: Vec<i64>,
    list: Vec<i64>,
    other: Vec<i64>,
    rounds: i64,
}

const TOO_LARGE: Exit = Exit::Stop("E0901");

impl Machine {
    fn value(&self, value: &Value) -> Result<i64, Exit> {
        Ok(match value {
            Value::Number(number) => *number,
            Value::Variable(variable) => self.variables[*variable],
            Value::Count(true) => self.other.len() as i64,
            Value::Count(false) => self.list.len() as i64,
            Value::Item(other, position) => {
                let list = if *other { &self.other } else { &self.list };
                let position = usize::try_from(self.value(position)?);
                let item = position.ok().and_then(|at| list.get(at));
                *item.ok_or(Exit::Stop("E0906"))?
            }
            Value::Math(math, left, right) => {
                let (left, right) = (self.value(left)?, self.value(right)?);
                if right == 0 && (*math == '/' || *math == '%') {
                    return Err(Exit::Stop("E0902"));
                }
                match math {
                    '+' => left.checked_add(right),
                    '-' => left.checked_sub(right),
                    '*' => left.checked_mul(right),
                    '/' => left.checked_div(right),
                    _ => Some(left.wrapping_rem(right)),
                }
                .ok_or(TOO_LARGE)?
            }
        })
    }

    fn question(&self, question: &Question) -> Result<bool, Exit> {
        Ok(match question {
            Question::Compare(compare, left, right) => {
                let (left, right) = (self.value(left)?, self.value(right)?);
                match *compare {
                    "<" => left < right,
                    ">" => left > right,
                    "<=" => left <= right,
                    ">=" => left >= right,
                    "is" => left == right,
                    _ => left != right,
                }
            }
            Question::Both(a, b) => self.question(a)? && self.question(b)?,
            Question::Either(a, b) => self.question(a)? || self.question(b)?,
            Question::Not(inner) => !self.question(inner)?,
        })
    }

    /// One round. Whether the loop goes on after it.
    fn round(&mut self, body: &[Line]) -> Result<bool, Exit> {
        self.rounds += 1;
        if self.rounds > MOST_ROUNDS {
            return Ok(false);
        }
        match self.lines(body) {
            Err(Exit::Break) => Ok(false),
            Ok(()) | Err(Exit::Continue) => Ok(true),
            Err(stop) => Err(stop),
        }
    }

    fn lines(&mut self, lines: &[Line]) -> Result<(), Exit> {
        for line in lines {
            match line {
                Line::Store(variable, value) => self.variables[*variable] = self.value(value)?,
                Line::StoreItem(position, value) => {
                    let position = self.value(position);
                    let value = self.value(value);
                    // Both are worked out before the place is looked up.
                    let (position, value) = (position?, value?);
                    let place = usize::try_from(position).ok();
                    let item = place.and_then(|at| self.list.get_mut(at));
                    *item.ok_or(Exit::Stop("E0906"))? = value;
                }
                Line::Add(value) => {
                    let value = self.value(value)?;
                    self.list.push(value);
                }
                Line::If(question, yes, no) => {
                    let body = if self.question(question)? { yes } else { no };
                    self.lines(body)?;
                }
                Line::For(variable, first, last, body) => {
                    let (first, last) = (self.value(first)?, self.value(last)?);
                    if self.variables.len() <= *variable {
                        self.variables.resize(*variable + 1, 0);
                    }
                    for now in first..=last {
                        self.variables[*variable] = now;
                        if !self.round(body)? {
                            break;
                        }
                    }
                }
                Line::While(variable, question, body) => {
                    while self.variables[*variable] > 0 && self.question(question)? {
                        self.variables[*variable] -= 1;
                        if !self.round(body)? {
                            break;
                        }
                    }
                }
                Line::Table {
                    sum,
                    width,
                    more,
                    start,
                } => {
                    for row in 0..self.list.len() as i64 / width + more {
                        for column in 0..*width {
                            let position = usize::try_from(row * width + column + start);
                            let item = position.ok().and_then(|at| self.list.get(at));
                            let item = item.ok_or(Exit::Stop("E0906"))? % 100;
                            let sum = &mut self.variables[*sum];
                            *sum = sum.checked_add(item).ok_or(TOO_LARGE)?;
                        }
                    }
                }
                Line::Break => return Err(Exit::Break),
                Line::Continue => return Err(Exit::Continue),
            }
        }
        Ok(())
    }
}

/// What the program prints, and the error that it stops with, or "".
fn expected(body: &[Line], calls: &[Call]) -> (String, String) {
    let mut out = String::new();
    for call in calls {
        let mut machine = Machine {
            variables: call.numbers.to_vec(),
            list: call.list.clone(),
            other: call.other.clone(),
            rounds: 0,
        };
        if let Err(Exit::Stop(code)) = machine.lines(body) {
            return (out, code.into());
        }
        let v = &machine.variables;
        let list = &machine.list;
        writeln!(
            out,
            "{} {} {} {} {list:?} {}",
            v[0], v[1], v[2], v[3], machine.rounds
        )
        .unwrap();
    }
    (out, String::new())
}

// Running them

fn flowt(folder: &Path, arguments: &[&str]) -> Command {
    let mut command = Command::new(flowt_tests::flowt());
    command.args(arguments).current_dir(folder);
    command.env("FLOWT_BUILT_RUNTIMES", folder.join("runtimes"));
    command
}

fn ending(output: &Output) -> (String, String) {
    let error = String::from_utf8_lossy(&output.stderr);
    let code = error.split(' ').next().unwrap_or_default();
    (String::from_utf8_lossy(&output.stdout).into(), code.into())
}

/// Whether the program runs to its end, or nothing if the compiler refuses it.
fn try_program(seed: u64, folder: &Path) -> Result<Option<bool>, String> {
    let mut maker = Maker {
        state: seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1,
        variables: FIRST_VARIABLES,
        counting: Vec::new(),
        loops: 0,
    };
    let body = maker.lines(3);
    let calls: Vec<Call> = (0..4)
        .map(|_| Call {
            numbers: [(); FIRST_VARIABLES].map(|()| maker.number()),
            list: (0..1 + maker.random(7)).map(|_| maker.number()).collect(),
            other: (0..1 + maker.random(7)).map(|_| maker.number()).collect(),
        })
        .collect();
    let file = format!("ranges{seed}.flowt");
    fs::write(folder.join(&file), write_program(&body, &calls)).unwrap();
    let expected = expected(&body, &calls);
    let output = flowt(folder, &["run", &file]).output().unwrap();
    if output.status.code() == Some(1) {
        // A mistake that shows before the program runs, such as a position that
        // is always below zero, is as good as one that stops it.
        let errors = String::from_utf8_lossy(&output.stderr);
        let known = ["E0237", "E0213", "E0211"];
        let codes = || errors.lines().filter(|line| line.contains(".flowt line "));
        let is_known = |line: &str| known.iter().any(|code| line.starts_with(code));
        if codes().count() > 0 && codes().all(is_known) {
            let _ = fs::remove_file(folder.join(&file));
            return Ok(None);
        }
        return Err(format!("{file} should be accepted\n{errors}"));
    }
    let actual = ending(&output);
    if actual != expected {
        return Err(format!(
            "{file}\n--- expected {}\n{}\n--- actual {}\n{}",
            expected.1, expected.0, actual.1, actual.0
        ));
    }
    let _ = fs::remove_file(folder.join(&file));
    Ok(Some(expected.1.is_empty()))
}

#[test]
fn no_check_is_missing() {
    let number = |name: &str, usual| {
        let value = std::env::var(name).ok();
        value.map_or(usual, |value| value.parse().expect("a number"))
    };
    let count = number("FLOWT_RANDOM", 300);
    let first = number("FLOWT_RANDOM_SEED", 1);
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("ranges");
    fs::create_dir_all(folder.join("runtimes")).unwrap();

    let failures = Mutex::new(Vec::new());
    let tally = Mutex::new([0; 3]);
    let seeds: Vec<u64> = (first..first + count).collect();
    flowt_tests::each(&seeds, |_, seed| match try_program(*seed, &folder) {
        Ok(Some(true)) => tally.lock().unwrap()[0] += 1,
        Ok(Some(false)) => tally.lock().unwrap()[1] += 1,
        Ok(None) => tally.lock().unwrap()[2] += 1,
        Err(failure) => failures.lock().unwrap().push(failure),
    });
    let failures = failures.into_inner().unwrap();
    let [ran, stopped, refused] = tally.into_inner().unwrap();
    println!("{ran} ran to the end, {stopped} stopped, {refused} were refused");
    let shown = failures.iter().take(3).cloned().collect::<Vec<_>>();
    assert!(
        failures.is_empty(),
        "{} failed\n{}",
        failures.len(),
        shown.join("\n\n")
    );
    // Otherwise this tests very little.
    assert!(ran * 6 > count as i32 && stopped * 6 > count as i32);
}
