(comment) @annotation

(function_definition
  "public"? @context
  "to" @context
  name: (_) @name) @item

(thing_definition
  "public"? @context
  "thing" @context
  name: (_) @name) @item

(choice_definition
  "public"? @context
  "choice" @context
  name: (_) @name) @item

(constant_definition
  "public"? @context
  "constant" @context
  name: (_) @name) @item

(line
  start: (name) @context
  . (text) @name
  (#eq? @context "test")) @item
