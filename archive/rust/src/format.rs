//! The one official format, for `flowt fmt`, and what `flowt outline` shows
//! (SPEC.md section 13).
//!
//! It only looks at the tokens, so it also works on programs with mistakes. The
//! tokens come out as they went in: before anything is written, the new text is
//! read again and compared with the old one.

use std::collections::HashMap;
use std::ops::Range;

use crate::diagnostic::Diagnostic;
use crate::lexer;
use crate::library::Part;
use crate::source::{FileId, SourceFile};
use crate::token::{Symbol, Token, TokenKind, Word};

/// An `if` with one action goes on one line if it isn't longer than this.
const LONGEST_IF: usize = 80;

enum Line {
    Blank,
    Comment { level: usize, text: String },
    Code(Code),
}

/// A statement, or the first line of a block. Inside brackets it can go on for
/// several lines.
struct Code {
    level: usize,
    text: String,
    /// The comment after it, and the column it starts in.
    comment: Option<(usize, String)>,
    /// Which tokens it is made of.
    first: usize,
    last: usize,
}

pub enum Failure {
    /// The text can't be taken apart into tokens.
    Mistakes(Vec<Diagnostic>),
    /// The new text doesn't mean the same as the old one.
    Changed,
}

/// The file in the official format.
pub fn format(id: FileId, file: &SourceFile) -> Result<String, Failure> {
    let lexed = lexer::lex(id, file);
    if !lexed.errors.is_empty() {
        return Err(Failure::Mistakes(lexed.errors));
    }
    let format = Format {
        source: &file.text,
        tokens: &lexed.tokens,
    };
    let mut lines = format.lines();
    let removed = format.remove_unneeded_uses(&mut lines);
    format.join_ifs(&mut lines);
    format.split_ifs(&mut lines);
    let lines = format.blank_lines(lines);
    let text = written(&lines);

    let new = SourceFile::new(file.path.clone(), text);
    let again = lexer::lex(id, &new);
    let old = meaning(&file.text, &lexed.tokens, &removed);
    if !again.errors.is_empty() || old != meaning(&new.text, &again.tokens, &[]) {
        return Err(Failure::Changed);
    }
    Ok(new.text)
}

/// What has to stay the same: every token except those that only say where a
/// line or a block ends.
fn meaning<'a>(source: &'a str, tokens: &[Token], removed: &[(usize, usize)]) -> Vec<&'a str> {
    let stays = |at: &usize| !(removed.iter()).any(|(first, last)| (first..=last).contains(&at));
    let tokens = tokens.iter().enumerate();
    let tokens = tokens.filter(|(at, token)| {
        let is_layout = matches!(
            token.kind,
            TokenKind::NewLine
                | TokenKind::Indent
                | TokenKind::Outdent
                | TokenKind::Symbol(Symbol::Comma)
        );
        !is_layout && stays(at)
    });
    tokens
        .flat_map(|(_, token)| match token.kind {
            TokenKind::Symbol(Symbol::EqualEqual) => vec!["is"],
            TokenKind::Symbol(Symbol::NotEqual) => vec!["is", "not"],
            _ => vec![&source[token.span.range()]],
        })
        .collect()
}

/// Whether a value can end with this token.
fn ends_value(kind: &TokenKind) -> bool {
    matches!(
        kind,
        TokenKind::Name(_)
            | TokenKind::TypeName(_)
            | TokenKind::Whole(_)
            | TokenKind::Decimal(_)
            | TokenKind::Text(_)
            | TokenKind::Symbol(Symbol::Close | Symbol::CloseList)
            | TokenKind::Word(Word::True | Word::False | Word::Nothing | Word::Problem)
    )
}

/// `# like this`
fn comment(written: &str) -> String {
    let written = written.trim();
    let text = written.trim_start_matches('#');
    let marks = &written[..written.len() - text.len()];
    match text.starts_with([' ', '!']) || text.is_empty() {
        true => written.to_string(),
        false => format!("{marks} {text}"),
    }
}

/// How many letters wide the last line of this is.
fn width(text: &str) -> usize {
    text.lines().last().unwrap_or("").chars().count()
}

struct Format<'a> {
    source: &'a str,
    tokens: &'a [Token],
}

impl Format<'_> {
    fn kind(&self, at: usize) -> &TokenKind {
        &self.tokens[at].kind
    }

    fn written(&self, at: usize) -> &str {
        match self.kind(at) {
            TokenKind::Symbol(Symbol::EqualEqual) => "is",
            TokenKind::Symbol(Symbol::NotEqual) => "is not",
            _ => &self.source[self.tokens[at].span.range()],
        }
    }

    /// What is in the source between a token and the next one.
    fn between(&self, at: usize) -> &str {
        let next = self.tokens[at + 1].span.start as usize;
        &self.source[self.tokens[at].span.end as usize..next]
    }

    fn lines(&self) -> Vec<Line> {
        let mut lines = Vec::new();
        let mut level = 0;
        // The level of the last line with code, and where that line ends.
        let mut before = 0;
        let mut done = 0;
        let mut at = 0;
        loop {
            match self.kind(at) {
                TokenKind::Indent => level += 1,
                TokenKind::Outdent => level -= 1,
                TokenKind::End => {
                    let rest = &self.source[done.min(self.source.len())..];
                    self.comments(rest, before, level, &mut lines);
                    return lines;
                }
                _ => {
                    let first = at;
                    while *self.kind(at) != TokenKind::NewLine {
                        at += 1;
                    }
                    let start = self.tokens[first].span.start as usize;
                    let line_start = self.source[..start].rfind('\n').map_or(0, |end| end + 1);
                    let gap = &self.source[done.min(line_start)..line_start];
                    self.comments(gap, before, level, &mut lines);
                    lines.push(Line::Code(self.code(level, first, at - 1)));
                    before = level;
                    done = self.tokens[at].span.end as usize;
                    done += self.source[done..].find('\n').map_or(0, |end| end + 1);
                }
            }
            at += 1;
        }
    }

    /// The lines without code between two lines with it. A comment stays at its
    /// level if that is one of theirs, or between them.
    fn comments(&self, gap: &str, before: usize, after: usize, lines: &mut Vec<Line>) {
        for line in gap.lines() {
            let text = line.trim_start_matches([' ', '\t']);
            if text.trim_end().is_empty() {
                lines.push(Line::Blank);
                continue;
            }
            let written = (line.len() - text.len()).div_ceil(4);
            lines.push(Line::Comment {
                level: written.clamp(before.min(after), before.max(after)),
                text: comment(text),
            });
        }
    }

    fn code(&self, level: usize, first: usize, last: usize) -> Code {
        let mut text = String::new();
        let tables = self.tables(first, last);
        // How far in the lines start that have the open brackets, and this one.
        let mut brackets = Vec::new();
        let mut margin = level * 4;
        for at in first..=last {
            text += self.written(at);
            if at == last {
                break;
            }
            match self.kind(at) {
                TokenKind::Symbol(Symbol::Open | Symbol::OpenList) => brackets.push(margin),
                TokenKind::Symbol(Symbol::Close | Symbol::CloseList) => {
                    brackets.pop();
                }
                _ => {}
            }
            if self.between(at).contains('\n') {
                let closes = matches!(
                    self.kind(at + 1),
                    TokenKind::Symbol(Symbol::Close | Symbol::CloseList)
                );
                margin = brackets.last().map_or(margin, |outer| outer + 4);
                if closes {
                    margin -= 4;
                }
            }
            self.space(first, at, margin, &mut text);
            text += &" ".repeat(tables.get(&(at + 1)).copied().unwrap_or(0));
        }
        let after = self.between(last);
        let written = after.trim_start();
        let comment = (!written.is_empty()).then(|| {
            let start = self.tokens[last].span.end as usize + after.len() - written.len();
            let line = self.source[..start].rfind('\n').map_or(0, |end| end + 1);
            (self.source[line..start].chars().count(), comment(written))
        });
        Code {
            level,
            text,
            comment,
            first,
            last,
        }
    }

    /// Lists of numbers on several lines, with as many of them on each, are
    /// tables. Their columns line up on the right. This has how many spaces more
    /// each number in one gets before it.
    fn tables(&self, first: usize, last: usize) -> HashMap<usize, usize> {
        let mut spaces = HashMap::new();
        for open in first..last {
            if *self.kind(open) != TokenKind::Symbol(Symbol::OpenList) {
                continue;
            }
            let Some(rows) = self.rows(open, last) else {
                continue;
            };
            let width = |number: &Range<usize>| -> usize {
                number.clone().map(|at| self.written(at).len()).sum()
            };
            for column in 0..rows[0].len() {
                let numbers = || rows.iter().filter_map(|row| row.get(column));
                let widest = numbers().map(width).max().unwrap_or(0);
                spaces.extend(numbers().map(|number| (number.start, widest - width(number))));
            }
        }
        spaces
    }

    /// The tokens of each number in a table, by its lines. Nothing if this
    /// bracket doesn't open one.
    fn rows(&self, open: usize, last: usize) -> Option<Vec<Vec<Range<usize>>>> {
        let mut rows: Vec<Vec<Range<usize>>> = Vec::new();
        let mut at = open + 1;
        while *self.kind(at) != TokenKind::Symbol(Symbol::CloseList) {
            if self.between(at - 1).contains('\n') {
                rows.push(Vec::new());
            }
            let start = at;
            at += usize::from(*self.kind(at) == TokenKind::Symbol(Symbol::Minus));
            if at >= last || !matches!(self.kind(at), TokenKind::Whole(_) | TokenKind::Decimal(_)) {
                return None;
            }
            at += 1;
            rows.last_mut()?.push(start..at);
            match self.kind(at) {
                TokenKind::Symbol(Symbol::Comma) => at += 1,
                TokenKind::Symbol(Symbol::CloseList) => {}
                _ => return None,
            }
        }
        let (final_row, others) = rows.split_last()?;
        let columns = others.first()?.len();
        let is_table = columns > 1
            && final_row.len() <= columns
            && others.iter().all(|row| row.len() == columns);
        is_table.then_some(rows)
    }

    /// Adds what goes between a token and the next one in the same statement.
    fn space(&self, first: usize, at: usize, margin: usize, text: &mut String) {
        let between = self.between(at);
        if let Some((end, below)) = between.split_once('\n') {
            // Between brackets.
            let above = below.rsplit_once('\n').map_or("", |(above, _)| above);
            let spaces = " ".repeat(margin);
            if !end.trim().is_empty() {
                *text += "  ";
                *text += &comment(end);
            }
            text.push('\n');
            for line in above.lines().filter(|line| !line.trim().is_empty()) {
                *text += &spaces;
                *text += &comment(line);
                text.push('\n');
            }
            *text += &spaces;
            return;
        }
        if self.has_space(first, at, !between.is_empty()) {
            text.push(' ');
        }
    }

    fn has_space(&self, first: usize, at: usize, is_apart: bool) -> bool {
        use Symbol::{Close, CloseList, Colon, Comma, Dot, Minus, Open, OpenList};
        let next = self.kind(at + 1);
        match (self.kind(at), next) {
            // Together these would be a decimal number.
            (TokenKind::Whole(_) | TokenKind::Decimal(_), TokenKind::Symbol(Dot))
            | (TokenKind::Symbol(Dot), TokenKind::Whole(_) | TokenKind::Decimal(_)) => is_apart,
            (_, TokenKind::Symbol(Comma | Colon | Close | CloseList | Dot))
            | (TokenKind::Symbol(Open | OpenList | Dot), _)
            | (TokenKind::TypeName(_), TokenKind::Symbol(Open)) => false,
            // `keep [1, 2]` hands over a list, and `names[0]` takes an item.
            (kind, TokenKind::Symbol(Open | OpenList)) if ends_value(kind) => is_apart,
            (TokenKind::Symbol(Minus), _) => {
                let after_value = at > first && ends_value(self.kind(at - 1));
                // `keep -3` hands over a number, and `a - 3` is math.
                let is_apart_before = at > first && !self.between(at - 1).is_empty();
                after_value && (is_apart || !is_apart_before)
            }
            _ => true,
        }
    }

    /// Takes out each `use` of a part of the library that nothing needs. Returns
    /// the tokens they were made of.
    fn remove_unneeded_uses(&self, lines: &mut Vec<Line>) -> Vec<(usize, usize)> {
        let mut removed = Vec::new();
        let last = lines.iter().rev().find_map(|line| match line {
            Line::Code(code) if *self.kind(code.first) == TokenKind::Word(Word::Use) => {
                Some(code.last)
            }
            _ => None,
        });
        let program = &self.tokens[last.map_or(0, |last| last + 1)..];
        lines.retain(|line| {
            let Line::Code(code) = line else { return true };
            let is_use = *self.kind(code.first) == TokenKind::Word(Word::Use);
            if !is_use || code.last != code.first + 1 || code.comment.is_some() {
                return true;
            }
            let Some(part) = Part::find(self.written(code.last)) else {
                return true;
            };
            let is_needed = part.is_used_in(program.iter());
            if !is_needed {
                removed.push((code.first, code.last));
            }
            is_needed
        });
        removed
    }

    /// The place of the comma that ends the condition of a one-line `if`.
    fn comma(&self, code: &Code) -> Option<usize> {
        let mut depth = 0;
        (code.first..=code.last).find(|at| {
            match self.kind(*at) {
                TokenKind::Symbol(Symbol::Open | Symbol::OpenList) => depth += 1,
                TokenKind::Symbol(Symbol::Close | Symbol::CloseList) => depth -= 1,
                _ => {}
            }
            depth == 0 && *self.kind(*at) == TokenKind::Symbol(Symbol::Comma)
        })
    }

    fn is_if(&self, code: &Code) -> bool {
        *self.kind(code.first) == TokenKind::Word(Word::If)
    }

    /// Whether this can go after the comma of an `if`.
    fn is_action(&self, code: &Code) -> bool {
        let starts_block = matches!(
            self.kind(code.first),
            TokenKind::Word(
                Word::If
                    | Word::For
                    | Word::While
                    | Word::Match
                    | Word::Else
                    | Word::To
                    | Word::Public
                    | Word::Thing
                    | Word::Choice
                    | Word::Constant
                    | Word::Use
            )
        );
        let deals = |at| *self.kind(at) == TokenKind::Word(Word::Otherwise);
        !starts_block && !(code.first..=code.last).any(deals)
    }

    /// Puts each `if` with one short action on one line.
    fn join_ifs(&self, lines: &mut Vec<Line>) {
        let mut at = 0;
        while at + 1 < lines.len() {
            let (Line::Code(start), Line::Code(action)) = (&lines[at], &lines[at + 1]) else {
                at += 1;
                continue;
            };
            // What follows is outside of its block, and isn't its "else".
            let level = start.level;
            let mut after = lines[at + 2..].iter();
            let is_only = loop {
                match after.next() {
                    Some(Line::Blank) => {}
                    Some(Line::Comment { level: other, .. }) if *other <= level => {}
                    Some(Line::Comment { .. }) => break false,
                    Some(Line::Code(code)) => {
                        let is_else = *self.kind(code.first) == TokenKind::Word(Word::Else);
                        break code.level < level || (code.level == level && !is_else);
                    }
                    None => break true,
                }
            };
            let is_plain = |code: &Code| code.comment.is_none() && !code.text.contains('\n');
            let joined = format!("{}, {}", start.text, action.text);
            let fits = start.level * 4 + width(&joined) <= LONGEST_IF;
            if self.is_if(start)
                && self.comma(start).is_none()
                && action.level == start.level + 1
                && self.is_action(action)
                // A line with a mistake can start with a comma of its own.
                && *self.kind(action.first) != TokenKind::Symbol(Symbol::Comma)
                && is_only
                && is_plain(start)
                && is_plain(action)
                && fits
            {
                let last = action.last;
                let Line::Code(start) = &mut lines[at] else {
                    unreachable!("it is code");
                };
                start.text = joined;
                start.last = last;
                lines.remove(at + 1);
            }
            at += 1;
        }
    }

    /// Gives a long `if` with a comma a block of its own.
    fn split_ifs(&self, lines: &mut Vec<Line>) {
        let mut at = 0;
        while at < lines.len() {
            if let Line::Code(code) = &mut lines[at]
                && self.is_if(code)
                && !code.text.contains('\n')
                && code.level * 4 + width(&code.text) > LONGEST_IF
                && let Some(comma) = self.comma(code)
                && comma < code.last
            {
                let action = Code {
                    comment: None,
                    ..self.code(code.level + 1, comma + 1, code.last)
                };
                // It comes right after what is left of the line.
                let comment = code.comment.take().map(|(_, text)| (0, text));
                *code = Code {
                    comment,
                    ..self.code(code.level, code.first, comma - 1)
                };
                lines.insert(at + 1, Line::Code(action));
            }
            at += 1;
        }
    }

    /// Whether this line starts a function, a thing, a choice or a block with
    /// functions in C.
    fn is_definition(&self, code: &Code) -> bool {
        let word = |at: usize| match self.kind(at) {
            TokenKind::Word(word) => Some(*word),
            _ => None,
        };
        let is_store = matches!(
            self.kind(code.first + 1),
            TokenKind::Symbol(Symbol::Equal | Symbol::Colon)
        );
        let first = match word(code.first) {
            Some(Word::Public) => word(code.first + 1),
            first => first,
        };
        let is_named = matches!(
            first,
            Some(Word::To | Word::Thing | Word::Choice | Word::Foreign)
        );
        code.level == 0 && !is_store && (is_named || self.is_test(code))
    }

    /// `test "name"`
    fn is_test(&self, code: &Code) -> bool {
        matches!(self.kind(code.first), TokenKind::Name(name) if name == "test")
            && code.last == code.first + 1
            && matches!(self.kind(code.last), TokenKind::Text(_))
    }

    /// One empty line at most, none at the start of a block, and one around
    /// every definition.
    fn blank_lines(&self, lines: Vec<Line>) -> Vec<Line> {
        let mut new: Vec<Line> = Vec::new();
        // Whether the last code belongs to a definition.
        let mut in_definition = false;
        let mut last_level = 0;
        for line in lines {
            match &line {
                Line::Blank => {
                    if matches!(new.last(), None | Some(Line::Blank)) {
                        continue;
                    }
                }
                Line::Comment { .. } => {}
                Line::Code(code) => {
                    let is_definition = self.is_definition(code);
                    if code.level > last_level && matches!(new.last(), Some(Line::Blank)) {
                        new.pop();
                    }
                    if code.level == 0 && (is_definition || in_definition) {
                        let is_comment =
                            |line: &&Line| matches!(line, Line::Comment { level: 0, .. });
                        let above = new.iter().rev().take_while(is_comment).count();
                        let place = new.len() - above;
                        let has_blank =
                            place == 0 || matches!(new.get(place - 1), Some(Line::Blank));
                        if !has_blank {
                            new.insert(place, Line::Blank);
                        }
                    }
                    in_definition = is_definition || (in_definition && code.level > 0);
                    last_level = code.level;
                }
            }
            new.push(line);
        }
        while matches!(new.last(), Some(Line::Blank)) {
            new.pop();
        }
        new
    }
}

fn written(lines: &[Line]) -> String {
    let mut text = String::new();
    for line in lines {
        match line {
            Line::Blank => {}
            Line::Comment { level, text: words } => {
                text += &"    ".repeat(*level);
                text += words;
            }
            Line::Code(code) => {
                text += &"    ".repeat(code.level);
                text += &code.text;
                if let Some((column, words)) = &code.comment {
                    let spaces = match code.text.contains('\n') {
                        true => 0,
                        false => code.level * 4,
                    };
                    let end = spaces + width(&code.text);
                    text += &" ".repeat(column.saturating_sub(end).max(2));
                    text += words;
                }
            }
        }
        text.push('\n');
    }
    text
}

/// The first comment, everything the file defines without the bodies of its
/// functions, and where the rest is.
pub fn outline(id: FileId, file: &SourceFile) -> Result<String, Failure> {
    let lexed = lexer::lex(id, file);
    if !lexed.errors.is_empty() {
        return Err(Failure::Mistakes(lexed.errors));
    }
    let format = Format {
        source: &file.text,
        tokens: &lexed.tokens,
    };
    let lines = format.lines();
    let line_of = |at: usize| {
        file.text[..lexed.tokens[at].span.start as usize]
            .matches('\n')
            .count()
            + 1
    };
    let mut out: Vec<String> = Vec::new();
    // Comments that may belong to what comes next.
    let mut comments: Vec<String> = Vec::new();
    // Whether the lines under the last definition are shown.
    let mut shows_block = false;
    let mut program: Option<(usize, usize)> = None;
    let mut is_start = true;
    for (at, line) in lines.iter().enumerate() {
        let code = match line {
            Line::Blank => {
                if is_start && !comments.is_empty() {
                    out.append(&mut comments);
                }
                is_start = false;
                comments.clear();
                continue;
            }
            Line::Comment { level: 0, text } => {
                comments.push(text.clone());
                continue;
            }
            Line::Comment { level, text } => {
                if shows_block {
                    out.push(format!("{}{text}", "    ".repeat(*level)));
                }
                continue;
            }
            Line::Code(code) => code,
        };
        if code.level > 0 {
            if shows_block {
                out.push(format!("{}{}", "    ".repeat(code.level), code.text));
            } else if let Some((_, last)) = &mut program {
                *last = (*last).max(line_of(code.last));
            }
            continue;
        }
        let number = line_of(code.first);
        let first = match format.kind(code.first) {
            TokenKind::Word(Word::Public) => format.kind(code.first + 1),
            first => first,
        };
        let is_use = *first == TokenKind::Word(Word::Use);
        let is_constant = *first == TokenKind::Word(Word::Constant);
        if !is_use && !is_constant && !format.is_definition(code) {
            let start = program.map_or(number, |(start, _)| start);
            program = Some((start, line_of(code.last)));
            shows_block = false;
            comments.clear();
            is_start = false;
            continue;
        }
        let follows =
            matches!(lines.get(at.wrapping_sub(1)), Some(Line::Code(before)) if before.level == 0);
        if !out.is_empty() && !((is_use || is_constant) && follows) {
            out.push(String::new());
        }
        out.append(&mut comments);
        is_start = false;
        // A long constant is a table, and its first line says enough.
        let text = match code.text.split_once('\n') {
            Some((start, _)) if is_constant => format!("{start} ..."),
            _ => code.text.clone(),
        };
        out.push(match is_use {
            true => text,
            false => format!("{text}  # line {number}"),
        });
        shows_block = matches!(
            first,
            TokenKind::Word(Word::Thing | Word::Choice | Word::Foreign)
        );
        program = program.or(None);
    }
    if let Some((first, last)) = program {
        if !out.is_empty() {
            out.push(String::new());
        }
        out.push(match first == last {
            true => format!("# What it does is on line {first}."),
            false => format!("# What it does is on lines {first} to {last}."),
        });
    }
    Ok(out.iter().map(|line| format!("{line}\n")).collect())
}
