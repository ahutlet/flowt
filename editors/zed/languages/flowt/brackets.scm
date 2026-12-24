("(" @open ")" @close)
("[" @open "]" @close)
(insert "{" @open "}" @close)
((text "\"" @open "\"" @close) (#set! rainbow.exclude))
