//! What the extensions for editors say about the language has to stay true.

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

fn read(path: &str) -> String {
    std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(path)).unwrap()
}

/// The grammar for tree-sitter, and the colours in Zed that go with it.
#[test]
fn the_grammar_knows_every_word_and_sign() {
    let grammar = read("editors/tree-sitter-flowt/grammar.js");
    let made = read("editors/tree-sitter-flowt/src/grammar.json");
    let colours = read("editors/zed/languages/flowt/highlights.scm");
    let in_helix = read("editors/helix/queries/flowt/highlights.scm");
    let in_vim = read("editors/neovim/syntax/flowt.vim");
    let in_vim = (in_vim.lines()).filter(|line| line.starts_with("syntax keyword"));
    let in_vim: Vec<&str> = in_vim.flat_map(str::split_whitespace).collect();
    for word in Word::ALL {
        let quoted = format!("\"{}\"", word.text());
        assert!(grammar.contains(&quoted), "{quoted} is missing");
        assert!(made.contains(&quoted), "run: tree-sitter generate");
        let named = format!("({})", word.text());
        let has_colour = colours.contains(&quoted) || colours.contains(&named);
        assert!(has_colour, "{quoted} has no colour");
        let has_colour = in_helix.contains(&quoted) || in_helix.contains(&named);
        assert!(has_colour, "{quoted} has no colour in Helix");
        assert!(in_vim.contains(&word.text()), "{quoted} has none in Vim");
    }
    for symbol in Symbol::ALL {
        let quoted = format!("\"{}\"", symbol.text());
        assert!(grammar.contains(&quoted), "{quoted} is missing");
    }
}
