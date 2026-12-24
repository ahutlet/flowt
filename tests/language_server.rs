//! `flowt lsp`, with a small editor that opens files, types, asks, and applies
//! the answers.

mod common;

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use flowt::json::{Json, thing};

struct Editor {
    child: Child,
    input: Option<ChildStdin>,
    output: BufReader<ChildStdout>,
    folder: PathBuf,
    counts_bytes: bool,
    asked: usize,
}

/// An empty folder for one test. Its name has a space and a letter that an
/// address can't have.
fn folder(name: &str) -> PathBuf {
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("editor é {name}"));
    let _ = fs::remove_dir_all(&path);
    fs::create_dir_all(&path).unwrap();
    path.canonicalize().unwrap()
}

impl Editor {
    fn start(name: &str, encodings: Vec<Json>) -> Editor {
        let mut child = Command::new(common::flowt())
            .arg("lsp")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut editor = Editor {
            input: child.stdin.take(),
            output: BufReader::new(child.stdout.take().unwrap()),
            child,
            folder: folder(name),
            counts_bytes: false,
            asked: 0,
        };
        let general = thing([("positionEncodings", encodings.into())]);
        let capabilities = thing([("general", general)]);
        let started = editor.ask("initialize", thing([("capabilities", capabilities)]));
        let encoding = started.get("capabilities").get("positionEncoding");
        editor.counts_bytes = encoding.text() == Some("utf-8");
        editor.tell("initialized", thing([]));
        editor
    }

    fn send(&mut self, message: &Json) {
        let body = message.write();
        let input = self.input.as_mut().unwrap();
        write!(input, "Content-Length: {}\r\n\r\n{body}", body.len()).unwrap();
    }

    fn tell(&mut self, method: &str, parameters: Json) {
        self.send(&thing([
            ("jsonrpc", "2.0".into()),
            ("method", method.into()),
            ("params", parameters),
        ]));
    }

    fn read(&mut self) -> Json {
        let mut length = 0;
        loop {
            let mut line = String::new();
            assert!(self.output.read_line(&mut line).unwrap() > 0, "it ended");
            if line.trim().is_empty() {
                break;
            }
            length = line.trim()["Content-Length: ".len()..].parse().unwrap();
        }
        let mut body = vec![0; length];
        self.output.read_exact(&mut body).unwrap();
        Json::parse(std::str::from_utf8(&body).unwrap()).unwrap()
    }

    /// The answer to a question. What comes in between is left out.
    fn ask(&mut self, method: &str, parameters: Json) -> Json {
        self.asked += 1;
        let id = self.asked;
        self.send(&thing([
            ("jsonrpc", "2.0".into()),
            ("id", id.into()),
            ("method", method.into()),
            ("params", parameters),
        ]));
        loop {
            let message = self.read();
            if *message.get("id") == Json::from(id) {
                return message.get("result").clone();
            }
        }
    }

    fn uri(&self, name: &str) -> String {
        let path = self.folder.join(name).display().to_string();
        format!("file://{}", path.replace(' ', "%20").replace('é', "%C3%A9"))
    }

    fn document(&self, name: &str) -> (&'static str, Json) {
        ("textDocument", thing([("uri", self.uri(name).into())]))
    }

    fn open(&mut self, name: &str, text: &str) {
        let document = thing([("uri", self.uri(name).into()), ("text", text.into())]);
        self.tell("textDocument/didOpen", thing([("textDocument", document)]));
    }

    fn change(&mut self, name: &str, text: &str) {
        let changes = vec![thing([("text", text.into())])];
        let parameters = thing([self.document(name), ("contentChanges", changes.into())]);
        self.tell("textDocument/didChange", parameters);
    }

    /// What it shows next for these files: the code, the line and the message of
    /// each mistake.
    fn mistakes<const COUNT: usize>(&mut self, names: [&str; COUNT]) -> [Vec<String>; COUNT] {
        let mut found = [const { None }; COUNT];
        while found.iter().any(Option::is_none) {
            let message = self.read();
            assert_eq!(
                message.get("method").text(),
                Some("textDocument/publishDiagnostics")
            );
            let uri = message.get("params").get("uri").text().unwrap();
            let at = names.iter().position(|name| self.uri(name) == uri);
            let at = at.unwrap_or_else(|| panic!("{uri}"));
            let list = message.get("params").get("diagnostics").list().iter();
            let shown = list.map(|mistake| {
                let start = mistake.get("range").get("start");
                format!(
                    "{} line {}: {}",
                    mistake.get("code").text().unwrap(),
                    start.get("line").number().unwrap() + 1,
                    mistake.get("message").text().unwrap()
                )
            });
            found[at] = Some(shown.collect());
        }
        found.map(Option::unwrap)
    }

    /// The position of the first place with these letters.
    fn position(&self, text: &str, letters: &str) -> Json {
        let at = text.find(letters).unwrap();
        let start = text[..at].rfind('\n').map_or(0, |end| end + 1);
        let line = &text[start..at];
        let character = match self.counts_bytes {
            true => line.len(),
            false => line.encode_utf16().count(),
        };
        thing([
            ("line", text[..at].matches('\n').count().into()),
            ("character", character.into()),
        ])
    }

    fn hover(&mut self, name: &str, text: &str, letters: &str) -> String {
        let position = self.position(text, letters);
        let parameters = thing([self.document(name), ("position", position)]);
        let answer = self.ask("textDocument/hover", parameters);
        let words = answer.get("contents").get("value");
        words.text().unwrap_or("nothing").to_string()
    }

    fn place(&self, text: &str, position: &Json) -> usize {
        let line = position.get("line").number().unwrap();
        let lines = text.split_inclusive('\n').take(line);
        let start: usize = lines.map(str::len).sum();
        let mut left = position.get("character").number().unwrap();
        for (at, letter) in text[start..].char_indices() {
            if left == 0 {
                return start + at;
            }
            left -= match self.counts_bytes {
                true => letter.len_utf8(),
                false => letter.len_utf16(),
            };
        }
        text.len()
    }

    fn apply(&self, text: &str, edits: &Json) -> String {
        let mut text = text.to_string();
        for edit in edits.list() {
            let range = edit.get("range");
            let start = self.place(&text, range.get("start"));
            let end = self.place(&text, range.get("end"));
            text.replace_range(start..end, edit.get("newText").text().unwrap());
        }
        text
    }

    /// The titles of what can be done at these letters, and the text after each.
    fn fixes(&mut self, name: &str, text: &str, letters: &str) -> Vec<(String, String)> {
        let position = self.position(text, letters);
        let range = thing([("start", position.clone()), ("end", position)]);
        let parameters = thing([
            self.document(name),
            ("range", range),
            ("context", thing([("diagnostics", Vec::new().into())])),
        ]);
        let answer = self.ask("textDocument/codeAction", parameters);
        let uri = self.uri(name);
        let actions = answer.list().iter().map(|action| {
            let edits = action.get("edit").get("changes").get(&uri);
            (
                action.get("title").text().unwrap().to_string(),
                self.apply(text, edits),
            )
        });
        actions.collect()
    }

    fn end(mut self) {
        assert_eq!(self.ask("shutdown", Json::Null), Json::Null);
        self.tell("exit", Json::Null);
        assert!(self.child.wait().unwrap().success());
    }
}

const HENS: &str = "\
thing Hen
    name: Text
    eggs: Int

# What some eggs cost, in dollars.
to price of eggs: Int returns Float
    return eggs * 0.45

hen = Hen(name: \"Bella 🐔\", eggs: 5)
print \"🐔 {uppercase of hen.name}: {price of hen.eggs}\"
";

#[test]
fn mistakes_come_and_go_while_typing() {
    let mut editor = Editor::start("typing", vec!["utf-16".into()]);
    editor.open("hens.flowt", HENS);
    let [found] = editor.mistakes(["hens.flowt"]);
    let expected = "E0218 line 10: There is no function called uppercase.\nFix: write \"use text\" at the top of the file. That part of the library has uppercase.";
    assert_eq!(found, [expected]);
    // The fix is there where the mistake is, and nowhere else.
    let fixes = editor.fixes("hens.flowt", HENS, "uppercase");
    let fixed = format!("use text\n\n{HENS}");
    let title = "Write \"use text\" at the top of the file. That part of the library has uppercase";
    assert_eq!(fixes[0], (title.to_string(), fixed.clone()));
    assert!(fixes[1].0.ends_with("(flowt fix)"), "{}", fixes[1].0);
    assert_eq!(fixes[1].1, fixed);
    let elsewhere = editor.fixes("hens.flowt", HENS, "eggs: Int");
    assert_eq!(elsewhere.len(), 1);
    // Several changes at once are looked at once, with the last text.
    for end in 1..20 {
        let half: String = HENS.chars().take(200 - end * 7).collect();
        editor.change("hens.flowt", &half);
    }
    editor.change("hens.flowt", &fixed);
    let [found] = editor.mistakes(["hens.flowt"]);
    assert!(found.is_empty(), "{found:?}");
    assert!(editor.fixes("hens.flowt", &fixed, "uppercase").is_empty());
    editor.end();
}

#[test]
fn files_that_belong_together_are_checked_together() {
    let mut editor = Editor::start("several", vec!["utf-16".into(), "utf-8".into()]);
    assert!(editor.counts_bytes);
    let shed = "# How many boxes the eggs need.\npublic to boxes for_eggs: Int returns Int\n    return for_eggs // 12\n\nto hidden returns Int\n    return 1\n";
    let farm = "use \"shed.flowt\"\n\nprint \"é {boxes 30}\"\n";
    fs::write(editor.folder.join("shed.flowt"), shed).unwrap();
    editor.open("farm.flowt", farm);
    let [found] = editor.mistakes(["farm.flowt"]);
    assert!(found.is_empty(), "{found:?}");
    let words = editor.hover("farm.flowt", farm, "boxes");
    assert_eq!(
        words,
        "```flowt\npublic to boxes for_eggs: Int returns Int\n```\n\nHow many boxes the eggs need."
    );
    let position = editor.position(farm, "boxes");
    let parameters = thing([editor.document("farm.flowt"), ("position", position)]);
    let place = editor.ask("textDocument/definition", parameters);
    assert_eq!(place.get("uri").text(), Some(&editor.uri("shed.flowt")[..]));
    let start = place.get("range").get("start");
    assert_eq!(*start, editor.position(shed, "boxes for_eggs"));

    // What isn't saved yet counts, and a mistake shows in the file that has it.
    let other = shed.replace("boxes", "crates");
    editor.open("shed.flowt", &other);
    let [farm_now, shed_now] = editor.mistakes(["farm.flowt", "shed.flowt"]);
    assert_eq!(farm_now.len(), 1);
    assert!(farm_now[0].starts_with("E0218 line 3: There is no function called boxes."));
    assert!(shed_now.is_empty(), "{shed_now:?}");
    editor.change("shed.flowt", &shed.replace("// 12", "// \"12\""));
    let [farm_now, shed_now] = editor.mistakes(["farm.flowt", "shed.flowt"]);
    assert!(farm_now.is_empty(), "{farm_now:?}");
    assert_eq!(shed_now.len(), 1, "{shed_now:?}");
    assert!(shed_now[0].starts_with("E0206 line 3"), "{shed_now:?}");
    // Without the other one open, what is saved counts again.
    let parameters = thing([editor.document("shed.flowt")]);
    editor.tell("textDocument/didClose", parameters);
    let [farm_now, shed_now] = editor.mistakes(["farm.flowt", "shed.flowt"]);
    assert!(farm_now.is_empty() && shed_now.is_empty());
    editor.end();
}

#[test]
fn words_are_explained() {
    let mut editor = Editor::start("words", Vec::new());
    let text = "use text\n\n# otherwise in a comment\nx = Int from \"otherwise\" otherwise 5\nprint \"🐔 {length of \"é\"} {x + root of 4.0}\"\n";
    editor.open("words.flowt", text);
    let words = editor.hover("words.flowt", text, "otherwise 5");
    assert!(
        words.starts_with("What happens if there is no value"),
        "{words}"
    );
    assert_eq!(editor.hover("words.flowt", text, "otherwise in"), "nothing");
    assert_eq!(editor.hover("words.flowt", text, "otherwise\""), "nothing");
    let words = editor.hover("words.flowt", text, "length of");
    let expected = "```flowt\npublic to length of word: Text returns Int\n```\n\nHow many letters it has.\n\nFrom the library, with `use text`.";
    assert_eq!(words, expected);
    let words = editor.hover("words.flowt", text, "root of");
    assert_eq!(words, "`root of number`: its square root.");
    assert_eq!(editor.hover("words.flowt", text, "x + root"), "nothing");
    // The library is in no file.
    let position = editor.position(text, "length of");
    let parameters = thing([editor.document("words.flowt"), ("position", position)]);
    assert_eq!(
        editor.ask("textDocument/definition", parameters),
        Json::Null
    );
    editor.end();
}

#[test]
fn a_file_is_formatted_and_listed() {
    let mut editor = Editor::start("format", Vec::new());
    let text = "constant  tax=0.13\nthing Hen\n    name:Text\n\n\n\nto feed hen: Hen\n    print hen.name\n    # Still in it.\ntest \"it eats 🐔\"\n    check 1+1 is 2\nto_go = 3\nprint to_go\n";
    editor.open("hens.flowt", text);
    let options = ("options", thing([("tabSize", 4usize.into())]));
    let parameters = thing([editor.document("hens.flowt"), options.clone()]);
    let edits = editor.ask("textDocument/formatting", parameters);
    let new = editor.apply(text, &edits);
    let expected = "constant tax = 0.13\n\nthing Hen\n    name: Text\n\nto feed hen: Hen\n    print hen.name\n    # Still in it.\n\ntest \"it eats 🐔\"\n    check 1 + 1 is 2\n\nto_go = 3\nprint to_go\n";
    assert_eq!(new, expected);
    editor.change("hens.flowt", &new);
    let parameters = thing([editor.document("hens.flowt"), options.clone()]);
    let edits = editor.ask("textDocument/formatting", parameters);
    assert!(edits.list().is_empty());
    let parameters = thing([editor.document("hens.flowt")]);
    let symbols = editor.ask("textDocument/documentSymbol", parameters);
    let shown: Vec<String> = (symbols.list().iter())
        .map(|symbol| {
            let line = |end: &str| {
                let place = symbol.get("range").get(end).get("line");
                place.number().unwrap() + 1
            };
            let name = symbol.get("name").text().unwrap();
            format!("{name} {}-{}", line("start"), line("end"))
        })
        .collect();
    let expected = [
        "tax 1-1",
        "Hen 3-4",
        "feed 6-8",
        "test \"it eats 🐔\" 10-11",
    ];
    assert_eq!(shown, expected);
    // A text that can't be read at all stays as it is.
    editor.change("hens.flowt", "print \"no end\nx = = 3\n\t(");
    let parameters = thing([editor.document("hens.flowt"), options]);
    let edits = editor.ask("textDocument/formatting", parameters);
    assert!(edits.list().is_empty());
    editor.end();
}

/// Nothing that an editor sends ends it, apart from a goodbye.
#[test]
fn strange_messages_do_no_harm() {
    let mut editor = Editor::start("strange", Vec::new());
    let input = editor.input.as_mut().unwrap();
    write!(input, "Content-Length: 5\r\n\r\n{{\"a\":").unwrap();
    write!(input, "X-Other: 1\r\n\r\nContent-Length: 2\r\n\r\n{{}}").unwrap();
    for method in ["textDocument/hover", "textDocument/codeAction"] {
        let nowhere = thing([("uri", "file:///nowhere/a.flowt".into())]);
        let parameters = thing([("textDocument", nowhere)]);
        assert_eq!(editor.ask(method, parameters), Json::Null);
        assert_eq!(editor.ask(method, Json::Null), Json::Null);
    }
    assert_eq!(editor.ask("workspace/unknown", Json::Null), Json::Null);
    // Positions after the end of a line and of the file.
    editor.open("short.flowt", "print 1\n");
    for (line, character) in [(0usize, 99usize), (99, 0), (1, 5)] {
        let position = thing([("line", line.into()), ("character", character.into())]);
        let parameters = thing([editor.document("short.flowt"), ("position", position)]);
        editor.ask("textDocument/hover", parameters);
    }
    // An editor that is gone.
    drop(editor.input.take());
    assert!(editor.child.wait().unwrap().success());
}

/// Every program of the tests, cut off somewhere, as if it was being typed. A
/// pile of them is open at once, which is much faster than one after the other.
#[test]
fn half_written_programs_are_no_problem() {
    let mut editor = Editor::start("half", Vec::new());
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let folders = ["tests/run", "tests/reject", "library"];
    let mut texts = Vec::new();
    for entry in (folders.iter()).flat_map(|folder| fs::read_dir(root.join(folder)).unwrap()) {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|end| end == "flowt")
            && let Ok(text) = fs::read_to_string(&path)
        {
            texts.push(text);
        }
    }
    assert!(texts.len() > 200, "{}", texts.len());
    const PILE: usize = 40;
    let names: [String; PILE] = std::array::from_fn(|at| format!("half{at}.flowt"));
    let mut wrong = 0;
    for (round, pile) in texts.as_chunks::<PILE>().0.iter().enumerate() {
        for (at, (name, text)) in names.iter().zip(pile).enumerate() {
            let letters = text.chars().count();
            let part = (at + round) % 7 + 1;
            let half: String = text.chars().take(letters * part / 8).collect();
            editor.open(name, &half);
            let position = thing([("line", 3usize.into()), ("character", 7usize.into())]);
            let document = editor.document(name);
            let parameters = thing([document.clone(), ("position", position)]);
            editor.ask("textDocument/hover", parameters);
            editor.ask("textDocument/documentSymbol", thing([document.clone()]));
            editor.ask("textDocument/formatting", thing([document]));
        }
        let found = editor.mistakes(std::array::from_fn::<&str, PILE, _>(|at| &names[at]));
        wrong += found.iter().filter(|mistakes| !mistakes.is_empty()).count();
    }
    assert!(wrong > 50, "{wrong}");
    editor.end();
}
