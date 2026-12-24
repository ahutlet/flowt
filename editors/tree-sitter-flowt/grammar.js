/// <reference types="tree-sitter-cli/dsl" />

// What editors need to know about Flowt: which line belongs to which block, what
// is defined where, and what kind each word is. What a line means is up to the
// compiler, because that depends on the functions there are.

const CONNECTORS = ["of", "about", "from", "with", "in", "by", "into", "at"];

const WORDS = [
  "if", "else", "for", "while", "break", "continue", "return", "print",
  "and", "or", "not", "is", "returns", "changing", "take", "give",
  "fail", "fails", "otherwise", "match", "parallel", "unsafe", "as",
  "async", "wait", "share", "try", "needs",
];

module.exports = grammar({
  name: "flowt",

  word: ($) => $.name,

  externals: ($) => [$._newline, $._indent, $._outdent],

  extras: ($) => [$.comment, /[ \r\n]/],

  rules: {
    source_file: ($) => repeat($._part),

    _part: ($) =>
      choice(
        $.use_line,
        $.function_definition,
        $.thing_definition,
        $.choice_definition,
        $.constant_definition,
        $.foreign_block,
        $.line,
      ),

    block: ($) => seq($._indent, repeat1($._part), $._outdent),

    // Any other line, with what is indented under it.
    line: ($) => seq(field("start", $._start), repeat($._token), $._end),

    _end: ($) => seq($._newline, optional($.block)),

    use_line: ($) => seq("use", choice($.name, $.text), $._end),

    function_definition: ($) =>
      seq(optional("public"), "to", field("name", choice($.name, $.type_name)), repeat($._token), $._end),

    thing_definition: ($) =>
      seq(optional("public"), "thing", field("name", $.type_name), repeat($._token), $._end),

    choice_definition: ($) =>
      seq(optional("public"), "choice", field("name", $.type_name), repeat($._token), $._end),

    constant_definition: ($) =>
      seq(optional("public"), "constant", field("name", $.name), repeat($._token), $._end),

    foreign_block: ($) => seq("foreign", repeat($._token), $._end),

    // "to" starts a function, and is a connector everywhere else.
    _token: ($) => choice($._start, "to"),

    _start: ($) =>
      choice(
        $.name,
        $.type_name,
        $.number,
        $.text,
        $.parentheses,
        $.brackets,
        $.true,
        $.false,
        $.nothing,
        $.problem,
        $.operator,
        $.comma,
        $.colon,
        $.dot,
        ...CONNECTORS,
        ...WORDS,
      ),

    // Lines can end inside of these without ending the line.
    parentheses: ($) => seq("(", repeat($._token), ")"),
    brackets: ($) => seq("[", repeat($._token), "]"),

    text: ($) =>
      choice(
        seq('"', repeat(choice($.letters, $.escape, $.insert)), token.immediate('"')),
        // On several lines. One or two quotes are only letters there.
        seq(
          '"""',
          repeat(choice(alias($._long_letters, $.letters), $.escape, $.insert)),
          token.immediate(prec(2, '"""')),
        ),
      ),
    letters: (_) => token.immediate(prec(1, /[^"\\{}\n]+/)),
    _long_letters: (_) => token.immediate(prec(1, choice(/[^"\\{}]+/, '"', '""'))),
    escape: (_) => token.immediate(prec(2, choice(/\\[^\n]/, "{{", "}}"))),
    insert: ($) => seq(token.immediate("{"), repeat($._token), "}"),

    true: (_) => "true",
    false: (_) => "false",
    nothing: (_) => "nothing",
    problem: (_) => "problem",

    comma: (_) => ",",
    colon: (_) => ":",
    dot: (_) => ".",

    operator: (_) =>
      choice("+", "-", "*", "/", "//", "%", "=", "<", ">", "<=", ">=", "==", "!="),

    number: (_) => /[0-9]+(\.[0-9]+(e-?[0-9]+)?)?/,
    name: (_) => /[a-z_][A-Za-z0-9_]*/,
    type_name: (_) => /[A-Z][A-Za-z0-9_]*/,
    comment: (_) => /#[^\n]*/,
  },
});
