# Tables

Spreadsheets can save a table as CSV: a line for each row, with commas between the fields.

```flowt
use tables

page = "name,eggs\nHenry,3\n\"Bella, the cow\",0\n"
for record in records_in page otherwise []
    print "{record["name"] otherwise "?"}: {record["eggs"] otherwise "0"}"
```

```text
Henry: 3
Bella, the cow: 0
```

`records_in` takes the names from the first line. `rows_in` gives every row as a list, also
the first one. Files with `;` or tabs between the fields work the same way.

To make one, hand over the rows:

```flowt
use tables

print table_page of [["name", "note"], ["Zoë", "corn, and oats"]]
```

```text
name,note
Zoë,"corn, and oats"

```

`contents of path` and `save page to path` read and write the file itself.
