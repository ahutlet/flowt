(function_definition (block) @function.inside) @function.around
(thing_definition (block) @class.inside) @class.around
(choice_definition (block) @class.inside) @class.around
(line start: (name) @_test . (text) (block) @test.inside (#eq? @_test "test")) @test.around
(comment) @comment.inside
(comment)+ @comment.around
