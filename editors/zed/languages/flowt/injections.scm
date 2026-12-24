; The SQL that goes to a database.
(line
  start: (name) @_call
  (text (letters) @injection.content)
  (#any-of? @_call "run_sql" "run_sql_with" "read_rows" "read_rows_with")
  (#set! injection.language "sql"))
