; A button beside each test.
(line
  start: (name) @_test
  . (text) @run
  (#eq? @_test "test")
  (#set! tag flowt-test))
