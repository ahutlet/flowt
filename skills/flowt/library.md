# More of Flowt's library

For [guide.md](guide.md). `flowt fix` adds the `use` lines for these too.

- Time: `now`, `date of now`, `seconds_running`, `pause_seconds 0.5`. `due = time_from "2026-12-24" otherwise fail`, `in_days 21 from due`, `in_months 1 from due`, `days_from now to due`, `weekday of due`.
- JSON: `json_of value` for any value. `read_json page into changing weather otherwise fail` fills a thing or a list that is there already (`list: List of Day = []`). One value: `number_at "days.0.high" in page otherwise fail`, `text_at`, `whole_at`, `bool_at`, `items_at "days" in page`.
- Database (SQLite): `farm = open_database at "farm.db" otherwise fail`, `run_sql "create table ..." in farm otherwise fail`, `run_sql_with hen by "insert into hens values (:name, :eggs)" in farm` takes fields by name (a list of things: once for each), `read_rows "select * from hens" in farm into changing hens`, `read_rows_with 4 by "select * from hens where eggs > ?" in farm into changing hens`. Never put values into the SQL with { }.
- Network: `serve at "localhost:8080" by respond`, `serve_with changing farm at ...` for data that answers change, `file_page of request.path in "public"` for pictures and other files. `page = fetch from "https://..." otherwise fail`, then `page.status` and `page.body`. `send_request "POST" to address with headers with body`. Not a website: `c = connect to "host:123" otherwise fail`, `send_line "hi" to c`, `read_line from c`, `close c`.
- Files that aren't text: `file_bytes of path` gives a `List of UInt8`, `save_bytes list to path`. Both can fail. `program_folder` is where the program's own files are.
