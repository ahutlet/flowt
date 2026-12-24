; What comes later counts more.

(name) @variable
(type_name) @type
(number) @number
(comment) @comment
[(true) (false)] @boolean
(nothing) @constant.builtin
(problem) @variable.special
(operator) @operator
[(comma) (colon) (dot)] @punctuation.delimiter
["(" ")" "[" "]"] @punctuation.bracket

(text) @string
(escape) @string.escape
(insert) @embedded
(insert ["{" "}"] @punctuation.special)

[
  "if" "else" "for" "while" "break" "continue" "return" "print" "match"
  "fail" "fails" "otherwise" "parallel" "unsafe" "and" "or" "not" "is"
  "changing" "take" "give" "returns" "as" "async" "wait" "share" "try" "needs"
  "public" "thing" "choice" "constant" "foreign" "use"
] @keyword

; The small words of a call belong to its function.
["of" "about" "to" "from" "with" "in" "by" "into" "at"] @keyword
(function_definition "to" @keyword)

; A call: a name before "of", or at the start of a line that stores nothing.
((name) @function . "of")
(line start: (name) @function
  . [(name) (type_name) (number) (text) (parentheses) "changing" "give" "to" "from" "with" "at" "about"])

(function_definition name: (_) @function)
(function_definition (name) @variable.parameter . (colon))
(constant_definition name: (_) @constant)
(thing_definition name: (_) @type)
(choice_definition name: (_) @type)

; Fields, where they are defined, given and used.
(thing_definition (block (line start: (name) @property . (colon))))
(choice_definition (block (line start: (type_name) @variant)))
(choice_definition (block (line (block (line start: (name) @property . (colon))))))
(parentheses (name) @property . (colon))
((dot) . (name) @property)

; These two are only words of Flowt where they stand like this.
(line start: (name) @keyword . (text) @title (#eq? @keyword "test"))
(line start: (name) @keyword
  . [(name) (type_name) (number) (text) (parentheses) (brackets) (true) (false) "not"]
  (#eq? @keyword "check"))
((name) @function . "of" (#eq? @function "copy"))
