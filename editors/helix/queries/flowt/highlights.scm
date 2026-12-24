; What comes later counts more.

(name) @variable
(type_name) @type
(number) @constant.numeric
(comment) @comment
[(true) (false)] @constant.builtin.boolean
(nothing) @constant.builtin
(problem) @variable.builtin
(operator) @operator
[(comma) (colon) (dot)] @punctuation.delimiter
["(" ")" "[" "]"] @punctuation.bracket

(text) @string
(escape) @constant.character.escape
(insert ["{" "}"] @punctuation.special)

[
  "if" "else" "for" "while" "break" "continue" "return" "print" "match"
  "fail" "fails" "otherwise" "parallel" "unsafe" "and" "or" "not" "is"
  "changing" "take" "give" "returns" "as" "async" "wait" "share" "try" "needs"
  "public" "thing" "choice" "constant" "foreign" "use"
  "of" "about" "to" "from" "with" "in" "by" "into" "at"
] @keyword

((name) @function . "of")
(line start: (name) @function
  . [(name) (type_name) (number) (text) (parentheses) "changing" "give" "to" "from" "with" "at" "about"])

(function_definition name: (_) @function)
(function_definition (name) @variable.parameter . (colon))
(constant_definition name: (_) @constant)
(thing_definition (block (line start: (name) @variable.other.member . (colon))))
(choice_definition (block (line start: (type_name) @type.enum.variant)))
(choice_definition (block (line (block (line start: (name) @variable.other.member . (colon))))))
(parentheses (name) @variable.other.member . (colon))
((dot) . (name) @variable.other.member)

(line start: (name) @keyword . (text) (#eq? @keyword "test"))
(line start: (name) @keyword
  . [(name) (type_name) (number) (text) (parentheses) (brackets) (true) (false) "not"]
  (#eq? @keyword "check"))
