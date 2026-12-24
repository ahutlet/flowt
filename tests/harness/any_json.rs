//! Just enough JSON to talk to editors.

use std::fmt::Write;

fn json_text(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Number(f64),
    Text(String),
    List(Vec<Json>),
    Thing(Vec<(String, Json)>),
}

/// How deep lists and things can be inside each other.
const DEEPEST: usize = 200;

impl Json {
    pub fn parse(text: &str) -> Option<Json> {
        let mut reader = Reader {
            letters: text.as_bytes(),
            text,
            at: 0,
        };
        let value = reader.value(0)?;
        reader.space();
        (reader.at == text.len()).then_some(value)
    }

    /// The field with this name. It is `Null` if there is none, or if this has
    /// no fields.
    pub fn get(&self, name: &str) -> &Json {
        let found = match self {
            Json::Thing(fields) => fields.iter().find(|(field, _)| field == name),
            _ => None,
        };
        found.map_or(&Json::Null, |(_, value)| value)
    }

    pub fn text(&self) -> Option<&str> {
        match self {
            Json::Text(text) => Some(text),
            _ => None,
        }
    }

    pub fn number(&self) -> Option<usize> {
        match self {
            Json::Number(number) if *number >= 0.0 => Some(*number as usize),
            _ => None,
        }
    }

    pub fn list(&self) -> &[Json] {
        match self {
            Json::List(items) => items,
            _ => &[],
        }
    }

    pub fn write(&self) -> String {
        let join = |parts: Vec<String>| parts.join(",");
        match self {
            Json::Null => "null".into(),
            Json::Bool(value) => value.to_string(),
            Json::Number(number) => number.to_string(),
            Json::Text(text) => json_text(text),
            Json::List(items) => format!("[{}]", join(items.iter().map(Json::write).collect())),
            Json::Thing(fields) => {
                let fields = fields.iter();
                let fields =
                    fields.map(|(name, value)| format!("{}:{}", json_text(name), value.write()));
                format!("{{{}}}", join(fields.collect()))
            }
        }
    }
}

impl From<&str> for Json {
    fn from(text: &str) -> Json {
        Json::Text(text.into())
    }
}

impl From<String> for Json {
    fn from(text: String) -> Json {
        Json::Text(text)
    }
}

impl From<usize> for Json {
    fn from(number: usize) -> Json {
        Json::Number(number as f64)
    }
}

impl From<bool> for Json {
    fn from(value: bool) -> Json {
        Json::Bool(value)
    }
}

impl From<Vec<Json>> for Json {
    fn from(items: Vec<Json>) -> Json {
        Json::List(items)
    }
}

/// A thing with these fields.
pub fn thing<const COUNT: usize>(fields: [(&str, Json); COUNT]) -> Json {
    let fields = fields.into_iter();
    Json::Thing(
        fields
            .map(|(name, value)| (name.to_string(), value))
            .collect(),
    )
}

struct Reader<'a> {
    letters: &'a [u8],
    text: &'a str,
    at: usize,
}

impl Reader<'_> {
    fn space(&mut self) {
        while matches!(
            self.letters.get(self.at),
            Some(b' ' | b'\n' | b'\r' | b'\t')
        ) {
            self.at += 1;
        }
    }

    fn takes(&mut self, sign: u8) -> bool {
        self.space();
        let found = self.letters.get(self.at) == Some(&sign);
        self.at += usize::from(found);
        found
    }

    fn word(&mut self, word: &str, value: Json) -> Option<Json> {
        self.letters[self.at..]
            .starts_with(word.as_bytes())
            .then(|| {
                self.at += word.len();
                value
            })
    }

    fn value(&mut self, depth: usize) -> Option<Json> {
        self.space();
        if depth > DEEPEST {
            return None;
        }
        match self.letters.get(self.at)? {
            b'n' => self.word("null", Json::Null),
            b't' => self.word("true", Json::Bool(true)),
            b'f' => self.word("false", Json::Bool(false)),
            b'"' => self.string().map(Json::Text),
            b'[' => {
                self.at += 1;
                let mut items = Vec::new();
                if !self.takes(b']') {
                    loop {
                        items.push(self.value(depth + 1)?);
                        if !self.takes(b',') {
                            break;
                        }
                    }
                    self.takes(b']').then_some(())?;
                }
                Some(Json::List(items))
            }
            b'{' => {
                self.at += 1;
                let mut fields = Vec::new();
                if !self.takes(b'}') {
                    loop {
                        self.space();
                        let name = self.string()?;
                        self.takes(b':').then_some(())?;
                        fields.push((name, self.value(depth + 1)?));
                        if !self.takes(b',') {
                            break;
                        }
                    }
                    self.takes(b'}').then_some(())?;
                }
                Some(Json::Thing(fields))
            }
            _ => {
                let start = self.at;
                while matches!(
                    self.letters.get(self.at),
                    Some(b'0'..=b'9' | b'-' | b'+' | b'.' | b'e' | b'E')
                ) {
                    self.at += 1;
                }
                self.text[start..self.at].parse().ok().map(Json::Number)
            }
        }
    }

    fn string(&mut self) -> Option<String> {
        (self.letters.get(self.at) == Some(&b'"')).then_some(())?;
        self.at += 1;
        // Letters outside of Unicode's first plane come as two numbers.
        let mut units: Vec<u16> = Vec::new();
        loop {
            let rest = &self.text[self.at..];
            let letter = rest.chars().next()?;
            self.at += letter.len_utf8();
            let letter = match letter {
                '"' => return Some(String::from_utf16_lossy(&units)),
                '\\' => {
                    let escaped = *self.letters.get(self.at)?;
                    self.at += 1;
                    match escaped {
                        b'u' => {
                            let digits = self.text.get(self.at..self.at + 4)?;
                            self.at += 4;
                            units.push(u16::from_str_radix(digits, 16).ok()?);
                            continue;
                        }
                        b'n' => '\n',
                        b't' => '\t',
                        b'r' => '\r',
                        b'b' => '\u{8}',
                        b'f' => '\u{c}',
                        b'"' | b'\\' | b'/' => escaped as char,
                        _ => return None,
                    }
                }
                letter => letter,
            };
            units.extend_from_slice(letter.encode_utf16(&mut [0; 2]));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Json;

    #[test]
    fn what_is_read_can_be_written() {
        for text in [
            r#"{"a":[1,2.5,-3],"b":{"c":null,"d":true},"e":"é🐔\"\\\n"}"#,
            "[]",
            "{}",
            "\"\"",
        ] {
            assert_eq!(Json::parse(text).unwrap().write(), text);
        }
        let chicken = Json::parse(r#" "\ud83d\udc14\u00e9\/" "#).unwrap();
        assert_eq!(chicken.text(), Some("🐔é/"));
        for wrong in ["", "[1", "[1,]", "{\"a\"}", "\"a", "nul", "1 2", "{a:1}"] {
            assert_eq!(Json::parse(wrong), None, "{wrong}");
        }
    }
}
