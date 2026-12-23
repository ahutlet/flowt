//! What the VS Code extension says about the language has to stay true.

use std::path::Path;

use flowt::token::{Symbol, Word};

fn grammar() -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"));
    let path = path.join("editors/vscode/syntaxes/flowt.tmLanguage.json");
    std::fs::read_to_string(path).unwrap()
}

#[test]
fn every_reserved_word_has_a_colour() {
    let grammar = grammar();
    let lists = grammar.lines().filter(|line| line.contains("\"match\""));
    let words: Vec<&str> = lists.flat_map(|line| line.split(['(', '|', ')'])).collect();
    for word in Word::ALL {
        assert!(words.contains(&word.text()), "{} is missing", word.text());
    }
}

#[test]
fn every_operator_has_a_colour() {
    let grammar = grammar();
    let line = grammar.lines().find(|line| line.contains("//|<=|>="));
    let line = line.expect("the line with the operators");
    for symbol in Symbol::ALL {
        let text = symbol.text();
        // Brackets and the like need none, and "==" isn't Flowt.
        if text.contains(['(', ')', '[', ']', ',', ':', '.']) || matches!(text, "==" | "!=") {
            continue;
        }
        assert!(line.contains(text), "{text} is missing");
    }
}
