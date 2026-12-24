//! What the extensions for editors say about the language has to stay true.

fn grammar() -> String {
    let path = flowt_tests::root();
    let path = path.join("editors/vscode/syntaxes/flowt.tmLanguage.json");
    std::fs::read_to_string(path).unwrap()
}

/// The texts in a list of the lexer, which are all words or all symbols of Flowt.
fn list_of_lexer(name: &str) -> Vec<String> {
    let lexer = read("compiler/lexer.flowt");
    let start = lexer.find(&format!("constant {name} = [")).unwrap();
    let list = &lexer[start..];
    let list = &list[..list.find("\n]").unwrap()];
    let mut texts: Vec<String> = Vec::new();
    for piece in list.split('"').skip(1).step_by(2) {
        texts.push(piece.into());
    }
    assert!(texts.len() > 10);
    texts
}

#[test]
fn every_reserved_word_has_a_colour() {
    let grammar = grammar();
    let lists = grammar.lines().filter(|line| line.contains("\"match\""));
    let words: Vec<&str> = lists.flat_map(|line| line.split(['(', '|', ')'])).collect();
    for word in list_of_lexer("words_of_flowt") {
        assert!(words.contains(&word.as_str()), "{word} is missing");
    }
}

#[test]
fn every_operator_has_a_colour() {
    let grammar = grammar();
    let line = grammar.lines().find(|line| line.contains("//|<=|>="));
    let line = line.expect("the line with the operators");
    for text in list_of_lexer("symbols") {
        // Brackets and the like need none, and "==" isn't Flowt.
        if text.contains(['(', ')', '[', ']', ',', ':', '.'])
            || matches!(text.as_str(), "==" | "!=")
        {
            continue;
        }
        assert!(line.contains(&text), "{text} is missing");
    }
}

fn read(path: &str) -> String {
    std::fs::read_to_string(flowt_tests::root().join(path)).unwrap()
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
    for word in list_of_lexer("words_of_flowt") {
        let quoted = format!("\"{}\"", word);
        assert!(grammar.contains(&quoted), "{quoted} is missing");
        assert!(made.contains(&quoted), "run: tree-sitter generate");
        let named = format!("({})", word);
        let has_colour = colours.contains(&quoted) || colours.contains(&named);
        assert!(has_colour, "{quoted} has no colour");
        let has_colour = in_helix.contains(&quoted) || in_helix.contains(&named);
        assert!(has_colour, "{quoted} has no colour in Helix");
        assert!(in_vim.contains(&word.as_str()), "{quoted} has none in Vim");
    }
    for symbol in list_of_lexer("symbols") {
        let quoted = format!("\"{}\"", symbol);
        assert!(grammar.contains(&quoted), "{quoted} is missing");
    }
}
