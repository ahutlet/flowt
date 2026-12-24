" Colours for Flowt. Works in Vim too.
if exists("b:current_syntax")
  finish
endif

syntax case match

syntax match flowtName /\<[a-z_][A-Za-z0-9_]*\>/
syntax match flowtType /\<[A-Z][A-Za-z0-9_]*\>/
syntax match flowtNumber /\<[0-9]\+\(\.[0-9]\+\(e-\?[0-9]\+\)\?\)\?\>/
syntax match flowtOperator "[-+*/%=<>]\|!="

" A call: a name before "of", or at the start of a line that stores nothing.
syntax match flowtFunction /\<[a-z_][A-Za-z0-9_]*\>\ze of\>/
syntax match flowtFunction /^\s*\zs[a-z_][A-Za-z0-9_]*\ze\s\+\([a-zA-Z0-9"(]\)\@=/ 
syntax match flowtField /\.\@<=[a-z_][A-Za-z0-9_]*/
syntax match flowtField /\<[a-z_][A-Za-z0-9_]*\ze:/

syntax keyword flowtWord if else for while break continue return print and or not is
syntax keyword flowtWord thing public returns changing take give fail fails otherwise
syntax keyword flowtWord of about to from with in by into at
syntax keyword flowtWord use choice match constant parallel unsafe foreign as
syntax keyword flowtWord async wait share try needs
syntax keyword flowtValue true false nothing problem

syntax match flowtDefined /\(^\(public \)\?to \)\@<=[A-Za-z_][A-Za-z0-9_]*/
syntax match flowtWord /^test\ze "/
syntax match flowtWord /\(^\|,\)\s*\zscheck\ze [^=:]/

syntax match flowtEscape /\\.\|{{\|}}/ contained
syntax region flowtInsert matchgroup=flowtBrace start=/{{\@!/ end=/}/ contained contains=TOP oneline
syntax region flowtText start=/"/ end=/"/ contains=flowtEscape,flowtInsert oneline
syntax region flowtText start=/"""\s*$/ end=/"""/ contains=flowtEscape,flowtInsert
syntax sync minlines=200
syntax match flowtComment /#.*/ contains=@Spell

highlight default link flowtWord Keyword
highlight default link flowtValue Boolean
highlight default link flowtType Type
highlight default link flowtNumber Number
highlight default link flowtOperator Operator
highlight default link flowtFunction Function
highlight default link flowtDefined Function
highlight default link flowtField Identifier
highlight default link flowtText String
highlight default link flowtEscape SpecialChar
highlight default link flowtBrace Special
highlight default link flowtComment Comment

let b:current_syntax = "flowt"
