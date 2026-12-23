//! Writes random programs about ownership, runs them natively, and compares
//! the result with a small interpreter that shares nothing with the compiler.
//!
//! Most programs follow the rules, so the compiler must accept them. The
//! careless ones break a rule now and then. The compiler may reject those, but
//! what it accepts has to run without touching an empty place.
//!
//! `FLOWT_RANDOM=2000 cargo test --release --test random` tries more of them,
//! and `FLOWT_RANDOM_SEED` starts somewhere else.

use std::collections::HashMap;
use std::fmt::Write;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

// Programs

#[derive(Clone, PartialEq)]
enum Type {
    Int,
    Byte,
    Float,
    Bool,
    Text,
    List(Box<Type>),
    Thing(usize),
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Look,
    Change,
    Take,
}

#[derive(Clone, Copy)]
enum At {
    Position(usize),
    Last,
}

#[derive(Clone, Copy)]
enum Step {
    Field(usize),
    Item(At),
}

#[derive(Clone)]
struct Place {
    name: String,
    steps: Vec<Step>,
}

enum Expression {
    Whole(i64),
    Byte(u8),
    Decimal(f64),
    Bool(bool),
    Text(&'static str),
    Insert(Box<Expression>),
    Place(Place),
    Copy(Place),
    Give(Place),
    Changing(Place),
    Math(char, Box<Expression>, Box<Expression>),
    Is(Box<Expression>, Box<Expression>),
    Count(Place),
    List(Vec<Expression>),
    Thing(usize, Vec<Expression>),
    Call(usize, Vec<Expression>),
    Remove(At, Place),
}

enum Statement {
    /// The type is written where the name is created.
    Store(Place, Option<Type>, Expression),
    Add(Expression, Place),
    Print(Expression),
    /// A line that only changes something.
    Do(Expression),
    If(Expression, Vec<Statement>, Option<Vec<Statement>>),
    Repeat(String, usize, Vec<Statement>),
    ForEach(String, Expression, Vec<Statement>),
    While(String, usize, Vec<Statement>),
    Break,
    Continue,
    Return(Option<Expression>),
}

struct Function {
    parameters: Vec<(String, Type, Mode)>,
    result: Option<Type>,
    body: Vec<Statement>,
}

#[derive(Default)]
struct Program {
    /// The types of each thing's fields.
    things: Vec<Vec<Type>>,
    functions: Vec<Function>,
    main: Vec<Statement>,
}

const CONNECTORS: [&str; 3] = ["of", "with", "by"];

impl Program {
    /// Whether values of this type are copied without asking.
    fn copies_freely(&self, ty: &Type) -> bool {
        match ty {
            Type::Text | Type::List(_) => false,
            Type::Thing(thing) => self.things[*thing].iter().all(|ty| self.copies_freely(ty)),
            _ => true,
        }
    }

    fn write(&self) -> String {
        let mut out = String::new();
        for (at, fields) in self.things.iter().enumerate() {
            let _ = writeln!(out, "thing Thing{at}");
            for (field, ty) in fields.iter().enumerate() {
                let _ = writeln!(out, "    f{field}: {}", type_name(ty));
            }
            out.push('\n');
        }
        for (at, function) in self.functions.iter().enumerate() {
            let _ = write!(out, "to do{at}");
            for ((name, ty, mode), word) in function.parameters.iter().zip(CONNECTORS) {
                let mode = match mode {
                    Mode::Look => "",
                    Mode::Change => "changing ",
                    Mode::Take => "take ",
                };
                let _ = write!(out, " {word} {mode}{name}: {}", type_name(ty));
            }
            if let Some(ty) = &function.result {
                let _ = write!(out, " returns {}", type_name(ty));
            }
            out.push('\n');
            write_block(&function.body, 1, &mut out);
            out.push('\n');
        }
        write_block(&self.main, 0, &mut out);
        out
    }
}

fn type_name(ty: &Type) -> String {
    match ty {
        Type::Int => "Int".into(),
        Type::Byte => "UInt8".into(),
        Type::Float => "Float".into(),
        Type::Bool => "Bool".into(),
        Type::Text => "Text".into(),
        Type::List(item) => format!("List of {}", type_name(item)),
        Type::Thing(thing) => format!("Thing{thing}"),
    }
}

fn write_block(block: &[Statement], depth: usize, out: &mut String) {
    let indent = "    ".repeat(depth);
    for statement in block {
        let _ = match statement {
            Statement::Store(place, None, value) => {
                writeln!(out, "{indent}{} = {}", written(place), source(value))
            }
            Statement::Store(place, Some(ty), value) => {
                let (name, ty) = (&place.name, type_name(ty));
                writeln!(out, "{indent}{name}: {ty} = {}", source(value))
            }
            Statement::Add(value, list) => {
                let (value, list) = (argument(value), written(list));
                writeln!(out, "{indent}add {value} to changing {list}")
            }
            Statement::Print(value) => writeln!(out, "{indent}print {}", source(value)),
            Statement::Do(value) => writeln!(out, "{indent}{}", source(value)),
            Statement::If(condition, yes, no) => {
                let _ = writeln!(out, "{indent}if {}", source(condition));
                write_block(yes, depth + 1, out);
                if let Some(no) = no {
                    let _ = writeln!(out, "{indent}else");
                    write_block(no, depth + 1, out);
                }
                Ok(())
            }
            Statement::Repeat(name, times, body) => {
                let _ = writeln!(out, "{indent}for {name} in 1 to {times}");
                write_block(body, depth + 1, out);
                Ok(())
            }
            Statement::ForEach(name, list, body) => {
                let _ = writeln!(out, "{indent}for {name} in {}", source(list));
                write_block(body, depth + 1, out);
                Ok(())
            }
            Statement::While(name, times, body) => {
                let _ = writeln!(out, "{indent}{name} = 0");
                let _ = writeln!(out, "{indent}while {name} < {times}");
                let _ = writeln!(out, "{indent}    {name} = {name} + 1");
                write_block(body, depth + 1, out);
                Ok(())
            }
            Statement::Break => writeln!(out, "{indent}break"),
            Statement::Continue => writeln!(out, "{indent}continue"),
            Statement::Return(None) => writeln!(out, "{indent}return"),
            Statement::Return(Some(value)) => writeln!(out, "{indent}return {}", source(value)),
        };
    }
}

fn written(place: &Place) -> String {
    let mut out = place.name.clone();
    for step in &place.steps {
        out = match step {
            Step::Field(field) => format!("{out}.f{field}"),
            Step::Item(At::Position(n)) => format!("{out}[{n}]"),
            Step::Item(At::Last) => format!("{out}[count of {out} - 1]"),
        };
    }
    out
}

fn source(value: &Expression) -> String {
    match value {
        Expression::Whole(n) => n.to_string(),
        Expression::Byte(n) => format!("UInt8 of {n}"),
        Expression::Decimal(n) => show_decimal(*n),
        Expression::Bool(value) => value.to_string(),
        Expression::Text(text) => show_text(text),
        Expression::Insert(value) => format!("\"<{{{}}}>\"", source(value)),
        Expression::Place(place) => written(place),
        Expression::Copy(place) => format!("copy of {}", written(place)),
        Expression::Give(place) => format!("give {}", written(place)),
        Expression::Changing(place) => format!("changing {}", written(place)),
        Expression::Math(sign, a, b) => format!("{} {sign} {}", argument(a), argument(b)),
        Expression::Is(a, b) => format!("{} is {}", argument(a), argument(b)),
        Expression::Count(place) => format!("count of {}", written(place)),
        Expression::List(items) => {
            let items: Vec<String> = items.iter().map(source).collect();
            format!("[{}]", items.join(", "))
        }
        Expression::Thing(thing, fields) => {
            let fields = fields.iter().enumerate();
            let fields: Vec<String> = fields
                .map(|(at, value)| format!("f{at}: {}", source(value)))
                .collect();
            format!("Thing{thing}({})", fields.join(", "))
        }
        Expression::Call(function, arguments) => {
            let mut out = format!("do{function}");
            for (value, word) in arguments.iter().zip(CONNECTORS) {
                let _ = write!(out, " {word} {}", argument(value));
            }
            out
        }
        Expression::Remove(at, list) => {
            let list = written(list);
            let at = match at {
                At::Position(n) => n.to_string(),
                At::Last => format!("(count of {list} - 1)"),
            };
            format!("remove at {at} from changing {list}")
        }
    }
}

/// A value inside a longer line.
fn argument(value: &Expression) -> String {
    let source = source(value);
    match value {
        Expression::Byte(_)
        | Expression::Copy(_)
        | Expression::Math(..)
        | Expression::Is(..)
        | Expression::Count(_)
        | Expression::Call(..)
        | Expression::Remove(..) => format!("({source})"),
        _ => source,
    }
}

// Showing values

fn show_decimal(n: f64) -> String {
    if n.is_nan() || n.is_infinite() {
        let sign = if n < 0.0 { "-" } else { "" };
        let word = if n.is_nan() { "nan" } else { "infinity" };
        return format!("{sign}{word}");
    }
    let (digits, rest) = match n == 0.0 || (1e-5..1e16).contains(&n.abs()) {
        true => (n.to_string(), String::new()),
        false => {
            let written = format!("{n:e}");
            let (digits, power) = written.split_once('e').unwrap();
            (digits.to_string(), format!("e{power}"))
        }
    };
    let point = if digits.contains('.') { "" } else { ".0" };
    format!("{digits}{point}{rest}")
}

fn show_text(text: &str) -> String {
    let escaped = text.replace('\\', "\\\\").replace('"', "\\\"");
    let escaped = escaped.replace('\n', "\\n").replace('\t', "\\t");
    let escaped = escaped.replace('{', "{{").replace('}', "}}");
    format!("\"{escaped}\"")
}

// The interpreter

#[derive(Clone, PartialEq)]
enum Value {
    Whole(i64),
    Byte(u8),
    Decimal(f64),
    Bool(bool),
    Text(String),
    List(Vec<Value>),
    Thing(usize, Vec<Value>),
    /// It was given away.
    Empty,
}

impl Value {
    fn show(&self) -> String {
        match self {
            Value::Whole(n) => n.to_string(),
            Value::Byte(n) => n.to_string(),
            Value::Decimal(n) => show_decimal(*n),
            Value::Bool(value) => value.to_string(),
            Value::Text(text) => show_text(text),
            Value::List(items) => {
                let items: Vec<String> = items.iter().map(Value::show).collect();
                format!("[{}]", items.join(", "))
            }
            Value::Thing(thing, fields) => {
                let fields = fields.iter().enumerate();
                let fields: Vec<String> = fields
                    .map(|(at, value)| format!("f{at}: {}", value.show()))
                    .collect();
                format!("Thing{thing}({})", fields.join(", "))
            }
            Value::Empty => unreachable!("checked when it was read"),
        }
    }

    /// Text on its own has no quotes.
    fn print(&self) -> String {
        match self {
            Value::Text(text) => text.clone(),
            _ => self.show(),
        }
    }

    fn has_empty(&self) -> bool {
        match self {
            Value::Empty => true,
            Value::List(items) => items.iter().any(Value::has_empty),
            Value::Thing(_, fields) => fields.iter().any(Value::has_empty),
            _ => false,
        }
    }
}

enum Exit {
    /// The program stops with this error.
    Stop(&'static str),
    Break,
    Continue,
    Return(Option<Value>),
    /// It used something that was given away.
    Unsound(String),
    /// It would run for too long.
    TooLong,
}

type Run<T> = Result<T, Exit>;
type Names = HashMap<String, Value>;

/// A step whose position is worked out.
#[derive(Clone, Copy)]
enum Known {
    Field(usize),
    /// `None` is before the first item.
    Item(Option<usize>),
}

struct Machine<'a> {
    program: &'a Program,
    out: String,
    steps: usize,
}

fn reach<'n>(names: &'n mut Names, name: &str, steps: &[Known]) -> Run<&'n mut Value> {
    let mut value = names.get_mut(name).expect("the name exists");
    for step in steps {
        value = match (value, step) {
            (Value::Thing(_, fields), Known::Field(field)) => &mut fields[*field],
            (Value::List(items), Known::Item(at)) => {
                let item = at.and_then(|at| items.get_mut(at));
                item.ok_or(Exit::Stop("E0906"))?
            }
            _ => return Err(Exit::Unsound(format!("part of {name}, which is empty"))),
        };
    }
    Ok(value)
}

impl Machine<'_> {
    fn known(&mut self, names: &mut Names, place: &Place) -> Run<Vec<Known>> {
        let mut known = Vec::new();
        for step in &place.steps {
            known.push(match step {
                Step::Field(field) => Known::Field(*field),
                Step::Item(At::Position(n)) => Known::Item(Some(*n)),
                Step::Item(At::Last) => {
                    let list = reach(names, &place.name, &known)?;
                    Known::Item(count(list, place)?.checked_sub(1))
                }
            });
        }
        Ok(known)
    }

    fn find<'n>(&mut self, names: &'n mut Names, place: &Place) -> Run<&'n mut Value> {
        let known = self.known(names, place)?;
        reach(names, &place.name, &known)
    }

    /// A whole value, all of which has to be there.
    fn read(&mut self, names: &mut Names, place: &Place) -> Run<Value> {
        let value = self.find(names, place)?;
        match value.has_empty() {
            true => Err(Exit::Unsound(written(place))),
            false => Ok(value.clone()),
        }
    }

    fn value(&mut self, names: &mut Names, value: &Expression) -> Run<Value> {
        self.steps += 1;
        if self.steps > 20_000 || self.out.len() > 100_000 {
            return Err(Exit::TooLong);
        }
        Ok(match value {
            Expression::Whole(n) => Value::Whole(*n),
            Expression::Byte(n) => Value::Byte(*n),
            Expression::Decimal(n) => Value::Decimal(*n),
            Expression::Bool(value) => Value::Bool(*value),
            Expression::Text(text) => Value::Text(text.to_string()),
            Expression::Insert(value) => {
                Value::Text(format!("<{}>", self.value(names, value)?.print()))
            }
            Expression::Place(place) | Expression::Copy(place) => self.read(names, place)?,
            Expression::Give(place) => {
                let value = self.read(names, place)?;
                *self.find(names, place)? = Value::Empty;
                value
            }
            Expression::Changing(_) => unreachable!("only calls have these"),
            Expression::Math(sign, a, b) => match (self.value(names, a)?, self.value(names, b)?) {
                (Value::Whole(a), Value::Whole(b)) => {
                    let result = match sign {
                        '+' => a.checked_add(b),
                        '-' => a.checked_sub(b),
                        _ => a.checked_mul(b),
                    };
                    Value::Whole(result.ok_or(Exit::Stop("E0901"))?)
                }
                (Value::Decimal(a), Value::Decimal(b)) => Value::Decimal(match sign {
                    '+' => a + b,
                    '-' => a - b,
                    _ => a * b,
                }),
                _ => unreachable!("math is between equal types"),
            },
            Expression::Is(a, b) => Value::Bool(self.value(names, a)? == self.value(names, b)?),
            Expression::Count(place) => {
                Value::Whole(count(self.find(names, place)?, place)? as i64)
            }
            Expression::List(items) => {
                let items = items.iter().map(|item| self.value(names, item));
                Value::List(items.collect::<Run<_>>()?)
            }
            Expression::Thing(thing, fields) => {
                let fields = fields.iter().map(|field| self.value(names, field));
                Value::Thing(*thing, fields.collect::<Run<_>>()?)
            }
            Expression::Call(function, arguments) => self
                .call(names, *function, arguments)?
                .unwrap_or(Value::Empty),
            Expression::Remove(at, list) => {
                let last = Step::Item(*at);
                let mut item = list.clone();
                item.steps.push(last);
                let known = self.known(names, &item)?;
                let removed = reach(names, &list.name, &known)?.clone();
                let (Some(Known::Item(Some(at))), rest) = (known.last(), &known[..known.len() - 1])
                else {
                    unreachable!("it was found");
                };
                if let Value::List(items) = reach(names, &list.name, rest)? {
                    items.remove(*at);
                }
                removed
            }
        })
    }

    fn call(
        &mut self,
        names: &mut Names,
        function: usize,
        arguments: &[Expression],
    ) -> Run<Option<Value>> {
        let program = self.program;
        let function = &program.functions[function];
        let mut inner = Names::new();
        let mut changed = Vec::new();
        for ((name, ..), argument) in function.parameters.iter().zip(arguments) {
            let value = match argument {
                Expression::Changing(place) => {
                    let known = self.known(names, place)?;
                    changed.push((name, &place.name, known));
                    self.read(names, place)?
                }
                _ => self.value(names, argument)?,
            };
            inner.insert(name.clone(), value);
        }
        let result = match self.block(&mut inner, &function.body) {
            Ok(()) => None,
            Err(Exit::Return(value)) => value,
            Err(other) => return Err(other),
        };
        for (parameter, name, known) in changed {
            let value = inner.remove(parameter).expect("it was put in above");
            if value.has_empty() {
                return Err(Exit::Unsound(format!("{parameter}, at the end of a call")));
            }
            *reach(names, name, &known)? = value;
        }
        Ok(result)
    }

    fn block(&mut self, names: &mut Names, block: &[Statement]) -> Run<()> {
        for statement in block {
            self.statement(names, statement)?;
        }
        Ok(())
    }

    /// Runs the body of a loop once. False means it ended the loop.
    fn round(&mut self, names: &mut Names, body: &[Statement]) -> Run<bool> {
        match self.block(names, body) {
            Ok(()) | Err(Exit::Continue) => Ok(true),
            Err(Exit::Break) => Ok(false),
            Err(other) => Err(other),
        }
    }

    fn statement(&mut self, names: &mut Names, statement: &Statement) -> Run<()> {
        match statement {
            Statement::Store(place, Some(_), value) => {
                let value = self.value(names, value)?;
                names.insert(place.name.clone(), value);
            }
            Statement::Store(place, None, value) => {
                let known = self.known(names, place)?;
                let value = self.value(names, value)?;
                *reach(names, &place.name, &known)? = value;
            }
            Statement::Add(value, list) => {
                let value = self.value(names, value)?;
                match self.find(names, list)? {
                    Value::List(items) => items.push(value),
                    _ => return Err(Exit::Unsound(written(list))),
                }
            }
            Statement::Print(value) => {
                let line = self.value(names, value)?.print();
                self.out += &line;
                self.out.push('\n');
            }
            Statement::Do(value) => {
                self.value(names, value)?;
            }
            Statement::If(condition, yes, no) => {
                if self.value(names, condition)? == Value::Bool(true) {
                    self.block(names, yes)?;
                } else if let Some(no) = no {
                    self.block(names, no)?;
                }
            }
            Statement::Repeat(name, times, body) | Statement::While(name, times, body) => {
                for n in 1..=*times {
                    names.insert(name.clone(), Value::Whole(n as i64));
                    if !self.round(names, body)? {
                        break;
                    }
                }
                if *times == 0 {
                    names.insert(name.clone(), Value::Whole(0));
                }
            }
            Statement::ForEach(name, list, body) => {
                let Value::List(items) = self.value(names, list)? else {
                    unreachable!("loops go through lists");
                };
                for item in items {
                    names.insert(name.clone(), item);
                    if !self.round(names, body)? {
                        break;
                    }
                }
            }
            Statement::Break => return Err(Exit::Break),
            Statement::Continue => return Err(Exit::Continue),
            Statement::Return(value) => {
                let value = value.as_ref().map(|value| self.value(names, value));
                return Err(Exit::Return(value.transpose()?));
            }
        }
        Ok(())
    }
}

fn count(list: &Value, place: &Place) -> Run<usize> {
    match list {
        Value::List(items) => Ok(items.len()),
        _ => Err(Exit::Unsound(written(place))),
    }
}

// The generator

struct Random(u64);

impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((mixed ^ (mixed >> 31)) % limit as u64) as usize
    }

    fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }

    fn pick<T>(&mut self, mut from: Vec<T>) -> Option<T> {
        match from.is_empty() {
            true => None,
            false => {
                let at = self.below(from.len());
                Some(from.swap_remove(at))
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Own,
    /// A parameter with `changing`, which has to be full at the end.
    Lent,
    /// Only to look at: other parameters, and what a loop counts with.
    Fixed,
}

#[derive(Clone)]
struct Name {
    name: String,
    ty: Type,
    kind: Kind,
}

/// A name and fields in it. These can be empty.
type Fields = (String, Vec<usize>);

fn fields_of(place: &Place) -> Fields {
    let fields = place.steps.iter().map_while(|step| match step {
        Step::Field(field) => Some(*field),
        Step::Item(_) => None,
    });
    (place.name.clone(), fields.collect())
}

fn contains(outer: &Fields, inner: &Fields) -> bool {
    outer.0 == inner.0 && inner.1.starts_with(&outer.1)
}

fn overlap(a: &Fields, b: &Fields) -> bool {
    contains(a, b) || contains(b, a)
}

#[derive(Clone, Copy, PartialEq)]
enum Use {
    Look,
    Change,
    /// Store something new in it.
    Fill,
    Give,
}

struct Loop {
    /// How many scopes are outside it.
    outside: usize,
    empty_before: Vec<Fields>,
    empty_at_breaks: Vec<Fields>,
}

struct Generator {
    random: Random,
    program: Program,
    /// Breaks an ownership rule now and then.
    careless: bool,
    names: usize,
    scopes: Vec<Vec<Name>>,
    empty: Vec<Fields>,
    /// The lists that loops are going through.
    looped: Vec<Fields>,
    /// What this line has used so far.
    line: Vec<Fields>,
    /// What this line changes.
    changing: Vec<String>,
    loops: Vec<Loop>,
    /// Inside a function, what it returns.
    result: Option<Option<Type>>,
    gives: bool,
    ended: bool,
}

impl Generator {
    fn generate(seed: u64) -> (Program, bool) {
        let mut random = Random(seed);
        let careless = random.chance(40);
        let mut generator = Generator {
            random,
            program: Program::default(),
            careless,
            names: 0,
            scopes: Vec::new(),
            empty: Vec::new(),
            looped: Vec::new(),
            line: Vec::new(),
            changing: Vec::new(),
            loops: Vec::new(),
            result: None,
            gives: true,
            ended: false,
        };
        for _ in 0..1 + generator.random.below(3) {
            let fields = 1 + generator.random.below(3);
            let fields = (0..fields).map(|_| generator.any_type(2)).collect();
            generator.program.things.push(fields);
        }
        for _ in 0..generator.random.below(5) {
            generator.function();
        }
        generator.result = None;
        generator.scopes = vec![Vec::new()];
        let mut main = generator.block(3);
        while main.len() < 8 {
            main.extend(generator.block(3));
        }
        // Show everything that is left.
        for name in generator.scopes[0].clone() {
            let place = Place {
                name: name.name,
                steps: Vec::new(),
            };
            let fields = fields_of(&place);
            if !generator.empty.iter().any(|empty| overlap(empty, &fields)) {
                main.push(Statement::Print(Expression::Place(place)));
            }
        }
        generator.program.main = main;
        (generator.program, careless)
    }

    fn any_type(&mut self, depth: usize) -> Type {
        let single = [Type::Int, Type::Byte, Type::Float, Type::Bool, Type::Text];
        match self.random.below(10) {
            0..=1 => single[self.random.below(5)].clone(),
            2..=4 => Type::Text,
            5..=7 if depth > 0 => Type::List(Box::new(self.any_type(depth - 1))),
            8..=9 if !self.program.things.is_empty() => {
                Type::Thing(self.random.below(self.program.things.len()))
            }
            _ => Type::Int,
        }
    }

    fn new_name(&mut self) -> String {
        self.names += 1;
        format!("v{}", self.names)
    }

    fn slip(&mut self) -> bool {
        self.careless && self.random.chance(8)
    }

    // Functions

    fn function(&mut self) {
        let mut parameters = Vec::new();
        let mut scope = Vec::new();
        for _ in 0..1 + self.random.below(3) {
            let (name, ty) = (self.new_name(), self.any_type(2));
            let modes = [Mode::Look, Mode::Change, Mode::Change, Mode::Take];
            let mode = modes[self.random.below(4)];
            scope.push(Name {
                name: name.clone(),
                ty: ty.clone(),
                kind: match mode {
                    Mode::Look => Kind::Fixed,
                    Mode::Change => Kind::Lent,
                    Mode::Take => Kind::Own,
                },
            });
            parameters.push((name, ty, mode));
        }
        let result = self.random.chance(70).then(|| self.any_type(2));
        self.result = Some(result.clone());
        self.scopes = vec![scope];
        self.empty.clear();
        self.ended = false;
        let mut body = self.block(2);
        if !self.ended {
            body.extend(self.returning(result.is_some()));
        }
        self.ended = false;
        self.program.functions.push(Function {
            parameters,
            result,
            body,
        });
    }

    /// Ends the function, after filling what was lent to it.
    fn returning(&mut self, writes_return: bool) -> Vec<Statement> {
        let lent = self.scopes[0].clone();
        let is_lent = |empty: &Fields| {
            (lent.iter()).any(|name| name.kind == Kind::Lent && name.name == empty.0)
        };
        let mut statements = self.fill_all(is_lent);
        if !writes_return {
            return statements;
        }
        let result = self.result.clone().expect("only functions return");
        let value = result.map(|ty| {
            let own = self.places(&ty, Use::Give);
            let own = own.into_iter().filter(|place| {
                let mut names = self.scopes.iter().flatten();
                names.any(|name| name.name == place.name && name.kind == Kind::Own)
            });
            let own = own.collect();
            match self.random.pick(own) {
                Some(place) if self.random.chance(60) => Expression::Place(place),
                _ => {
                    self.gives = false;
                    let value = self.whole_or_own(&ty);
                    self.gives = true;
                    value
                }
            }
        });
        statements.push(Statement::Return(value));
        self.ended = true;
        statements
    }

    /// New values for the empty places that something still counts on.
    fn fill_all(&mut self, counts: impl Fn(&Fields) -> bool) -> Vec<Statement> {
        let (mut fill, rest): (Vec<Fields>, _) =
            self.empty.drain(..).partition(|empty| counts(empty));
        self.empty = rest;
        // A new value for a whole thing fills its fields too.
        fill.sort();
        fill.dedup_by(|inner, outer| contains(outer, inner));
        let gives = std::mem::replace(&mut self.gives, false);
        let mut statements = Vec::new();
        for (at, (name, fields)) in fill.iter().enumerate() {
            if self.careless && self.random.chance(35) {
                continue;
            }
            // The others are still empty here.
            let known = self.empty.len();
            self.empty.extend_from_slice(&fill[at..]);
            let mut ty = self.find(name).ty.clone();
            for field in fields {
                let Type::Thing(thing) = ty else {
                    unreachable!("only things have fields");
                };
                ty = self.program.things[thing][*field].clone();
            }
            let place = Place {
                name: name.clone(),
                steps: fields.iter().map(|field| Step::Field(*field)).collect(),
            };
            let value = self.own(&ty, 1);
            statements.push(Statement::Store(place, None, value));
            self.empty.truncate(known);
        }
        self.gives = gives;
        statements
    }

    fn find(&self, name: &str) -> &Name {
        let mut names = self.scopes.iter().flatten();
        names.find(|known| known.name == name).expect("it exists")
    }

    // Statements

    fn block(&mut self, depth: usize) -> Vec<Statement> {
        let mut statements = Vec::new();
        for _ in 0..2 + self.random.below(4) {
            if self.ended {
                break;
            }
            self.line.clear();
            self.changing.clear();
            let empty = self.empty.clone();
            match self.statement(depth) {
                Some(more) => statements.extend(more),
                None => self.empty = empty,
            }
        }
        if statements.is_empty() {
            statements.push(Statement::Print(Expression::Whole(0)));
        }
        statements
    }

    /// A block with its own names.
    fn inner_block(&mut self, depth: usize) -> Vec<Statement> {
        self.scopes.push(Vec::new());
        self.block(depth - 1)
    }

    fn close(&mut self) {
        let ended = self.scopes.pop().expect("a scope is open");
        let is_over = |empty: &Fields| ended.iter().any(|name| name.name == empty.0);
        self.empty.retain(|empty| !is_over(empty));
    }

    fn create(&mut self, name: &str, ty: Type, kind: Kind) {
        let name = Name {
            name: name.into(),
            ty,
            kind,
        };
        self.scopes.last_mut().expect("a scope is open").push(name);
    }

    /// Nothing if there was no good way to write it.
    fn statement(&mut self, depth: usize) -> Option<Vec<Statement>> {
        let ty = self.any_type(2);
        Some(match self.random.below(24) {
            0..=4 => {
                let value = self.whole_or_own(&ty);
                let name = self.new_name();
                self.create(&name, ty.clone(), Kind::Own);
                let place = Place {
                    name,
                    steps: Vec::new(),
                };
                vec![Statement::Store(place, Some(ty), value)]
            }
            5..=8 => {
                let places = self.places(&ty, Use::Fill);
                let place = self.random.pick(places)?;
                let value = self.whole_or_own(&ty);
                if let Expression::Give(given) = &value
                    && written(given) == written(&place)
                {
                    return None;
                }
                if !self.allows(&place, Use::Fill) {
                    return None;
                }
                let fields = fields_of(&place);
                let is_whole = fields.1.len() == place.steps.len();
                self.empty
                    .retain(|empty| !(is_whole && contains(&fields, empty)));
                vec![Statement::Store(place, None, value)]
            }
            9..=11 => {
                let list = Type::List(Box::new(ty.clone()));
                let places = self.places(&list, Use::Change);
                let place = self.random.pick(places)?;
                let value = self.own(&ty, 2);
                if !self.allows(&place, Use::Change) {
                    return None;
                }
                vec![Statement::Add(value, place)]
            }
            12..=13 => {
                let list = Type::List(Box::new(ty));
                let places = self.places(&list, Use::Change);
                let place = self.random.pick(places)?;
                vec![Statement::Do(Expression::Remove(self.position(), place))]
            }
            14..=15 => match self.whole_or_own(&ty) {
                // Nothing takes it here.
                Expression::Give(_) => return None,
                value => vec![Statement::Print(value)],
            },
            16 => {
                let functions = self.functions(|result| result.is_none());
                let function = self.random.pick(functions)?;
                vec![Statement::Do(self.call(function, 2, true)?)]
            }
            17..=19 if depth > 0 => return self.if_statement(depth),
            20..=22 if depth > 0 => self.loop_statement(depth, ty),
            23 if depth < 3 => match (&self.result, self.loops.is_empty()) {
                (Some(_), true) => self.returning(true),
                (None, true) => return None,
                (Some(_), _) if self.random.chance(30) => self.returning(true),
                _ => self.leave_loop(),
            },
            _ => vec![Statement::Print(self.look(&ty, 2))],
        })
    }

    fn leave_loop(&mut self) -> Vec<Statement> {
        let mut statements = Vec::new();
        if self.random.chance(50) {
            statements = self.go_round();
            statements.push(Statement::Continue);
        } else {
            // A loop that ends can give away what it couldn't otherwise.
            statements.extend(self.give_any());
            let mut empty = self.empty.clone();
            let innermost = self.loops.last_mut().expect("inside a loop");
            let outside = &self.scopes[..innermost.outside];
            let mut names = outside.iter().flatten();
            empty.retain(|empty| names.clone().any(|name| name.name == empty.0));
            innermost.empty_at_breaks.extend(empty);
            let _ = names.next();
            statements.push(Statement::Break);
        }
        self.ended = true;
        statements
    }

    /// Gives a random name or field to a new name.
    fn give_any(&mut self) -> Option<Statement> {
        let names = self.scopes.concat();
        let ty = self.random.pick(names)?.ty;
        let places = self.places(&ty, Use::Give);
        let place = self.random.pick(places)?;
        if self.program.copies_freely(&ty) {
            return None;
        }
        self.empty.push(fields_of(&place));
        let name = self.new_name();
        self.create(&name, ty.clone(), Kind::Own);
        let to = Place {
            name,
            steps: Vec::new(),
        };
        Some(Statement::Store(to, Some(ty), Expression::Give(place)))
    }

    /// Fills what this loop needs the next time round.
    fn go_round(&mut self) -> Vec<Statement> {
        let innermost = self.loops.last().expect("inside a loop");
        let before = innermost.empty_before.clone();
        let outside: Vec<String> = self.scopes[..innermost.outside]
            .iter()
            .flatten()
            .map(|name| name.name.clone())
            .collect();
        self.fill_all(|empty| {
            outside.contains(&empty.0) && !before.iter().any(|outer| contains(outer, empty))
        })
    }

    fn if_statement(&mut self, depth: usize) -> Option<Vec<Statement>> {
        let condition = self.look(&Type::Bool, 2);
        let before = self.empty.clone();
        // Sometimes both branches create the same name, which then lives on.
        let shared = self.random.chance(25).then(|| {
            let (name, ty) = (self.new_name(), self.any_type(2));
            (name, ty)
        });
        let branches = 1 + usize::from(shared.is_some() || self.random.chance(60));
        let mut ways_out = Vec::new();
        let mut blocks = Vec::new();
        for _ in 0..branches {
            self.line.clear();
            self.changing.clear();
            let mut block = Vec::new();
            if let Some((name, ty)) = &shared {
                let value = self.own(ty, 1);
                let place = Place {
                    name: name.clone(),
                    steps: Vec::new(),
                };
                block.push(Statement::Store(place, Some(ty.clone()), value));
                self.create(name, ty.clone(), Kind::Own);
            }
            block.extend(self.inner_block(depth));
            self.close();
            if shared.is_some() {
                self.scopes.last_mut().expect("a scope is open").pop();
            }
            if !self.ended {
                ways_out.push(self.empty.clone());
            }
            blocks.push(block);
            self.empty = before.clone();
            self.ended = false;
        }
        if branches == 1 {
            ways_out.push(before);
        }
        self.ended = ways_out.is_empty();
        self.empty = ways_out.concat();
        if let Some((name, ty)) = shared
            && !self.ended
        {
            self.create(&name, ty, Kind::Own);
        }
        let no = (branches == 2).then(|| blocks.pop().expect("two were made"));
        let yes = blocks.pop().expect("one was made");
        Some(vec![Statement::If(condition, yes, no)])
    }

    fn loop_statement(&mut self, depth: usize, ty: Type) -> Vec<Statement> {
        let name = self.new_name();
        let looped = self.looped.len();
        let kind = self.random.below(3);
        let mut list = None;
        if kind == 0 {
            let of = Type::List(Box::new(ty.clone()));
            let places = self.places(&of, Use::Look);
            list = Some(match self.random.pick(places) {
                Some(place) => {
                    self.looped.push(fields_of(&place));
                    Expression::Place(place)
                }
                None => Expression::List(vec![self.own(&ty, 1), self.own(&ty, 1)]),
            });
        } else if kind == 1 {
            // It is an ordinary name, which nothing else should change.
            self.create(&name, Type::Int, Kind::Fixed);
        }
        let empty_before = self.empty.clone();
        self.loops.push(Loop {
            outside: self.scopes.len(),
            empty_before: empty_before.clone(),
            empty_at_breaks: Vec::new(),
        });
        self.scopes.push(Vec::new());
        match kind {
            0 => self.create(&name, ty, Kind::Fixed),
            2 => self.create(&name, Type::Int, Kind::Fixed),
            _ => {}
        }
        let mut body = self.block(depth - 1);
        if !self.ended {
            body.extend(self.go_round());
        }
        self.close();
        let ended = self.loops.pop().expect("pushed above");
        self.looped.truncate(looped);
        self.empty = empty_before;
        self.empty.extend(ended.empty_at_breaks);
        self.ended = false;
        let times = self.random.below(4);
        vec![match (kind, list) {
            (_, Some(list)) => Statement::ForEach(name, list, body),
            (1, _) => Statement::While(name, times, body),
            _ => Statement::Repeat(name, times.max(1), body),
        }]
    }

    // Places

    fn position(&mut self) -> At {
        match self.random.below(8) {
            0..=4 => At::Position(0),
            5 => At::Position(1),
            _ => At::Last,
        }
    }

    /// Every place with this type that can be used like this.
    fn places(&mut self, ty: &Type, for_use: Use) -> Vec<Place> {
        let mut found = Vec::new();
        for name in self.scopes.concat() {
            if name.kind == Kind::Fixed && for_use != Use::Look {
                continue;
            }
            let place = Place {
                name: name.name,
                steps: Vec::new(),
            };
            self.parts(place, &name.ty, ty, for_use, 3, &mut found);
        }
        found
    }

    fn parts(
        &mut self,
        place: Place,
        ty: &Type,
        wanted: &Type,
        for_use: Use,
        depth: usize,
        found: &mut Vec<Place>,
    ) {
        if ty == wanted && self.allows(&place, for_use) {
            found.push(place.clone());
        }
        if depth == 0 {
            return;
        }
        match ty {
            Type::List(item) if for_use != Use::Give => {
                let mut part = place;
                part.steps.push(Step::Item(self.position()));
                self.parts(part, item, wanted, for_use, depth - 1, found);
            }
            Type::Thing(thing) => {
                for (field, ty) in self.program.things[*thing].clone().iter().enumerate() {
                    let mut part = place.clone();
                    part.steps.push(Step::Field(field));
                    self.parts(part, ty, wanted, for_use, depth - 1, found);
                }
            }
            _ => {}
        }
    }

    fn allows(&mut self, place: &Place, for_use: Use) -> bool {
        if self.slip() {
            return true;
        }
        let fields = fields_of(place);
        let is_part_of_list = fields.1.len() < place.steps.len();
        let is_empty = self.empty.iter().any(|empty| match for_use {
            // What is in it may be empty, but not what is around it.
            Use::Fill if !is_part_of_list => overlap(empty, &fields) && !contains(&fields, empty),
            _ => overlap(empty, &fields),
        });
        if is_empty || self.changing.contains(&place.name) {
            return false;
        }
        for_use == Use::Look
            || !(self.looped.iter()).any(|list| overlap(list, &fields))
                && !(self.line.iter()).any(|used| match for_use {
                    Use::Give => overlap(used, &fields),
                    _ => used.0 == place.name,
                })
    }

    // Values

    /// Notes that the rest of the line can't change or give this away.
    fn used(&mut self, place: &Place, ty: &Type) {
        if !self.program.copies_freely(ty) {
            self.line.push(fields_of(place));
        }
    }

    /// Everything after an `=`, where a call can change something.
    fn whole_or_own(&mut self, ty: &Type) -> Expression {
        if self.random.chance(25) {
            let list = Type::List(Box::new(ty.clone()));
            let places = self.places(&list, Use::Change);
            if let Some(list) = self.random.pick(places)
                && self.random.chance(40)
            {
                return Expression::Remove(self.position(), list);
            }
            let functions = self.functions(|result| result == Some(ty));
            if let Some(function) = self.random.pick(functions)
                && let Some(call) = self.call(function, 2, true)
            {
                return call;
            }
        }
        self.own(ty, 2)
    }

    /// A value that something can keep.
    fn own(&mut self, ty: &Type, depth: usize) -> Expression {
        if self.program.copies_freely(ty) {
            return self.look(ty, depth);
        }
        if self.gives && self.random.chance(45) {
            let places = self.places(ty, Use::Give);
            if let Some(place) = self.random.pick(places) {
                let fields = fields_of(&place);
                self.line.push(fields.clone());
                self.empty.push(fields);
                return Expression::Give(place);
            }
        }
        self.new_value(ty, depth)
    }

    /// A value to look at.
    fn look(&mut self, ty: &Type, depth: usize) -> Expression {
        if self.random.chance(50) {
            let places = self.places(ty, Use::Look);
            if let Some(place) = self.random.pick(places) {
                self.used(&place, ty);
                return Expression::Place(place);
            }
        }
        self.new_value(ty, depth)
    }

    fn new_value(&mut self, ty: &Type, depth: usize) -> Expression {
        if !self.program.copies_freely(ty) && self.random.chance(35) {
            let places = self.places(ty, Use::Look);
            if let Some(place) = self.random.pick(places) {
                return Expression::Copy(place);
            }
        }
        if depth > 0 && self.random.chance(25) {
            let functions = self.functions(|result| result == Some(ty));
            if let Some(function) = self.random.pick(functions)
                && let Some(call) = self.call(function, depth - 1, false)
            {
                return call;
            }
        }
        let deeper = depth.saturating_sub(1);
        match ty {
            Type::Int if depth > 0 && self.random.chance(50) => {
                let of = Type::List(Box::new(self.any_type(1)));
                let lists = self.places(&of, Use::Look);
                if let Some(list) = self.random.pick(lists) {
                    return Expression::Count(list);
                }
                self.math(ty, deeper)
            }
            Type::Float if depth > 0 && self.random.chance(40) => self.math(ty, deeper),
            Type::Bool if depth > 0 && self.random.chance(80) => {
                let ty = self.any_type(2);
                let places = self.places(&ty, Use::Look);
                match (self.random.pick(places.clone()), self.random.pick(places)) {
                    (Some(left), Some(right)) => {
                        self.used(&left, &ty);
                        self.used(&right, &ty);
                        let sides = [left, right].map(|side| Box::new(Expression::Place(side)));
                        let [left, right] = sides;
                        Expression::Is(left, right)
                    }
                    _ => Expression::Bool(self.random.chance(50)),
                }
            }
            Type::Int => Expression::Whole(match self.random.chance(3) {
                true => i64::MAX,
                false => self.random.below(10) as i64,
            }),
            Type::Byte => Expression::Byte(self.random.below(256) as u8),
            Type::Float => {
                let numbers = [0.0, 1.5, 2.25, 100.0, 1e300, 0.1];
                Expression::Decimal(numbers[self.random.below(6)])
            }
            Type::Bool => Expression::Bool(self.random.chance(50)),
            Type::Text if depth > 0 && self.random.chance(60) => {
                let ty = self.any_type(1);
                match self.look(&ty, 0) {
                    // Text in text would need no braces.
                    value @ (Expression::Text(_) | Expression::Insert(_)) => value,
                    value => Expression::Insert(Box::new(value)),
                }
            }
            Type::Text => {
                let texts = ["", "hen", "a \"b\"", "{x}", "été", "two\nlines"];
                Expression::Text(texts[self.random.below(6)])
            }
            Type::List(item) => {
                let count = match depth {
                    0 => 1,
                    _ => 1 + self.random.below(3),
                };
                let items = (0..count).map(|_| self.own(item, deeper)).collect();
                Expression::List(items)
            }
            Type::Thing(thing) => {
                let fields = self.program.things[*thing].clone();
                let fields = fields.iter().map(|ty| self.own(ty, deeper)).collect();
                Expression::Thing(*thing, fields)
            }
        }
    }

    fn math(&mut self, ty: &Type, depth: usize) -> Expression {
        let sign = ['+', '-', '*'][self.random.below(3)];
        let left = Box::new(self.look(ty, depth));
        Expression::Math(sign, left, Box::new(self.look(ty, depth)))
    }

    fn functions(&self, fits: impl Fn(Option<&Type>) -> bool) -> Vec<usize> {
        let functions = self.program.functions.iter().enumerate();
        let functions = functions.filter(|(_, function)| fits(function.result.as_ref()));
        functions.map(|(at, _)| at).collect()
    }

    /// Only a call that is a `whole` line can change something.
    fn call(&mut self, function: usize, depth: usize, whole: bool) -> Option<Expression> {
        let function_at = function;
        let parameters = self.program.functions[function].parameters.clone();
        if !whole && parameters.iter().any(|(.., mode)| *mode == Mode::Change) {
            return None;
        }
        let (empty, line) = (self.empty.clone(), self.line.clone());
        let changing = self.changing.len();
        let mut arguments = Vec::new();
        for (_, ty, mode) in &parameters {
            arguments.push(match mode {
                Mode::Look => self.look(ty, depth),
                Mode::Take => self.own(ty, depth),
                Mode::Change => {
                    let places = self.places(ty, Use::Change);
                    let Some(place) = self.random.pick(places) else {
                        self.changing.truncate(changing);
                        (self.empty, self.line) = (empty, line);
                        return None;
                    };
                    self.changing.push(place.name.clone());
                    Expression::Changing(place)
                }
            });
        }
        self.changing.truncate(changing);
        Some(Expression::Call(function_at, arguments))
    }
}

// Running them

#[derive(Default)]
struct Tally {
    ran: usize,
    stopped: usize,
    rejected: usize,
    skipped: usize,
}

fn flowt(folder: &Path, arguments: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_flowt"));
    command.args(arguments).current_dir(folder);
    command.env("FLOWT_BUILT_RUNTIMES", folder.join("runtimes"));
    command
}

/// The program's output, and the error that stopped it.
fn ending(output: &Output) -> (String, String) {
    let out = String::from_utf8_lossy(&output.stdout).into_owned();
    let error = String::from_utf8_lossy(&output.stderr);
    let code = error.split(' ').next().unwrap_or_default().to_string();
    (out, code)
}

fn try_program(seed: u64, folder: &Path, tally: &Mutex<Tally>) -> Result<(), String> {
    let (program, careless) = Generator::generate(seed);
    let name = format!("random{seed}");
    let file = format!("{name}.flowt");
    fs::write(folder.join(&file), program.write()).unwrap();

    let mut machine = Machine {
        program: &program,
        out: String::new(),
        steps: 0,
    };
    let run = machine.block(&mut Names::new(), &program.main);
    let expected = match &run {
        Ok(()) => Ok(String::new()),
        Err(Exit::Stop(code)) => Ok(code.to_string()),
        Err(Exit::Unsound(what)) => Err(what),
        Err(Exit::TooLong) => {
            tally.lock().unwrap().skipped += 1;
            return Ok(());
        }
        Err(_) => unreachable!("only loops and functions can be left"),
    };

    let check = flowt(folder, &["check", &file]).output().unwrap();
    if !check.status.success() {
        let errors = String::from_utf8_lossy(&check.stderr);
        let is_code = |line: &&str| line.starts_with('E') && line.contains(".flowt line ");
        let is_ownership = errors
            .lines()
            .filter(is_code)
            .all(|line| line.starts_with("E03"));
        if careless && is_ownership && check.status.code() == Some(1) {
            tally.lock().unwrap().rejected += 1;
            return Ok(());
        }
        return Err(format!("this should be accepted\n{errors}"));
    }
    let expected = match expected {
        Ok(code) => (machine.out, code),
        Err(what) => return Err(format!("this was accepted, but it uses {what}")),
    };

    let sanitized = flowt(folder, &["run", &file])
        .env("FLOWT_SANITIZE", "1")
        .output();
    let built = flowt(folder, &["build", &file]).output().unwrap();
    if !built.status.success() {
        return Err(String::from_utf8_lossy(&built.stderr).into_owned());
    }
    let optimized = Command::new(folder.join(&name)).output();
    let _ = fs::remove_file(folder.join(&name));
    for (how, output) in [("sanitized", sanitized), ("optimized", optimized)] {
        let output = output.unwrap();
        let actual = ending(&output);
        if actual != expected {
            return Err(format!(
                "{how}: {}\n--- expected {}\n{}\n--- actual {}\n{}\n{}",
                output.status,
                expected.1,
                expected.0,
                actual.1,
                actual.0,
                String::from_utf8_lossy(&output.stderr)
            ));
        }
    }
    let mut tally = tally.lock().unwrap();
    match expected.1.is_empty() {
        true => tally.ran += 1,
        false => tally.stopped += 1,
    }
    let _ = fs::remove_file(folder.join(&file));
    Ok(())
}

#[test]
fn random_programs_behave() {
    let number = |name: &str, usual: usize| {
        std::env::var(name).map_or(usual, |number| number.parse().unwrap())
    };
    let count = number("FLOWT_RANDOM", 150);
    let first = number("FLOWT_RANDOM_SEED", 0);
    let folder: PathBuf = Path::new(env!("CARGO_TARGET_TMPDIR")).join("random");
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(folder.join("runtimes")).unwrap();

    let next = AtomicUsize::new(first);
    let tally = Mutex::new(Tally::default());
    let failures = Mutex::new(Vec::new());
    let workers = std::thread::available_parallelism().map_or(4, |n| n.get());
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                loop {
                    let seed = next.fetch_add(1, Ordering::Relaxed);
                    if seed >= first + count || failures.lock().unwrap().len() >= 5 {
                        break;
                    }
                    if let Err(problem) = try_program(seed as u64, &folder, &tally) {
                        failures.lock().unwrap().push((seed, problem));
                    }
                }
            });
        }
    });
    let Tally {
        ran,
        stopped,
        rejected,
        skipped,
    } = tally.into_inner().unwrap();
    println!("{ran} ran, {stopped} stopped, {rejected} rejected, {skipped} skipped");

    let failures = failures.into_inner().unwrap();
    let show = |(seed, problem): &(usize, String)| {
        format!("{}/random{seed}.flowt: {problem}", folder.display())
    };
    let shown: Vec<String> = failures.iter().map(show).collect();
    assert!(failures.is_empty(), "\n\n{}\n", shown.join("\n\n"));
    // Otherwise it would prove very little.
    assert!(ran * 4 > count, "too few of them ran");
}
