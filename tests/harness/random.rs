//! Writes random programs about ownership, runs them natively, and compares
//! the result with a small interpreter that shares nothing with the compiler.
//!
//! Most programs follow the rules, so the compiler must accept them. The
//! careless ones break a rule now and then. The compiler may reject those, but
//! what it accepts has to run without touching an empty place.
//!
//! `FLOWT_RANDOM=2000 ./test.sh --test random` tries more of them, and
//! `FLOWT_RANDOM_SEED` starts somewhere else. With `FLOWT_RANDOM_KEEP` the
//! programs stay in `build/tests/tmp/random`, for parallel.rs.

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
    /// From texts to these values.
    Map(Box<Type>),
    Thing(usize),
    Choice(usize),
    /// This type `or nothing`.
    Maybe(Box<Type>),
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Look,
    Change,
    Take,
}

#[derive(Clone, PartialEq)]
enum At {
    Position(usize),
    /// The position that a name holds.
    Named(String),
    Last,
    /// The value with this key in a map, and with the key in a name.
    Key(&'static str),
    KeyNamed(String),
}

#[derive(Clone, PartialEq)]
enum Step {
    /// For a choice, also the shape that the field belongs to: see `packed`.
    Field(usize),
    /// Not a step in code. It ends what is known about the shape of a place.
    Is(usize),
    Item(At),
    /// Into a value that may be missing, where it is known to be there. The
    /// code doesn't show it.
    Inside,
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
    /// The bytes of a text. The compiler doesn't copy them if it can tell that
    /// nothing changes while they are needed.
    Bytes(Box<Expression>),
    /// The text in a place, with this value after it.
    Longer(Place, Box<Expression>),
    Place(Place),
    Copy(Place),
    Give(Place),
    Changing(Place),
    Math(char, Box<Expression>, Box<Expression>),
    Is(Box<Expression>, Box<Expression>),
    /// Whether something is in a list or a text.
    IsIn(Box<Expression>, Place),
    Count(Place),
    List(Vec<Expression>),
    Map(Vec<(&'static str, Expression)>),
    Thing(usize, Vec<Expression>),
    Call(usize, Vec<Expression>),
    Remove(At, Place),
    Nothing,
    IsNothing(Place, bool),
    /// A shape of a choice, with its fields.
    Shape(usize, usize, Vec<Expression>),
    /// Whether it has this shape of this choice, or whether it doesn't.
    IsShape(Place, usize, usize, bool),
    /// A value that may be missing or a call that can fail, and what to do
    /// instead.
    Otherwise(Box<Expression>, Instead),
}

enum Instead {
    Value(Box<Expression>),
    /// Only at the end of a line.
    Block(Vec<Statement>),
}

enum Statement {
    /// The type is written where the name is created.
    Store(Place, Option<Type>, Expression),
    Add(Expression, Place),
    Print(Expression),
    /// A line that only changes something.
    Do(Expression),
    If(Expression, Vec<Statement>, Option<Vec<Statement>>),
    /// The choice, and for some shapes of it what to do. The last block is for
    /// all others if it has none.
    Match(Place, usize, Vec<(Vec<usize>, Vec<Statement>)>),
    Repeat(String, usize, Vec<Statement>),
    /// Through a list, or the letters of a text.
    ForEach(String, Expression, Vec<Statement>),
    While(String, usize, Vec<Statement>),
    Break,
    Continue,
    Return(Option<Expression>),
    Fail(Expression),
}

struct Function {
    parameters: Vec<(String, Type, Mode)>,
    result: Option<Type>,
    can_fail: bool,
    body: Vec<Statement>,
}

#[derive(Default)]
struct Program {
    /// The types of each thing's fields.
    things: Vec<Vec<Type>>,
    /// The same for each shape of each choice.
    choices: Vec<Vec<Vec<Type>>>,
    functions: Vec<Function>,
    main: Vec<Statement>,
}

const CONNECTORS: [&str; 3] = ["of", "with", "by"];

impl Program {
    /// Whether values of this type are copied without asking.
    fn copies_freely(&self, ty: &Type) -> bool {
        match ty {
            Type::Text | Type::List(_) | Type::Map(_) => false,
            Type::Thing(thing) => self.things[*thing].iter().all(|ty| self.copies_freely(ty)),
            Type::Choice(choice) => {
                let mut fields = self.choices[*choice].iter().flatten();
                fields.all(|ty| self.copies_freely(ty))
            }
            Type::Maybe(inner) => self.copies_freely(inner),
            _ => true,
        }
    }

    /// The type of a field, whose number says which shape it is in.
    fn part(&self, ty: &Type, field: usize) -> Type {
        match ty {
            Type::Thing(thing) => self.things[*thing][field].clone(),
            Type::Choice(choice) => {
                let (shape, field) = unpacked(field);
                self.choices[*choice][shape][field].clone()
            }
            _ => unreachable!("only these have fields"),
        }
    }

    fn write(&self) -> String {
        let mut out = String::new();
        for (at, shapes) in self.choices.iter().enumerate() {
            let _ = writeln!(out, "choice Choice{at}");
            for (shape, fields) in shapes.iter().enumerate() {
                let _ = writeln!(out, "    {}", shape_name(at, shape));
                for (field, ty) in fields.iter().enumerate() {
                    let _ = writeln!(out, "        f{field}: {}", type_name(ty));
                }
            }
            out.push('\n');
        }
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
            match (&function.result, function.can_fail) {
                (Some(ty), false) => {
                    let _ = write!(out, " returns {}", type_name(ty));
                }
                (Some(ty), true) => {
                    let _ = write!(out, " returns {} or fails", type_name(ty));
                }
                (None, true) => out.push_str(" returns nothing or fails"),
                (None, false) => {}
            }
            out.push('\n');
            write_block(&function.body, 1, &mut out);
            out.push('\n');
        }
        write_block(&self.main, 0, &mut out);
        match out.contains("text_bytes of") {
            true => format!("use text\n\n{out}"),
            false => out,
        }
    }
}

/// The number of a field of a shape, as different shapes can have fields with
/// the same name.
fn packed(shape: usize, field: usize) -> usize {
    (shape + 1) * 100 + field
}

fn unpacked(field: usize) -> (usize, usize) {
    (field / 100 - 1, field % 100)
}

fn shape_name(choice: usize, shape: usize) -> String {
    format!("Shape{choice}x{shape}")
}

fn type_name(ty: &Type) -> String {
    match ty {
        Type::Int => "Int".into(),
        Type::Byte => "UInt8".into(),
        Type::Float => "Float".into(),
        Type::Bool => "Bool".into(),
        Type::Text => "Text".into(),
        Type::List(item) => match **item {
            Type::Maybe(_) => format!("List of ({})", type_name(item)),
            _ => format!("List of {}", type_name(item)),
        },
        Type::Map(value) => format!("Map of Text to {}", type_name(value)),
        Type::Thing(thing) => format!("Thing{thing}"),
        Type::Choice(choice) => format!("Choice{choice}"),
        Type::Maybe(inner) => format!("{} or nothing", type_name(inner)),
    }
}

/// A line that can end with a block after `otherwise`.
fn write_line(before: &str, value: &Expression, depth: usize, out: &mut String) {
    let indent = "    ".repeat(depth);
    let Expression::Otherwise(left, Instead::Block(block)) = value else {
        let _ = writeln!(out, "{indent}{before}{}", source(value));
        return;
    };
    let _ = write!(out, "{indent}{before}{} otherwise", before_otherwise(left));
    let mut inner = String::new();
    write_block(block, depth + 1, &mut inner);
    let leaves = matches!(
        block[0],
        Statement::Break | Statement::Continue | Statement::Return(_) | Statement::Fail(_)
    );
    match leaves && inner.lines().count() == 1 {
        true => {
            let _ = writeln!(out, " {}", inner.trim());
        }
        false => {
            let _ = write!(out, "\n{inner}");
        }
    }
}

fn before_otherwise(value: &Expression) -> String {
    match value {
        Expression::Otherwise(..) => argument(value),
        _ => source(value),
    }
}

fn write_block(block: &[Statement], depth: usize, out: &mut String) {
    let indent = "    ".repeat(depth);
    for statement in block {
        let _ = match statement {
            Statement::Store(place, None, value) => {
                write_line(&format!("{} = ", written(place)), value, depth, out);
                Ok(())
            }
            Statement::Store(place, Some(ty), value) => {
                let (name, ty) = (&place.name, type_name(ty));
                write_line(&format!("{name}: {ty} = "), value, depth, out);
                Ok(())
            }
            Statement::Add(value, list) => {
                let (value, list) = (argument(value), written(list));
                writeln!(out, "{indent}add {value} to changing {list}")
            }
            Statement::Print(value) => {
                write_line("print ", value, depth, out);
                Ok(())
            }
            Statement::Do(value) => {
                write_line("", value, depth, out);
                Ok(())
            }
            Statement::Match(place, choice, arms) => {
                let _ = writeln!(out, "{indent}match {}", written(place));
                for (shapes, body) in arms {
                    let names: Vec<String> = shapes
                        .iter()
                        .map(|shape| shape_name(*choice, *shape))
                        .collect();
                    let _ = match names.is_empty() {
                        true => writeln!(out, "{indent}    else"),
                        false => writeln!(out, "{indent}    {}", names.join(" or ")),
                    };
                    write_block(body, depth + 2, out);
                }
                Ok(())
            }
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
            Statement::Return(Some(value)) => {
                write_line("return ", value, depth, out);
                Ok(())
            }
            Statement::Fail(reason) => writeln!(out, "{indent}fail {}", source(reason)),
        };
    }
}

fn written(place: &Place) -> String {
    let mut out = place.name.clone();
    for step in &place.steps {
        out = match step {
            Step::Inside => out,
            Step::Is(_) => unreachable!("only facts have this"),
            Step::Field(field) => format!("{out}.f{}", field % 100),
            Step::Item(At::Position(n)) => format!("{out}[{n}]"),
            Step::Item(At::Named(name) | At::KeyNamed(name)) => format!("{out}[{name}]"),
            Step::Item(At::Key(key)) => format!("{out}[{}]", show_text(key)),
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
        Expression::Bytes(text) => format!("text_bytes of {}", argument(text)),
        Expression::Longer(place, value) => {
            format!("\"{{{}}}<{{{}}}>\"", written(place), source(value))
        }
        Expression::IsIn(wanted, place) => format!("{} is in {}", source(wanted), written(place)),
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
        Expression::Map(entries) => {
            let entries = entries.iter();
            let entries: Vec<String> = entries
                .map(|(key, value)| format!("{}: {}", show_text(key), source(value)))
                .collect();
            format!("[{}]", entries.join(", "))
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
                At::Named(name) | At::KeyNamed(name) => name.clone(),
                At::Key(key) => show_text(key),
                At::Last => format!("(count of {list} - 1)"),
            };
            format!("remove at {at} from changing {list}")
        }
        Expression::Nothing => "nothing".into(),
        Expression::Shape(choice, shape, fields) => {
            let fields = fields.iter().enumerate();
            let fields: Vec<String> = fields
                .map(|(at, value)| format!("f{at}: {}", source(value)))
                .collect();
            match fields.is_empty() {
                true => shape_name(*choice, *shape),
                false => format!("{}({})", shape_name(*choice, *shape), fields.join(", ")),
            }
        }
        Expression::IsShape(place, choice, shape, is) => {
            let is = if *is { "is" } else { "is not" };
            format!("{} {is} {}", written(place), shape_name(*choice, *shape))
        }
        Expression::IsNothing(place, true) => format!("{} is nothing", written(place)),
        Expression::IsNothing(place, false) => format!("{} is not nothing", written(place)),
        Expression::Otherwise(left, Instead::Value(right)) => {
            format!("{} otherwise {}", before_otherwise(left), source(right))
        }
        Expression::Otherwise(_, Instead::Block(_)) => {
            unreachable!("a block only comes at the end of a line")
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
        | Expression::IsIn(..)
        | Expression::Count(_)
        | Expression::Bytes(_)
        | Expression::Call(..)
        | Expression::IsNothing(..)
        | Expression::IsShape(..)
        | Expression::Otherwise(..)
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
    Map(Entries),
    Thing(usize, Vec<Value>),
    Shape(usize, usize, Vec<Value>),
    /// A value that may be missing, and is. When it is there, it is that value.
    Nothing,
    /// It was given away.
    Empty,
}

/// What is in a map, in the order it was added. That doesn't matter for
/// whether two are the same.
#[derive(Clone)]
struct Entries(Vec<(String, Value)>);

impl PartialEq for Entries {
    fn eq(&self, other: &Entries) -> bool {
        let has = |(key, value): &(String, Value)| other.get(key) == Some(value);
        self.0.len() == other.0.len() && self.0.iter().all(has)
    }
}

impl Entries {
    fn get(&self, wanted: &str) -> Option<&Value> {
        let found = self.0.iter().find(|(key, _)| key == wanted);
        found.map(|(_, value)| value)
    }

    fn store(&mut self, wanted: &str, value: Value) {
        let at = self.0.iter().position(|(key, _)| key == wanted);
        match (at, value) {
            (Some(at), Value::Nothing) => {
                self.0.remove(at);
            }
            (None, Value::Nothing) => {}
            (Some(at), value) => self.0[at].1 = value,
            (None, value) => self.0.push((wanted.into(), value)),
        }
    }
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
            Value::Map(entries) => {
                let entries = entries.0.iter();
                let entries: Vec<String> = entries
                    .map(|(key, value)| format!("{}: {}", show_text(key), value.show()))
                    .collect();
                format!("[{}]", entries.join(", "))
            }
            Value::Thing(thing, fields) => {
                let fields = fields.iter().enumerate();
                let fields: Vec<String> = fields
                    .map(|(at, value)| format!("f{at}: {}", value.show()))
                    .collect();
                format!("Thing{thing}({})", fields.join(", "))
            }
            Value::Shape(choice, shape, fields) => {
                let fields = fields.iter().enumerate();
                let fields: Vec<String> = fields
                    .map(|(at, value)| format!("f{at}: {}", value.show()))
                    .collect();
                match fields.is_empty() {
                    true => shape_name(*choice, *shape),
                    false => format!("{}({})", shape_name(*choice, *shape), fields.join(", ")),
                }
            }
            Value::Nothing => "nothing".into(),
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
            Value::Map(entries) => entries.0.iter().any(|(_, value)| value.has_empty()),
            Value::Thing(_, fields) | Value::Shape(_, _, fields) => {
                fields.iter().any(Value::has_empty)
            }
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
    /// `fail`, with its reason.
    Fail(String),
    /// It used something that was given away.
    Unsound(String),
    /// It would run for too long.
    TooLong,
}

type Run<T> = Result<T, Exit>;
type Names = HashMap<String, Value>;

/// A step whose position is worked out.
#[derive(Clone)]
enum Known {
    Field(usize),
    /// `None` is before the first item.
    Item(Option<usize>),
    Key(String),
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
            (Value::Shape(_, shape, fields), Known::Field(field)) => {
                let (wanted, field) = unpacked(*field);
                if wanted != *shape {
                    let message = format!("a field of shape {wanted} in {name}, which has {shape}");
                    return Err(Exit::Unsound(message));
                }
                &mut fields[field]
            }
            (Value::Map(entries), Known::Key(wanted)) => {
                let found = entries.0.iter_mut().find(|(key, _)| key == wanted);
                match found {
                    Some((_, value)) => value,
                    // Nobody stores into this one.
                    None => Box::leak(Box::new(Value::Nothing)),
                }
            }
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
                Step::Inside => match reach(names, &place.name, &known)? {
                    Value::Nothing => {
                        return Err(Exit::Unsound(format!(
                            "{}, which is nothing",
                            written(place)
                        )));
                    }
                    _ => continue,
                },
                Step::Is(_) => unreachable!("only facts have this"),
                Step::Field(field) => Known::Field(*field),
                Step::Item(At::Position(n)) => Known::Item(Some(*n)),
                Step::Item(At::Key(key)) => Known::Key(key.to_string()),
                Step::Item(At::KeyNamed(name)) => match &names[name] {
                    Value::Text(key) => Known::Key(key.clone()),
                    Value::Empty => return Err(Exit::Unsound(name.clone())),
                    _ => unreachable!("only texts are keys"),
                },
                Step::Item(At::Named(name)) => match names[name] {
                    Value::Whole(n) => Known::Item(usize::try_from(n).ok()),
                    _ => unreachable!("only these are positions"),
                },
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

    fn shape(&mut self, names: &mut Names, place: &Place) -> Run<usize> {
        match self.read(names, place)? {
            Value::Shape(_, shape, _) => Ok(shape),
            _ => unreachable!("only choices have a shape"),
        }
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
            Expression::Bytes(text) => {
                let text = self.value(names, text)?.print();
                Value::List(text.bytes().map(Value::Byte).collect())
            }
            Expression::Longer(place, value) => {
                let text = self.read(names, place)?.print();
                Value::Text(format!("{text}<{}>", self.value(names, value)?.print()))
            }
            Expression::IsIn(wanted, place) => {
                let wanted = self.value(names, wanted)?;
                Value::Bool(match (self.read(names, place)?, wanted) {
                    (Value::Text(text), Value::Text(wanted)) => text.contains(&wanted),
                    (Value::List(items), wanted) => items.contains(&wanted),
                    (Value::Map(entries), Value::Text(wanted)) => entries.get(&wanted).is_some(),
                    _ => unreachable!("only these have something in them"),
                })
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
            Expression::Map(written) => {
                let mut entries = Entries(Vec::new());
                for (key, value) in written {
                    entries.store(key, self.value(names, value)?);
                }
                Value::Map(entries)
            }
            Expression::Thing(thing, fields) => {
                let fields = fields.iter().map(|field| self.value(names, field));
                Value::Thing(*thing, fields.collect::<Run<_>>()?)
            }
            Expression::Call(function, arguments) => self
                .call(names, *function, arguments)?
                .unwrap_or(Value::Empty),
            Expression::Remove(at, list) => {
                let last = Step::Item(at.clone());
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
            Expression::Nothing => Value::Nothing,
            Expression::Shape(choice, shape, fields) => {
                let fields = fields.iter().map(|field| self.value(names, field));
                Value::Shape(*choice, *shape, fields.collect::<Run<_>>()?)
            }
            Expression::IsShape(place, _, shape, is) => {
                Value::Bool((self.shape(names, place)? == *shape) == *is)
            }
            Expression::IsNothing(place, is_nothing) => {
                let is_missing = matches!(self.read(names, place)?, Value::Nothing);
                Value::Bool(is_missing == *is_nothing)
            }
            Expression::Otherwise(left, instead) => {
                let reason = match self.value(names, left) {
                    Ok(Value::Nothing) => None,
                    Err(Exit::Fail(reason)) => Some(Value::Text(reason)),
                    other => return other,
                };
                let is_failure = reason.is_some();
                let outer = names.remove(PROBLEM);
                names.extend(reason.map(|reason| (PROBLEM.to_string(), reason)));
                if !is_failure && let Some(outer) = &outer {
                    // A missing value has no reason of its own.
                    names.insert(PROBLEM.into(), outer.clone());
                }
                let value = match instead {
                    Instead::Value(value) => self.value(names, value)?,
                    Instead::Block(block) => {
                        self.block(names, block)?;
                        Value::Empty
                    }
                };
                if is_failure {
                    names.remove(PROBLEM);
                    names.extend(outer.map(|outer| (PROBLEM.to_string(), outer)));
                }
                value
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
            Ok(()) => Ok(None),
            Err(Exit::Return(value)) => Ok(value),
            Err(Exit::Fail(reason)) => Err(Exit::Fail(reason)),
            Err(other) => return Err(other),
        };
        for (parameter, name, known) in changed {
            let value = inner.remove(parameter).expect("it was put in above");
            if value.has_empty() {
                return Err(Exit::Unsound(format!("{parameter}, at the end of a call")));
            }
            *reach(names, name, &known)? = value;
        }
        result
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
                if let [around @ .., Known::Key(key)] = &known[..] {
                    match reach(names, &place.name, around)? {
                        Value::Map(entries) => entries.store(key, value),
                        _ => return Err(Exit::Unsound(written(place))),
                    }
                    return Ok(());
                }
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
            Statement::Match(place, _, arms) => {
                let shape = self.shape(names, place)?;
                let arm = arms
                    .iter()
                    .find(|(shapes, _)| shapes.is_empty() || shapes.contains(&shape));
                let (_, body) = arm.expect("every shape has a block");
                self.block(names, body)?;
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
                let items = match self.value(names, list)? {
                    Value::List(items) => items,
                    Value::Map(entries) => {
                        let keys = entries.0.into_iter().map(|(key, _)| Value::Text(key));
                        keys.collect()
                    }
                    Value::Text(text) => {
                        let letters = text.chars().map(|letter| Value::Text(letter.into()));
                        letters.collect()
                    }
                    _ => unreachable!("loops go through lists and texts"),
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
            Statement::Fail(reason) => {
                return Err(Exit::Fail(self.value(names, reason)?.print()));
            }
        }
        Ok(())
    }
}

fn count(list: &Value, place: &Place) -> Run<usize> {
    match list {
        Value::List(items) => Ok(items.len()),
        Value::Map(entries) => Ok(entries.0.len()),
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
    /// `problem`, which can be given away but not stored into.
    Reason,
}

const PROBLEM: &str = "problem";

/// Whether it is a value that may be missing, or a list of those.
fn has_gaps(ty: &Type) -> bool {
    match ty {
        Type::List(item) | Type::Map(item) => has_gaps(item),
        _ => matches!(ty, Type::Maybe(_)),
    }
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
    let steps = place.steps.iter();
    let steps = steps.filter(|step| !matches!(step, Step::Inside));
    let fields = steps.map_while(|step| match step {
        Step::Field(field) => Some(*field),
        _ => None,
    });
    (place.name.clone(), fields.collect())
}

/// A name and steps in it that lead to a value that may be missing.
type Checked = (String, Vec<Step>);

fn checked(name: &str, steps: &[Step]) -> Checked {
    let steps = steps.iter().filter(|step| **step != Step::Inside);
    (name.into(), steps.cloned().collect())
}

/// Whether the place is the same one for as long as nothing in it changes.
fn can_be_checked(place: &Place) -> bool {
    !place.steps.contains(&Step::Item(At::Last))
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
    /// What may be missing in general, but is there now. The compiler may know
    /// about more.
    there: Vec<Checked>,
    /// How many `otherwise` are around this place, and how many loops there
    /// were outside the innermost one that has a `problem`.
    handlers: usize,
    reason_loops: usize,
    /// What this line has used so far.
    line: Vec<Fields>,
    /// What this line changes.
    changing: Vec<String>,
    loops: Vec<Loop>,
    /// Inside a function, what it returns.
    result: Option<Option<Type>>,
    can_fail: bool,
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
            there: Vec::new(),
            handlers: 0,
            reason_loops: 0,
            line: Vec::new(),
            changing: Vec::new(),
            loops: Vec::new(),
            result: None,
            can_fail: false,
            gives: true,
            ended: false,
        };
        for _ in 0..1 + generator.random.below(3) {
            let fields = 1 + generator.random.below(3);
            let fields = (0..fields).map(|_| generator.any_type(2)).collect();
            generator.program.things.push(fields);
        }
        for _ in 0..1 + generator.random.below(2) {
            let shapes = 1 + generator.random.below(4);
            let shapes = (0..shapes)
                .map(|_| {
                    let fields = generator.random.below(3);
                    (0..fields).map(|_| generator.any_type(2)).collect()
                })
                .collect();
            generator.program.choices.push(shapes);
        }
        for _ in 0..generator.random.below(5) {
            generator.function();
        }
        generator.result = None;
        generator.can_fail = true;
        generator.there.clear();
        generator.scopes = vec![Vec::new()];
        let mut main = generator.block(3);
        while main.len() < 8 && !generator.ended {
            main.extend(generator.block(3));
        }
        // Show everything that is left.
        for name in generator.scopes[0].clone() {
            let place = Place {
                name: name.name,
                steps: Vec::new(),
            };
            let fields = fields_of(&place);
            if generator.ended || generator.empty.iter().any(|empty| overlap(empty, &fields)) {
                continue;
            }
            main.push(match &name.ty {
                Type::Maybe(_) => {
                    let condition = Expression::IsNothing(place.clone(), false);
                    let show = Statement::Print(Expression::Place(place));
                    Statement::If(condition, vec![show], None)
                }
                _ => Statement::Print(Expression::Place(place)),
            });
        }
        generator.program.main = main;
        (generator.program, careless)
    }

    fn any_type(&mut self, depth: usize) -> Type {
        let ty = self.present_type(depth);
        match self.random.chance(20) {
            true => Type::Maybe(Box::new(ty)),
            false => ty,
        }
    }

    /// A type whose values are always there.
    fn present_type(&mut self, depth: usize) -> Type {
        let single = [Type::Int, Type::Byte, Type::Float, Type::Bool, Type::Text];
        match self.random.below(12) {
            0..=1 => single[self.random.below(5)].clone(),
            2..=4 => Type::Text,
            5 if depth > 0 && self.random.chance(60) => {
                Type::Map(Box::new(self.present_type(depth - 1)))
            }
            5..=7 if depth > 0 && self.random.chance(30) => Type::List(Box::new(Type::Byte)),
            5..=7 if depth > 0 => Type::List(Box::new(self.any_type(depth - 1))),
            8..=9 if !self.program.things.is_empty() => {
                Type::Thing(self.random.below(self.program.things.len()))
            }
            10..=11 if !self.program.choices.is_empty() => {
                Type::Choice(self.random.below(self.program.choices.len()))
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
        self.can_fail = !matches!(result, Some(Type::Maybe(_))) && self.random.chance(40);
        self.scopes = vec![scope];
        self.there.clear();
        self.empty.clear();
        self.ended = false;
        let mut body = self.block(2);
        if !self.ended {
            body.extend(self.returning(result.is_some(), false));
        }
        self.ended = false;
        self.program.functions.push(Function {
            parameters,
            result,
            can_fail: self.can_fail,
            body,
        });
    }

    /// Ends the function, after filling what was lent to it.
    fn returning(&mut self, writes_return: bool, fails: bool) -> Vec<Statement> {
        let lent = self.scopes[0].clone();
        let is_lent = |empty: &Fields| {
            (lent.iter()).any(|name| name.kind == Kind::Lent && name.name == empty.0)
        };
        let mut statements = self.fill_all(is_lent);
        if !writes_return {
            return statements;
        }
        let result = match fails {
            true => Some(Type::Text),
            false => self.result.clone().expect("only functions return"),
        };
        let value = result.map(|ty| {
            let own = self.places(&ty, Use::Give);
            let own = own.into_iter().filter(|place| {
                let mut names = self.scopes.iter().flatten();
                let owns = [Kind::Own, Kind::Reason];
                names.any(|name| name.name == place.name && owns.contains(&name.kind))
            });
            let own = own.collect();
            match self.random.pick(own) {
                Some(place) if self.random.chance(60) => Expression::Place(place),
                _ => {
                    let gives = std::mem::replace(&mut self.gives, false);
                    let value = match fails {
                        true => self.new_value(&ty, 1),
                        false => self.whole_or_own(&ty),
                    };
                    self.gives = gives;
                    value
                }
            }
        });
        statements.push(match value {
            Some(reason) if fails => Statement::Fail(reason),
            value => Statement::Return(value),
        });
        self.ended = true;
        statements
    }

    /// New values for the empty places that something still counts on.
    fn fill_all(&mut self, counts: impl Fn(&Fields) -> bool) -> Vec<Statement> {
        let (mut fill, rest): (Vec<Fields>, _) =
            self.empty.drain(..).partition(|empty| counts(empty));
        self.empty = rest;
        for (name, fields) in &mut fill {
            let mut ty = self.find(name).ty.clone();
            for at in 0..fields.len() {
                if let Type::Maybe(inner) = ty {
                    // Outside the check, only all of it can get a new value.
                    let steps = fields[..at].iter().map(|field| Step::Field(*field));
                    if !self.there.contains(&(name.clone(), steps.collect())) {
                        fields.truncate(at);
                        break;
                    }
                    ty = *inner;
                }
                if let Type::Choice(_) = ty {
                    // The same goes for a shape.
                    let mut steps: Vec<Step> = fields[..at]
                        .iter()
                        .map(|field| Step::Field(*field))
                        .collect();
                    steps.push(Step::Is(unpacked(fields[at]).0));
                    if !self.there.contains(&(name.clone(), steps)) {
                        fields.truncate(at);
                        break;
                    }
                }
                ty = self.program.part(&ty, fields[at]);
            }
        }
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
                if let Type::Maybe(inner) = ty {
                    ty = *inner;
                }
                ty = self.program.part(&ty, *field);
            }
            let place = Place {
                name: name.clone(),
                steps: fields.iter().map(|field| Step::Field(*field)).collect(),
            };
            let value = self.own(&ty, 1);
            self.changed(&place.name);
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
                let grows = ty == Type::Text && self.random.chance(40);
                let value = match grows && self.allows(&place, Use::Look) {
                    true => {
                        let added = self.present_type(1);
                        let added = self.clear(&added, 0).unwrap_or(Expression::Whole(7));
                        Expression::Longer(place.clone(), Box::new(added))
                    }
                    false => self.whole_or_own(&ty),
                };
                if let Expression::Give(given) = &value
                    && written(given) == written(&place)
                {
                    return None;
                }
                if !self.allows(&place, Use::Fill) || !self.still_there(&place) {
                    return None;
                }
                let fields = fields_of(&place);
                let is_whole = !place.steps.iter().any(|step| matches!(step, Step::Item(_)));
                self.empty
                    .retain(|empty| !(is_whole && contains(&fields, empty)));
                self.changed(&place.name);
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
                self.changed(&place.name);
                vec![Statement::Add(value, place)]
            }
            12..=13 => {
                let list = Type::List(Box::new(ty));
                let places = self.places(&list, Use::Change);
                let place = self.random.pick(places)?;
                self.changed(&place.name);
                vec![Statement::Do(Expression::Remove(self.position(), place))]
            }
            14..=15 => vec![Statement::Print(self.printed(&ty)?)],
            16 => {
                let functions = self.functions(|result| result.is_none());
                let function = self.random.pick(functions)?;
                let call = self.call(function, 2, true)?;
                let call = match self.program.functions[function].can_fail {
                    true => {
                        let goes_on = self.random.chance(50);
                        let block = self.handler(true, goes_on);
                        Expression::Otherwise(Box::new(call), Instead::Block(block))
                    }
                    false => call,
                };
                vec![Statement::Do(call)]
            }
            17..=19 if depth > 0 => {
                if self.random.chance(40)
                    && let Some(statement) = self.match_statement(depth)
                {
                    return Some(vec![statement]);
                }
                return self.if_statement(depth);
            }
            20..=22 if depth > 0 => self.loop_statement(depth, ty),
            23 if depth < 3 => match (&self.result, self.loops.is_empty()) {
                (Some(_), true) => {
                    let fails = self.can_fail && self.random.chance(40);
                    self.returning(true, fails)
                }
                (None, true) if self.random.chance(10) => self.returning(true, true),
                (None, true) => return None,
                (Some(_), _) if self.random.chance(30) => {
                    let fails = self.can_fail && self.random.chance(40);
                    self.returning(true, fails)
                }
                _ => self.leave_loop(),
            },
            _ => vec![Statement::Print(self.printed(&ty)?)],
        })
    }

    /// Something in this name got a new value.
    fn changed(&mut self, name: &str) {
        if self.slip() {
            return;
        }
        let position = Step::Item(At::Named(name.into()));
        let key = Step::Item(At::KeyNamed(name.into()));
        self.there.retain(|(there, steps)| {
            there != name && !steps.contains(&position) && !steps.contains(&key)
        });
    }

    /// Whether everything that this place is in is still there.
    fn still_there(&mut self, place: &Place) -> bool {
        let mut steps = place.steps.iter().enumerate();
        steps.all(|(at, step)| {
            *step != Step::Inside || {
                let around = checked(&place.name, &place.steps[..at]);
                self.there.contains(&around)
            }
        }) || self.slip()
    }

    /// A value whose type is clear without its place. That isn't so for a list
    /// with gaps that is written out.
    fn clear(&mut self, ty: &Type, depth: usize) -> Option<Expression> {
        if !has_gaps(ty) {
            return Some(self.look(ty, depth));
        }
        let places = self.places(ty, Use::Look);
        let place = self.random.pick(places)?;
        self.used(&place, ty);
        Some(Expression::Place(place))
    }

    fn printed(&mut self, ty: &Type) -> Option<Expression> {
        if let Type::Maybe(inner) = ty {
            let value = self.maybe(inner, false, true)?;
            return Some(self.or_instead(value, inner, false, true));
        }
        if self.random.chance(50) {
            return self.clear(ty, 2);
        }
        // The new parts of a value can be handed over, but not all of it.
        match self.whole_or_own(ty) {
            Expression::Give(_) | Expression::Otherwise(..) => None,
            Expression::List(_) | Expression::Map(_) if has_gaps(ty) => None,
            value => Some(value),
        }
    }

    /// What is after an `otherwise`. It leaves, unless it `goes_on`.
    fn handler(&mut self, is_failure: bool, goes_on: bool) -> Vec<Statement> {
        let (empty, there) = (self.empty.clone(), self.there.clone());
        let (line, changing) = (self.line.clone(), self.changing.clone());
        let gives = std::mem::replace(&mut self.gives, true);
        let reason = self.start_handler(is_failure);
        let mut block = Vec::new();
        if goes_on || self.random.chance(40) {
            block = self.block(0);
        }
        if !goes_on && !self.ended {
            self.line.clear();
            self.changing.clear();
            block.extend(match (&self.result, self.loops.is_empty()) {
                (_, false) if self.random.chance(60) => self.leave_loop(),
                (Some(_), _) => {
                    let fails = self.can_fail && self.random.chance(50);
                    self.returning(true, fails)
                }
                (None, _) => self.returning(true, true),
            });
        }
        self.end_handler(reason);
        (self.line, self.changing) = (line, changing);
        self.gives = gives;
        match std::mem::take(&mut self.ended) {
            true => (self.empty, self.there) = (empty, there),
            false => {
                self.empty.extend(empty);
                self.there.retain(|known| there.contains(known));
            }
        }
        block
    }

    /// Opens a scope that has `problem`, and hides the one from outside.
    fn start_handler(&mut self, is_failure: bool) -> (Vec<Vec<Name>>, Vec<Fields>, usize) {
        self.handlers += 1;
        let outer = (self.scopes.clone(), self.empty.clone(), self.reason_loops);
        self.scopes.push(Vec::new());
        if is_failure {
            for scope in &mut self.scopes {
                scope.retain(|name| name.name != PROBLEM);
            }
            self.empty.retain(|empty| empty.0 != PROBLEM);
            self.create(PROBLEM, Type::Text, Kind::Reason);
            self.reason_loops = self.loops.len();
        }
        outer
    }

    fn end_handler(&mut self, (scopes, empty, loops): (Vec<Vec<Name>>, Vec<Fields>, usize)) {
        self.handlers -= 1;
        let had_own = self
            .scopes
            .last()
            .is_some_and(|scope| scope.iter().any(|name| name.name == PROBLEM));
        self.close();
        self.scopes = scopes;
        if had_own {
            let hidden = empty.into_iter().filter(|empty| empty.0 == PROBLEM);
            self.empty.extend(hidden);
        }
        self.reason_loops = loops;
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
        let mut condition = self.look(&Type::Bool, 2);
        // What is known to be there if it is true, and if it is false.
        let mut known = [None, None];
        if self.random.chance(50) {
            let ty = Type::Maybe(Box::new(self.present_type(2)));
            let places = self.places(&ty, Use::Look);
            if let Some(place) = self.random.pick(places) {
                let is_nothing = self.random.chance(40);
                if can_be_checked(&place) {
                    known[usize::from(is_nothing)] = Some(checked(&place.name, &place.steps));
                }
                condition = Expression::IsNothing(place, is_nothing);
            }
        } else if self.random.chance(50) {
            let choice = self.random.below(self.program.choices.len());
            let places = self.places(&Type::Choice(choice), Use::Look);
            if let Some(place) = self.random.pick(places) {
                let is = self.random.chance(60);
                let shape = self.random.below(self.program.choices[choice].len());
                if can_be_checked(&place) {
                    let (name, mut steps) = checked(&place.name, &place.steps);
                    steps.push(Step::Is(shape));
                    known[usize::from(!is)] = Some((name, steps));
                }
                condition = Expression::IsShape(place, choice, shape, is);
            }
        }
        let before = self.empty.clone();
        let there_before = self.there.clone();
        let mut ways_there = Vec::new();
        // Sometimes both branches create the same name, which then lives on.
        let shared = self.random.chance(25).then(|| {
            let (name, ty) = (self.new_name(), self.any_type(2));
            (name, ty)
        });
        let branches = 1 + usize::from(shared.is_some() || self.random.chance(60));
        let mut ways_out = Vec::new();
        let mut blocks = Vec::new();
        for branch in 0..branches {
            self.line.clear();
            self.changing.clear();
            self.there = there_before.clone();
            self.learn(&known, branch);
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
                ways_there.push(self.there.clone());
            }
            blocks.push(block);
            self.empty = before.clone();
            self.ended = false;
        }
        if branches == 1 {
            ways_out.push(before);
            self.there = there_before;
            self.learn(&known, 1);
            ways_there.push(self.there.clone());
        }
        self.there = ways_there.pop().unwrap_or_default();
        self.there
            .retain(|known| ways_there.iter().all(|way| way.contains(known)));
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

    /// Forgets which shape a place has, because a check says something else.
    fn forget_shape(&mut self, name: &str, around: &[Step]) {
        self.there.retain(|(there, steps)| {
            let is_shape = steps.len() == around.len() + 1
                && steps.starts_with(around)
                && matches!(steps.last(), Some(Step::Is(_)));
            there != name || !is_shape
        });
    }

    fn match_statement(&mut self, depth: usize) -> Option<Statement> {
        let choice = self.random.below(self.program.choices.len());
        let places = self.places(&Type::Choice(choice), Use::Look);
        let place = self.random.pick(places).filter(can_be_checked)?;
        let count = self.program.choices[choice].len();
        // Some blocks are for several shapes, and the last can be for the rest.
        let mut arms: Vec<Vec<usize>> = Vec::new();
        for shape in 0..count {
            match arms.last_mut() {
                Some(last) if self.random.chance(20) => last.push(shape),
                _ => arms.push(vec![shape]),
            }
        }
        if arms.len() > 1 && self.random.chance(40) {
            *arms.last_mut().expect("there are some") = Vec::new();
        }
        let (before, there_before) = (self.empty.clone(), self.there.clone());
        let (mut ways_out, mut ways_there) = (Vec::new(), Vec::new());
        let mut blocks = Vec::new();
        for shapes in arms {
            self.line.clear();
            self.changing.clear();
            self.there = there_before.clone();
            let (name, mut steps) = checked(&place.name, &place.steps);
            self.forget_shape(&name, &steps);
            if let [shape] = shapes[..] {
                steps.push(Step::Is(shape));
                self.there.push((name, steps));
            }
            let block = self.inner_block(depth);
            self.close();
            if !self.ended {
                ways_out.push(self.empty.clone());
                ways_there.push(self.there.clone());
            }
            blocks.push((shapes, block));
            self.empty = before.clone();
            self.ended = false;
        }
        self.there = ways_there.pop().unwrap_or_default();
        self.there
            .retain(|known| ways_there.iter().all(|way| way.contains(known)));
        self.ended = ways_out.is_empty();
        self.empty = ways_out.concat();
        Some(Statement::Match(place, choice, blocks))
    }

    /// What a check says on one of its two paths. On the other one the value is
    /// missing, whatever was known before.
    fn learn(&mut self, known: &[Option<Checked>; 2], path: usize) {
        if let Some((name, steps)) = &known[path]
            && let [around @ .., Step::Is(_)] = &steps[..]
        {
            self.forget_shape(name, around);
        }
        self.there.extend(known[path].clone());
        if let Some((name, steps)) = &known[1 - path] {
            self.there
                .retain(|there| there.0 != *name || !there.1.starts_with(steps));
        }
    }

    fn loop_statement(&mut self, depth: usize, ty: Type) -> Vec<Statement> {
        let name = self.new_name();
        let looped = self.looped.len();
        let mut kind = self.random.below(3);
        let mut list = None;
        let is_text = kind == 0 && self.random.chance(30);
        let is_map = is_text && self.random.chance(40);
        let ty = if is_text { Type::Text } else { ty };
        if has_gaps(&ty) {
            // Written out, the list wouldn't say what is missing.
            let of = Type::List(Box::new(ty.clone()));
            if self.places(&of, Use::Look).is_empty() {
                kind = 2;
            }
        }
        if kind == 0 {
            let of = match is_text {
                true if is_map => Type::Map(Box::new(self.present_type(1))),
                true => Type::Text,
                false => Type::List(Box::new(ty.clone())),
            };
            let places = self.places(&of, Use::Look);
            list = Some(match self.random.pick(places) {
                Some(place) => {
                    self.looped.push(fields_of(&place));
                    Expression::Place(place)
                }
                None if is_map => Expression::Map(vec![("a", Expression::Whole(1))]),
                None if is_text => self.new_value(&Type::Text, 1),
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
        // What the loop changes isn't known yet.
        if !self.slip() {
            self.there.clear();
        }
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
        self.there.clear();
        self.ended = false;
        let times = self.random.below(4);
        vec![match (kind, list) {
            (_, Some(list)) => Statement::ForEach(name, list, body),
            (1, _) => Statement::While(name, times, body),
            _ => Statement::Repeat(name, times.max(1), body),
        }]
    }

    // Places

    fn key(&mut self) -> At {
        let names = self.scopes.iter().flatten();
        let texts = names.filter(|name| name.ty == Type::Text);
        let texts: Vec<String> = texts.map(|name| name.name.clone()).collect();
        if self.random.chance(30)
            && let Some(name) = self.random.pick(texts)
        {
            let is_empty = self.empty.iter().any(|(empty, _)| *empty == name);
            if (!is_empty && !self.changing.contains(&name)) || self.slip() {
                return At::KeyNamed(name);
            }
        }
        At::Key(["hen", "", "été"][self.random.below(3)])
    }

    fn position(&mut self) -> At {
        // Loops count from a small number, so theirs are often good positions.
        let any = self.random.chance(20);
        let names = self.scopes.iter().flatten();
        let numbers =
            names.filter(|name| name.ty == Type::Int && (any || name.kind == Kind::Fixed));
        let numbers: Vec<String> = numbers.map(|name| name.name.clone()).collect();
        if self.random.chance(30)
            && let Some(name) = self.random.pick(numbers)
        {
            return At::Named(name);
        }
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
            let can = match (name.kind, for_use) {
                (_, Use::Look) => true,
                (Kind::Fixed, _) => false,
                // The next round of a loop would have none to give.
                (Kind::Reason, Use::Give) => self.loops.len() == self.reason_loops,
                (Kind::Reason, _) => false,
                _ => true,
            };
            if !can {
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
        // No function can change what may not be in a map.
        let is_entry = matches!(
            place.steps.last(),
            Some(Step::Item(At::Key(_) | At::KeyNamed(_)))
        );
        if ty == wanted && !(for_use == Use::Change && is_entry) && self.allows(&place, for_use) {
            found.push(place.clone());
        }
        if depth == 0 {
            return;
        }
        match ty {
            Type::Maybe(inner) if self.there.contains(&checked(&place.name, &place.steps)) => {
                let mut part = place;
                part.steps.push(Step::Inside);
                self.parts(part, inner, wanted, for_use, depth, found);
            }
            Type::Map(value) if for_use != Use::Give => {
                let mut part = place;
                part.steps.push(Step::Item(self.key()));
                let value = Type::Maybe(value.clone());
                self.parts(part, &value, wanted, for_use, depth - 1, found);
            }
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
            Type::Choice(choice) => {
                let shapes = self.program.choices[*choice].clone();
                let (name, steps) = checked(&place.name, &place.steps);
                let known = (0..shapes.len()).find(|shape| {
                    let mut steps = steps.clone();
                    steps.push(Step::Is(*shape));
                    self.there.contains(&(name.clone(), steps))
                });
                let Some(shape) = known else { return };
                for (field, ty) in shapes[shape].iter().enumerate() {
                    let mut part = place.clone();
                    part.steps.push(Step::Field(packed(shape, field)));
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
        let is_part_of_list = place.steps.iter().any(|step| matches!(step, Step::Item(_)));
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
                self.changed(&list.name);
                return Expression::Remove(self.position(), list);
            }
            let functions = self.functions(|result| result == Some(ty));
            if let Some(function) = self.random.pick(functions)
                && let Some(call) = self.call(function, 2, true)
            {
                return match self.program.functions[function].can_fail {
                    true => self.or_instead(call, ty, true, true),
                    false => call,
                };
            }
        }
        if self.random.chance(15)
            && !matches!(ty, Type::Maybe(_))
            && let Some(value) = self.maybe(ty, true, true)
        {
            return self.or_instead(value, ty, true, true);
        }
        self.own(ty, 2)
    }

    /// A value that may be missing, and is that type by itself. If it `keeps`
    /// the value, something new owns it.
    fn maybe(&mut self, inner: &Type, keeps: bool, whole: bool) -> Option<Expression> {
        let ty = Type::Maybe(Box::new(inner.clone()));
        let functions = self.functions(|result| result == Some(&ty));
        if self.random.chance(40)
            && let Some(function) = self.random.pick(functions)
            && let Some(call) = self.call(function, 1, whole)
        {
            return Some(call);
        }
        let list = Type::List(Box::new(ty.clone()));
        let lists = self.places(&list, Use::Change);
        if whole
            && self.random.chance(20)
            && let Some(list) = self.random.pick(lists)
        {
            self.changed(&list.name);
            return Some(Expression::Remove(self.position(), list));
        }
        if keeps && self.gives && self.random.chance(40) && !self.program.copies_freely(&ty) {
            let places = self.places(&ty, Use::Give);
            if let Some(place) = self.random.pick(places) {
                let fields = fields_of(&place);
                self.line.push(fields.clone());
                self.empty.push(fields);
                return Some(Expression::Give(place));
            }
        }
        let places = self.places(&ty, Use::Look);
        let place = self.random.pick(places)?;
        if keeps && !self.program.copies_freely(&ty) {
            return Some(Expression::Copy(place));
        }
        self.used(&place, &ty);
        Some(Expression::Place(place))
    }

    /// Adds an `otherwise` to a value that may be missing, or to a call that
    /// can fail.
    fn or_instead(&mut self, value: Expression, ty: &Type, keeps: bool, whole: bool) -> Expression {
        let is_failure = match &value {
            Expression::Call(function, _) => self.program.functions[*function].can_fail,
            _ => false,
        };
        // After "otherwise" it is missing.
        let there = self.there.clone();
        if let Expression::Place(place) | Expression::Copy(place) | Expression::Give(place) = &value
        {
            let missing = Some(checked(&place.name, &place.steps));
            self.learn(&[None, missing], 0);
        }
        let can_leave = self.handlers < 2 && (!self.loops.is_empty() || self.result.is_some());
        if whole && self.random.chance(50) && (can_leave || self.random.chance(20)) {
            let block = self.handler(is_failure, false);
            self.there = there;
            return Expression::Otherwise(Box::new(value), Instead::Block(block));
        }
        let empty = self.empty.clone();
        let reason = self.start_handler(is_failure);
        let instead = match keeps {
            _ if is_failure && *ty == Type::Text && self.random.chance(40) => {
                Expression::Place(Place {
                    name: PROBLEM.into(),
                    steps: Vec::new(),
                })
            }
            true => self.own(ty, 1),
            false => self.look(ty, 1),
        };
        self.end_handler(reason);
        self.empty.extend(empty);
        self.there = there;
        Expression::Otherwise(Box::new(value), Instead::Value(Box::new(instead)))
    }

    /// A value that something can keep.
    fn own(&mut self, ty: &Type, depth: usize) -> Expression {
        if self.program.copies_freely(ty) {
            return self.look(ty, depth);
        }
        if let Type::Maybe(inner) = ty
            && self.random.chance(40)
        {
            return self.own(inner, depth);
        }
        if depth > 0
            && self.random.chance(8)
            && !matches!(ty, Type::Maybe(_))
            && let Some(value) = self.maybe(ty, true, false)
        {
            return self.or_instead(value, ty, true, false);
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
        if let Type::Maybe(inner) = ty
            && self.random.chance(40)
        {
            return self.look(inner, depth);
        }
        if depth > 0
            && self.random.chance(12)
            && !matches!(ty, Type::Maybe(_))
            && let Some(value) = self.maybe(ty, false, false)
        {
            return self.or_instead(value, ty, false, false);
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
                if !self.program.functions[function].can_fail {
                    return call;
                }
                let empty = self.empty.clone();
                let reason = self.start_handler(true);
                let instead = Box::new(self.new_value(ty, depth - 1));
                self.end_handler(reason);
                self.empty.extend(empty);
                return Expression::Otherwise(Box::new(call), Instead::Value(instead));
            }
        }
        let deeper = depth.saturating_sub(1);
        match ty {
            Type::Int if depth > 0 && self.random.chance(50) => {
                let of = match self.random.chance(30) {
                    true => Type::Map(Box::new(self.present_type(1))),
                    false => Type::List(Box::new(self.any_type(1))),
                };
                let lists = self.places(&of, Use::Look);
                if let Some(list) = self.random.pick(lists) {
                    return Expression::Count(list);
                }
                self.math(ty, deeper)
            }
            Type::Float if depth > 0 && self.random.chance(40) => self.math(ty, deeper),
            Type::Bool if depth > 0 && self.random.chance(20) => {
                let (item, whole) = match self.random.chance(40) {
                    true if self.random.chance(50) => {
                        (Type::Text, Type::Map(Box::new(self.present_type(1))))
                    }
                    true => (Type::Text, Type::Text),
                    false => {
                        let item = self.present_type(1);
                        (item.clone(), Type::List(Box::new(item)))
                    }
                };
                let places = self.places(&whole, Use::Look);
                let Some(place) = self.random.pick(places) else {
                    return Expression::Bool(true);
                };
                self.used(&place, &whole);
                Expression::IsIn(Box::new(self.look(&item, 0)), place)
            }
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
                let ty = self.present_type(1);
                let value = self.clear(&ty, 0);
                match value.unwrap_or(Expression::Whole(7)) {
                    // Text in text would need no braces.
                    value @ (Expression::Text(_) | Expression::Insert(_)) => value,
                    value => Expression::Insert(Box::new(value)),
                }
            }
            Type::Text => {
                let texts = ["", "hen", "a \"b\"", "{x}", "été", "two\nlines"];
                Expression::Text(texts[self.random.below(6)])
            }
            Type::Map(value) => {
                let count = 1 + self.random.below(3);
                let mut entries = Vec::new();
                for _ in 0..count {
                    let key = ["hen", "", "été"][self.random.below(3)];
                    entries.push((key, self.own(value, deeper)));
                }
                Expression::Map(entries)
            }
            Type::List(item) if **item == Type::Byte && self.random.chance(75) => {
                Expression::Bytes(Box::new(self.look(&Type::Text, deeper)))
            }
            Type::List(item) => {
                let count = match depth {
                    0 => 1,
                    _ => 1 + self.random.below(3),
                };
                let items = (0..count).map(|_| self.own(item, deeper)).collect();
                Expression::List(items)
            }
            Type::Maybe(_) if self.random.chance(50) => Expression::Nothing,
            Type::Maybe(inner) => self.new_value(inner, depth),
            Type::Thing(thing) => {
                let fields = self.program.things[*thing].clone();
                let fields = fields.iter().map(|ty| self.own(ty, deeper)).collect();
                Expression::Thing(*thing, fields)
            }
            Type::Choice(choice) => {
                let shape = self.random.below(self.program.choices[*choice].len());
                let fields = self.program.choices[*choice][shape].clone();
                let fields = fields.iter().map(|ty| self.own(ty, deeper)).collect();
                Expression::Shape(*choice, shape, fields)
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
                    self.changed(&place.name);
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
    let mut command = Command::new(flowt_tests::flowt());
    command.args(arguments).current_dir(folder);
    command.env("FLOWT_BUILT_RUNTIMES", folder.join("runtimes"));
    command
}

/// The program's output, and the error that stopped it.
fn ending(output: &Output) -> (String, String) {
    let out = String::from_utf8_lossy(&output.stdout).into_owned();
    let error = String::from_utf8_lossy(&output.stderr);
    let word = error.split(' ').next().unwrap_or_default();
    let is_code = word.len() == 5 && word.starts_with("E0");
    let code = match is_code || error.is_empty() {
        true => word.to_string(),
        false => format!("ends {}", error.strip_suffix('\n').unwrap_or(&error)),
    };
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
        Err(Exit::Fail(reason)) => Ok(format!("ends {reason}")),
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
        // Mistakes with owners, and with checks that don't count any more.
        let slips = ["E03", "E0233", "E0246", "E0262"];
        let is_ownership = errors
            .lines()
            .filter(is_code)
            .all(|line| slips.iter().any(|code| line.starts_with(code)));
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
    if std::env::var_os("FLOWT_RANDOM_KEEP").is_none() {
        let _ = fs::remove_file(folder.join(&file));
    }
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
