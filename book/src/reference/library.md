# The library

Each part comes in with a line like `use text` at the top of a program. `flowt fix` adds
it for you. This page is made from
[the library itself](https://github.com/ahutlet/flowt/tree/main/library).

`or fails` means that the call needs an `otherwise`, and `or nothing` that there may be
no value. [Missing and failing](/learn/missing) explains both.

`count of`, `sum of`, `average of`, `smallest of`, `largest of`, `root of`, `add` and
`remove` are built in and need no `use`.

## text

Taking text apart, joining it, and finding things in it. Positions count letters from 0.

| Call | Gives | |
|---|---|---|
| `length of word` | Int | How many letters it has. |
| `letters of word` | List of Text | Each letter as a text of its own. |
| `lines of page` | List of Text | The lines without their ends. An end after the last line starts no new one. |
| `words of line` | List of Text | What is between the spaces, tabs and ends of lines. |
| `parts of line by mark` | List of Text | What is between the marks. Without any mark in it, that is the whole text. |
| `joined from parts with mark` | Text | Texts, numbers or anything else, as one text with the mark between them. |
| `part of word from first to last` | Text | Positions that the text doesn't have are left out. |
| `rest of word from first` | Text | The letters from this position on. |
| `place of wanted in word` | Int or nothing | The position of the first one, or nothing if it isn't in there. |
| `starts word with start` | Bool | Whether it begins with this. |
| `ends word with end` | Bool | Whether it ends with this. |
| `replace old with new in word` | Text | A new text in which every old part is a new one. |
| `trimmed of line` | Text | Without the spaces, tabs and ends of lines around it. |
| `is_letter c` | Bool | Whether this is one letter of any alphabet, and not a digit, a space or a mark. |
| `is_digit c` | Bool | Whether this is one digit from 0 to 9. |
| `unicode of c` | Int | The number that Unicode gives the first letter, such as 97 for "a". It is -1 for an empty text. |
| `letter from number` | Text or fails | The letter with this number. It fails if there is none. |
| `uppercase of word` | Text | The same in capital letters. |
| `lowercase of word` | Text | The same in small letters. |
| `repeated word by times` | Text | The same text many times, such as "repeated "-" by 20". |
| `left_aligned word in width` | Text | With spaces after it, up to this many letters. A longer text stays whole. |
| `right_aligned word in width` | Text | With spaces before it, up to this many letters. A longer text stays whole. |
| `text_bytes of word` | List of UInt8 | The bytes that a text has in a file, which are numbers from 0 to 255. Letters like "é" have more than one. |
| `text_from data` | Text or fails | The other way around. It fails if the bytes aren't text. |

## lists

Putting lists in order, and finding things in them.

| Call | Gives | |
|---|---|---|
| `sorted of list` | List of Item | A new list, from the smallest to the largest. |
| `sort changing list` |  | From the smallest to the largest. Those that are equal keep their order. |
| `filled with item by size` | List of Item | The same value many times, such as "filled with 0 by 240". |
| `reversed of list` | List of Item | A new list, from the last to the first. |
| `position of wanted in list` | Int or nothing | Where the first one is, or nothing if it isn't in the list. |
| `items of list from first to last` | List of Item | Positions that the list doesn't have are left out. |
| `keys of map` | List of Key | In the order in which they were added to the map. |
| `values of map` | List of Value | In the same order as the keys. |
| `ordered of list by key` | List of Item | The items in the order of what a function says about each of them, such as "ordered of animals by weight_of". Equal ones stay in the order they had. |
| `order changing list by key` |  | The same, in the list itself. |
| `filtered of list by test` | List of Item | The items that a test says yes to. |
| `converted of list by change` | List of Other | What a function makes of each item. |

## patterns

Finding things in a text by how it looks. [Patterns](/learn/patterns) shows how.

| Call | Gives | |
|---|---|---|
| `fields_like pattern in line` | Map of Text to Text or nothing | What stands at the names of a pattern if the whole text looks like it, or nothing. For "2026-12-24" and "&lt;year>-&lt;month>-&lt;day>" that is ["year": "2026", "month": "12", "day": "24"].  A name takes as few letters as it can, and at least one. After a colon it can say more: &lt;age: digits>, &lt;price: number> for one such as -5 or 2.50, &lt;word: letters>, &lt;word: word> for letters, digits and "_", &lt;rest: any> for anything, also nothing. &lt;> takes some letters without giving them, and a space in the pattern stands for one or more spaces and tabs. A "&lt;" that starts no such name is only that. |
| `is_like pattern in line` | Bool | Whether the whole text looks like the pattern. |
| `all_like pattern in page` | List of Map of Text to Text | The same for everything in a text that looks like the pattern, one after the other. What a name takes ends with its line. A name at the end of the pattern has nothing after it that could end it, so &lt;site> goes on to the next space there, and &lt;rest: any> to the end of the line. |

## files

Files and folders. A path is a text, such as `"photos/2026/hen.jpg"`.

| Call | Gives | |
|---|---|---|
| `program_folder` | Text | Where the program itself is, for files that belong to it. With "flowt run" that is the folder of its ".flowt" file, wherever it was started from. |
| `contents of path` | Text or fails | All the text in a file. It fails if that isn't text. |
| `save page to path` | or fails | Replaces what is in the file, if there is one. That happens in one step, so nobody ever sees half of it. |
| `file_bytes of path` | List of UInt8 or fails | What is in a file that isn't text, such as a picture. Each byte is a number from 0 to 255. |
| `save_bytes data to path` | or fails |  |
| `append line to path` | or fails | Adds to the end of a file, and makes it if there is none. |
| `append_bytes data to path` | or fails | The same for what isn't text. So a file can be larger than the memory. |
| `files in folder` | List of Text or fails | The names are in order, and don't have the folder in them. |
| `folders in folder` | List of Text or fails | The same for the folders in a folder. |
| `all_files in folder` | List of Text or fails | The names of all files in a folder and in the folders in it, such as "2026/hen.jpg". It has links to files but doesn't go through those to folders, and it fails if it can't read some of it. |
| `everything in folder` | FolderParts or fails | The same with folders and links, also if some of it can't be read. It only fails if the folder itself can't be. |
| `is_file at path` | Bool | Whether there is a file here. A pipe with a name is none, because reading it would wait for somebody who writes. |
| `is_folder at path` | Bool | Whether there is a folder here. |
| `is_link at path` | Bool | Whether this is a link to another place, and not the file or the folder itself. |
| `file_size of path` | Int or fails | In bytes. |
| `changed_at path` | Time or fails | When somebody last wrote into the file. |
| `copy_file from old to new` | or fails | These two never replace anything. |
| `move_file from old to new` | or fails |  |
| `file_part of path from start by most` | List of UInt8 or fails | A part of a file, for one that is too large to read at once: so many bytes from this place on, which counts from 0. At the end of the file there are fewer, or none. |
| `file_lines of path` | FileLines or fails |  |
| `next_from changing lines` | Text or nothing | The next line without its end, or nothing after the last one. What isn't text in it becomes a question mark in a diamond. |
| `file_name of path` | Text | The name at its end, such as "hen.jpg" for "photos/hen.jpg". |
| `folder_of path` | Text | The folder that it is in, such as "photos" for "photos/hen.jpg", and "." for a name alone. |
| `file_ending of path` | Text | What comes after the last dot of the name, in small letters, such as "jpg". Without one it is an empty text. |
| `delete_file at path` | or fails | Deletes a file for good. |
| `delete_folder at path` | or fails | Deletes a folder for good, with everything in it. A link in it goes, and not what it leads to. It refuses to delete the home folder, or one that this program works in. |
| `temporary_folder` | Text or fails | A new, empty folder where the system keeps what is only needed for a while. Nobody else can look into it. Delete it with delete_folder when it isn't needed any more. |
| `make_folder at path` | or fails | Also makes the folders it is in. It is fine if the folder is already there. |

A **`FolderParts`** has `files: List of Text = []`, `folders: List of Text = []`, `links: List of Text = []`, `left_out: List of Text = []`. What is in a folder and in the folders in it. All names are without the first folder, and in order.

A **`FileLines`** has `path: Text`, `file: OpenFile`, `place: Int = 0`, `bytes: List of UInt8 = []`, `used: Int = 0`, `is_over: Bool = false`, `trouble: Text = ""`. The lines of a file, one after the other, for one that is too large to read at once.

A **`OpenFile`** has `number: Int`, `copied by opened_twice`, `freed by let_go`. A file that stays open, also if somebody deletes it or puts another one in its place.

## database

Databases in a file, with SQLite. [Databases](/learn/database) shows how.

| Call | Gives | |
|---|---|---|
| `open_database at path` | Database or fails | Opens a file, or makes it if there is none. ":memory:" is a database that is gone when the program ends, which is good for tests. |
| `close_database database` |  | It is fine if that has already happened. At the end of a program they all close. |
| `run_sql words in database` | or fails | Does what the SQL says, such as making a table. It can have several statements, with ; between them. |
| `run_sql_with values by words in database` | or fails | The same with values from outside, which never belong into the SQL itself. A ":name" in the SQL gets the field with that name, and each "?" the next value. With a list of things it does that for each of them, and if one fails, none of them counts. |
| `read_rows words in database into changing result` | or fails | Reads what a "select" gives. A list gets all rows, and a thing or a number the first one. The columns go into the fields with the same names. If it fails, nothing changes. |
| `read_rows_with values by words in database into changing result` | or fails | The same for a "select" with values from outside, as in run_sql_with. |
| `last_id in database` | Int | The number of the row that was added last. An answer to a visitor, or a round of a parallel loop, only sees its own. |
| `rows_changed in database` | Int | How many rows the last SQL changed, added or deleted. It is 0 if there was none that fits, such as after "update hens set eggs = 3 where id = 99". |
| `all_or_nothing in database with value by step` | or fails | Several changes that belong together, such as taking a seat and paying for it: all of them count, or none if the function fails. Meanwhile the others who use this database wait. |

A **`Database`** has `number: Int`. An open database. Copies of it are still the same one.

## input

What a person types, and the words after the program's name.

| Call | Gives | |
|---|---|---|
| `next_line` | Text or nothing | Nothing at the end of the input. |
| `answer to question` | Text or nothing | Shows the question first, and waits on the same line. |
| `arguments` | List of Text | What was written after the program's name. |
| `setting name` | Text or nothing | A setting from outside of the program, which is an environment variable. That is the place for passwords, because they never belong into the code. |
| `show_problem line` |  | Shows a line apart from what is printed, on stderr. That is for what went wrong while the program goes on: whoever sends the output to a file still sees it. |
| `end_program with status` |  | Ends the program right here. The program that started it gets this number, from 0 to 255, and 0 says that all went well. For something that went wrong, "fail" with a reason is better. |

## math

Rounding, powers, logarithms and angles. [Math](/learn/math) shows how.

| Call | Gives | |
|---|---|---|
| `rounded of number` | Int | The nearest whole number, and a half goes away from zero: 2.5 becomes 3. What doesn't fit in an Int becomes the largest or the lowest one, and nan becomes 0. |
| `rounded_down of number` | Int | The next whole number below it, or itself: 2.7 becomes 2, and -2.7 becomes -3. |
| `rounded_up of number` | Int | The next whole number above it, or itself: 2.1 becomes 3. |
| `nearest step to number` | Float | The nearest number with such steps: "nearest 0.05 to 2.47" is 2.45, and "nearest 100.0 to 1234.0" is 1200. A half goes away from zero. |
| `distance from one to other` | Int | How far it is from one number to another, whichever is larger. What doesn't fit in an Int becomes the largest one. |
| `remainder of number by size` | Int | What is left after dividing, always from 0 up to the second number. "%" gives less than zero for a number below zero. It is 0 for a second number that isn't above zero. |
| `common_divisor of one with other` | Int | The largest number that divides both, such as 6 for 12 and 18. |
| `absolute of number` | Float | The number without its minus. |
| `limited value from low to high` | Value | The value itself, or the end that it is beyond. |
| `is_number number` | Bool | Whether it is an ordinary number. "root of -1" is nan, which is none, and neither is infinity. |
| `median of numbers` | Float | The one in the middle after sorting, or halfway between the two in the middle. It is nan for an empty list, and if one of them is nan. |
| `standard_deviation of numbers` | Float | How far the numbers usually are from their average: the root of the average of the squares. It is for all of a group and not for a sample of it, as STDEV.P in a spreadsheet, and nan for an empty list. |
| `power of base by exponent` | Float | A number to a power, such as 9.0 for "power of 3.0 by 2.0". The power can also be 0.5 or below zero. A number below zero with a power that isn't whole gives nan. |
| `exponential of number` | Float | The number e, which is about 2.718, to a power. That is how something grows that grows by a part of itself all the time. |
| `natural_logarithm of number` | Float | To which power the number e has to go for this number. It is nan for a number below zero. |
| `logarithm of number by base` | Float | To which power the base has to go for this number, such as 3 for 1000 with the base 10. |
| `radians of degrees` | Float | Angles are in radians here, as in most programs: all of the way around is 2 * pi. |
| `degrees of radians` | Float |  |
| `sine of angle` | Float |  |
| `cosine of angle` | Float |  |
| `tangent of angle` | Float |  |
| `arcsine of number` | Float | The angle with this sine, from -pi / 2 to pi / 2. It is nan for a number beyond 1 or -1. |
| `arccosine of number` | Float | The angle with this cosine, from 0 to pi. It is nan for a number beyond 1 or -1. |
| `arctangent of number` | Float | The angle with this tangent, from -pi / 2 to pi / 2. |
| `angle to right by up` | Float | The angle of the way from the middle to a point that is so far to the right and so far up, from -pi to pi. Straight to the right is 0. |

## time

The clock, dates, and waiting.

| Call | Gives | |
|---|---|---|
| `now` | Time | The time on the clock where the program runs. |
| `date of time` | Text | Such as "2026-12-23". |
| `clock of time` | Text | Such as "09:05:00". |
| `world_time of time` | Text | A time the way programs all over the world write it, such as "2026-12-24T18:30:05Z". That is the time in Greenwich, and time_from makes the time here of it again. |
| `weekday of time` | Text | Such as "Thursday". |
| `month_name of time` | Text | Such as "December". |
| `time_from written` | Time or fails | A date that somebody wrote, such as "2026-12-24", "2026-12-24 18:30" or "2026-12-24T18:30:05Z". A time from another part of the world, with "Z" or "+02:00" at its end, becomes the time on the clock here. |
| `days_from first to second` | Int | How many days it is from one date to the other. It is below zero if the second one comes first. What the clock shows doesn't matter. |
| `seconds_from first to second` | Int |  |
| `in_days count from start` | Time | So many days later, or before for a number below zero, at the same time of day. |
| `in_months count from start` | Time | On the same day of the month, or on the last one if that month is shorter. |
| `in_seconds count from start` | Time |  |
| `seconds_at time` | Int | A time as one number, to store or to compare: the seconds since 1970 began. |
| `time_at seconds` | Time | The other way around. |
| `seconds_since_1970` | Int |  |
| `seconds_running` | Float | How long the program has been running. It never goes back. |
| `pause_seconds seconds` |  | Does nothing for this long, such as 0.5 for half a second. |

A **`Time`** has `year: Int`, `month: Int`, `day: Int`, `hour: Int`, `minute: Int`, `second: Int`, `is_repeated: Bool = false`. 

## json

The text that most programs on the web answer with.

| Call | Gives | |
|---|---|---|
| `json_of value` | Text | Any value as JSON. A thing has its fields by their names, and nothing is null. |
| `readable_json of value` | Text | The same on several lines, for a file that people read and change. |
| `read_json page into changing value` | or fails | Reads JSON into a value that is already there, such as a thing or a list of them. A field that isn't in the JSON stays as it was, and one that the thing doesn't have is left out. The names can also be written like firstName. In a list everything is new, so there only what may be nothing can be missing. If it fails, nothing changes. |
| `text_at path in page` | Text or fails | The text at a path, such as "days.0.name" for the name of the first day. An empty path is for all of it. |
| `number_at path in page` | Float or fails |  |
| `whole_at path in page` | Int or fails |  |
| `bool_at path in page` | Bool or fails |  |
| `json_at path in page` | Text or fails | Any part of it, as JSON of its own. read_json can go on with that. |
| `items_at path in page` | List of Text or fails | The items of the list at a path, each as JSON of its own. |
| `names_at path in page` | List of Text or fails | The names of all fields at a path. |

## tables

Tables as spreadsheets save them (CSV). [Tables](/learn/tables) shows how.

| Call | Gives | |
|---|---|---|
| `rows_in page` | List of List of Text or fails | Every row with its fields. Between those can also be ";" or a tab, as some spreadsheets write it: it is the sign that the first line has most of. Empty lines are left out. |
| `records_in page` | List of Map of Text to Text or fails | The same with the names from the first line: each row knows its fields by them. A row can leave out the last ones. |
| `table_page of rows` | Text | The text of a table, with commas. Fields get quotes where they need them. |
| `record_page of records` | Text | The same for rows that know their fields by name, with the names in the first line. They come in the order in which the rows have them. |

## programs

Starting other programs. [Other programs](/learn/programs) shows how.

| Call | Gives | |
|---|---|---|
| `run_program name with words` | Finished or fails | Starts a program and waits for its end. It fails if there is no such program. If that has a problem of its own, its status says so. |
| `finished of program` | Finished or fails | The same with everything that can be said about it. |

A **`Program`** has `name: Text`, `words: List of Text = []`, `input: Text = ""`, `folder: Text = ""`, `seconds: Float or nothing = nothing`. A program to start. No shell looks at the words, so signs such as "*" and ";" mean nothing in them, also if a stranger wrote them.

A **`Finished`** has `status: Int`, `output: Text`, `errors: Text`. What came of it.

## options

The options of a program that is used in a terminal. [Options](/learn/options) shows how.

| Call | Gives | |
|---|---|---|
| `read_options words into changing settings` | or fails | Each field of the thing is an option with its name: "port" is --port, "output_file" is --output-file, and "is_quiet" is --quiet. The first values of the fields are what counts without an option. A list gets a value each time, and what comes without an option goes into a field called "words", which is a list too. If it fails, nothing changes. |
| `options_text of settings` | Text | What a program can say after --help: a line for each option, with what counts without it. |

## pages

Web pages from files with HTML. [Pages](/learn/pages) shows how.

| Call | Gives | |
|---|---|---|
| `page_from path with value` | Text or fails | A page from a template in a file. The value is a thing or a map, and <code v-pre>{{name}}</code> in the template is its field with that name. What stands between <code v-pre>{{for hen in hens}}</code> and <code v-pre>{{end}}</code> is there for each of them, with <code v-pre>{{for name, age in ages}}</code> for a map, and <code v-pre>{{if is_open}}</code>, <code v-pre>{{else}}</code> and <code v-pre>{{end}}</code> choose. <code v-pre>{{include "menu.html"}}</code> is another file from the same folder. |
| `filled_page template with value` | Text or fails | The same with the template itself in place of a file. |

## shared

What several answers or rounds of a loop change together.

| Call | Gives | |
|---|---|---|
| `shared_of state` | Shared of State |  |
| `change shared with value by step` |  | Changes it with a function of the program, which gets what is shared as "changing", and one more value: "change visits with request.path by add_visit". The others wait meanwhile, so the function should be quick. If it stops with an error, nothing has changed. |
| `changed shared with value by step` | Result | The same, and gives what the function returns. |
| `set shared to value` |  | Puts something else in its place: "set is_open to false". |
| `now_in shared` | State | A copy of how it is now. To look at one thing in something large, "changed" is quicker. |

A **`Shared of any State`** has `state: Memory of State`, `numbers: Memory of Int`, `copied by same_shared`, `freed by leave_shared`. A value that several can change, one after the other. A copy of this is the same value, and not another one.

## logins

Passwords, and who is signed in on a site. [Logins](/learn/logins) shows how.

| Call | Gives | |
|---|---|---|
| `password_hash of word` | Text or fails | What to store in place of a password. Nobody can get the password back from it, and the same password gives something else each time. It fails with more than 4096 bytes. |
| `password_fits word to stored` | Bool | Whether a password is the one that this was made from. It takes about as long if there is nothing stored, so that nobody can find out in that way who has a login. |
| `site_key at path` | SiteKey or fails | The key of a site from a file, which is made if it isn't there. Only the program should be able to read it, and it doesn't belong into git. Without it, everybody has to sign in again. Who tried passwords lately stays in a file beside it, so a restart doesn't forget that. |
| `site_key_from word` | SiteKey or fails | The key from somewhere else, such as a setting. Then a restart forgets who tried passwords. |
| `may_sign_in name from request with key` | Bool | Whether this visitor may try a password for this name now. Ask before password_fits: each time counts as a try. After 10 tries for one name, or 100 for all names, they have to wait until the first ones are 15 minutes old. Those that ended with sign_in don't count. |
| `sign_in name in changing response with key` |  | Remembers who somebody is, for 30 days. The browser gets a cookie that says so, and only this key can make one. |
| `sign_out changing response` |  |  |
| `signed_in_name of request with key` | Text or nothing | Who sent this request, or nothing if nobody is signed in. A form that another site sent in their name counts as sent by nobody. |
| `signed_in_since of request with key` | Int or nothing | Since when, as the seconds since 1970. A site can store for each person from when on their logins count, such as since they changed their password, and take an older one for nobody. That signs them out everywhere. |

A **`SiteKey`** has `secret: Text`, `tries: Shared of SignInTries`. What makes the cookies of a site its own. Whoever has it can sign in as anybody.

A **`SignInTries`** has `seconds: Map of Text to List of Int = []`, `newest: Map of Text to Text = []`, `path: Text = ""`, `lines: Int = 0`, `most_lines: Int = 0`. What a site knows of those who tried a password lately. may_sign_in and sign_in take care of it.

## email

Sending emails. [Emails](/learn/email) shows how.

| Call | Gives | |
|---|---|---|
| `send_email email by server` | or fails | Sends an email, or fails. If all went well, the server has it, which doesn't say yet whether it arrives. |
| `email_text of email` | Text or fails | The email the way it goes out, for a program that sends it in another way or keeps it. |

A **`MailServer`** has `host: Text`, `name: Text = ""`, `password: Text = ""`. Where to send emails to, and who does it. The host, the name and the password are what an email program asks for too. The password belongs into a setting and not into the code.

A **`Attachment`** has `name: Text`, `kind: Text = "application/octet-stream"`, `bytes: List of UInt8`. A file that goes along.

A **`Email`** has `sender: Text`, `receivers: List of Text`, `subject: Text`, `body: Text`, `html: Text = ""`, `answers_to: Text = ""`, `hidden: List of Text = []`, `files: List of Attachment = []`. 

## codes

Fingerprints, base64, secret keys, signatures, and locking.

| Call | Gives | |
|---|---|---|
| `fingerprint of data` | Text | 64 digits that belong to these bytes alone: with SHA-256, nobody can make other bytes that have the same ones. It isn't for passwords, which `logins` looks after. |
| `hex of data` | Text | Two digits for each byte, from 0 to 9 and a to f. |
| `from_hex word` | List of UInt8 or fails |  |
| `base64 of data` | Text | Four letters for three bytes, as in emails and web pages. |
| `from_base64 word` | List of UInt8 or fails | With or without "=" at the end, and also with "-" and "_", as web addresses have it. |
| `secret_bytes of size` | List of UInt8 or fails | Bytes that nobody can guess, from the system. The random numbers in `random` are for games. |
| `secret_key` | Text or fails | A key of 64 digits that nobody can guess. |
| `signature of data with key` | Text | 64 digits that only somebody with this key can make for these bytes, with HMAC-SHA256. So they show who a message is from, and that nobody changed it. |
| `locked data with key` | List of UInt8 or fails | The bytes locked, so that nobody can read or change them without this key. That is for what a program has to get back later, such as the password for another site. It comes out different each time. The key is one from secret_key, and whoever loses it loses what is locked. |
| `unlocked data with key` | List of UInt8 or fails | What was locked with this key. It fails with another key, or if anybody changed it. |
| `is_same_secret one with other` | Bool | Whether two secrets are the same. `is` stops at the first letter that differs, and how long that takes tells somebody who guesses how far they are. This always takes as long. |

## random

Random numbers. They are for games and tests, not for keeping secrets.

| Call | Gives | |
|---|---|---|
| `random from first to last` | Int | If the last one is below the first, this gives the first. |
| `random_part` | Float | From 0 up to, but not including, 1. |
| `seed_random with number` |  | After this, the same numbers come every time. |
| `random_item of list` | Item or nothing | Nothing if the list is empty. |
| `shuffle changing list` |  | Puts the items in an order that nobody can predict. |

## bits

Single bits of a number, for formats and codes that other programs made.

| Call | Gives | |
|---|---|---|
| `shared_bits of a with b` | UInt64 | The bits that are on in both. |
| `all_bits of a with b` | UInt64 | The bits that are on in one of them, or in both. |
| `different_bits of a with b` | UInt64 | The bits that are on in only one of them. |
| `flipped_bits of a` | UInt64 | Those that are on go off, and the other way around. |
| `moved_up a by places` | UInt64 | Each bit goes so many places up, which doubles the number each time. Those that go out at the top are gone. |
| `moved_down a by places` | UInt64 | Each bit goes so many places down, which halves the number each time. |
| `turned a by places` | UInt64 | Like moved_up, but those that go out at the top come in again at the bottom. |
| `count_of_bits in a` | Int | How many bits are on. |
| `zeros_before a` | Int | How many bits are off before the first one that is on, counted from the top. |
| `zeros_after a` | Int | How many bits are off after the last one that is on. |
| `wrapped_sum of a with b` | UInt64 | Math that never stops the program. A number that gets too large starts again at 0, like a clock after 12. |
| `wrapped_difference of a with b` | UInt64 |  |
| `wrapped_product of a with b` | UInt64 |  |
| `upper_product of a with b` | UInt64 | What is too large for wrapped_product: how often the number started again at 0. |
| `bits_of_whole number` | UInt64 | The 64 bits that a number is kept as, and back again. |
| `whole_from_bits bits` | Int |  |
| `bits_of_decimal number` | UInt64 |  |
| `decimal_from_bits bits` | Float |  |

## memory

Memory that a program looks after itself, only under `unsafe`. It is for building things such as lists.

| Call | Gives | |
|---|---|---|
| `resize changing memory to places` |  | Gives it room for so many values. Those that are in it stay, as far as there is room. With 0 all of it goes back to the system. The values in it aren't freed. |
| `put take item into memory at place` |  | Moves a value into a place. What was there before isn't freed. |
| `taken from memory at place` | Item | Moves the value out of a place. After that there is nothing in it. |
| `copy_at place in memory` | Item | A copy of the value in a place, which stays there. |
| `move_items in memory from first to other by number` |  | Moves so many values to other places in the same memory, also if the old and the new places overlap. |
| `items_of changing list` | Memory of Item | The memory of a list, for moving its items to other places. In the end each place has to have an item again. It counts only until the list changes in another way. |

A **`Memory of any Item`** has `start: Handle or nothing = nothing`. Room for values of one type, side by side. Memory() has no room yet.

## network

Web pages: asking for them, and answering those who ask.

| Call | Gives | |
|---|---|---|
| `web_page of html` | Response | A page in HTML, for the browser. |
| `json_page of value` | Response | Any value as JSON, for programs that ask, and for the scripts of a page. |
| `plain_page of words with status` | Response | A page with only text, and a status such as 404. |
| `redirect to path` | Response | Sends the browser to another page, such as after a form. |
| `file_page of path in folder` | Response | A file from a folder of the site, such as a picture or a style sheet. The path comes from the visitor, so it can't lead out of the folder or to a hidden file. For a folder it is the file index.html in there. |
| `escaped of words` | Text | Text for a web page. What people typed can have marks that mean something in HTML, so everything from outside has to go through this. |
| `encoded of words` | Text | Text for a part of an address, such as a name after a "?". Signs that mean something there become "%3F" and the like. |
| `form of request` | Map of Text to Text | The fields of a form that was sent, by their names. The files in it are in the uploads. |
| `values_for field in request` | List of Text | Everything that was sent for one field, for a form where several can be ticked. "form" only has the last one. |
| `uploads of request` | List of Upload | The files that came with a form. Its page needs `&lt;form method="post" enctype="multipart/form-data">`. |
| `is_picture upload` | Bool | Whether an upload really is a picture that browsers show: PNG, JPEG, GIF or WebP, with the right end of its name. Anything can be in a file that is only called so. |
| `form_body of fields` | Text | Fields the way a form sends them, such as "name=Bella&age=4", for the body of a request. |
| `cookies of request` | Map of Text to Text | What the browser kept for this site, by name. |
| `serve at address by answer` | or fails | Answers everyone who asks, several at the same time. It fails if it can't start, for example because another program has the address. "localhost:8080" is for this computer alone, and "0.0.0.0:8080" for everyone who can reach it.  It ends when the system tells the program to, such as after Ctrl+C. Whoever is being answered still gets that, and then the program goes on with what comes after.  If an answer stops with an error, that visitor gets an error page, and the others don't notice. |
| `serve_sharing shared at address by answer` | or fails | The same with something that all answers look at and none of them changes, such as tables that take a while to make. It isn't copied for each answer. |
| `serve_with changing state at address by answer` | or fails | The same with something that the answers can change. They come one after the other, so that each sees what the one before it did. One that stops with an error changes nothing: each works on a copy, which is only kept if all went well. |
| `fetch from address` | Response or fails | Opens an address with "http://" or "https://". If the page has moved, this goes where it is now. It fails if there is no answer. A page that doesn't exist is an answer too, with the status 404. |
| `fetch_bytes from address` | List of UInt8 or fails | The same for what isn't text, such as a picture. This also fails if the page doesn't exist. |
| `send_request method to address with headers with body` | Response or fails | Sends a request to a program on the web, such as "POST" with what it should store. The answer comes as it is, also if the page has moved. |
| `answer_for request` | Response or fails | The same with everything that can be said about it, also for what isn't text, such as a picture. If the answer isn't text, its body is empty and its bytes have it. |
| `connect to address` | Connection or fails | To a program that isn't a website, such as "localhost:3493". What goes over the connection is up to that program. |
| `send_line line to connection` | or fails | With the end of the line after it. |
| `send_text words to connection` | or fails | Without an end of the line. |
| `send_bytes data to connection` | or fails |  |
| `read_line from connection` | Text or fails | Waits for the next line, and gives it without its end. It fails when the other side ends the connection, or sends nothing for 30 seconds. After 30 seconds the connection is still open, and a program can go on waiting. |
| `read_bytes count from connection` | List of UInt8 or fails | Waits for exactly so many bytes. |
| `is_open connection` | Bool | Whether something can still come. |
| `close connection` |  | Ends the connection. It is fine if that has already happened. |

A **`Request`** has `method: Text`, `path: Text`, `query: Map of Text to Text`, `headers: Map of Text to Text`, `body: Text`, `bytes: List of UInt8 or nothing = nothing`, `visitor: Text = ""`. 

A **`WebRequest`** has `address: Text`, `method: Text = "GET"`, `headers: Map of Text to Text = []`, `body: Text = ""`, `bytes: List of UInt8 or nothing = nothing`. What to send to a program on the web.

A **`Upload`** has `field: Text`, `name: Text`, `kind: Text`, `bytes: List of UInt8`. A file that a visitor sent with a form.

A **`Cookie`** has `name: Text`, `value: Text`, `days: Int or nothing = nothing`, `scripts_can_read: Bool = false`. Something small that a browser keeps for a site, and sends along with each request.

A **`Response`** has `status: Int = 200`, `headers: Map of Text to Text = []`, `body: Text = ""`, `bytes: List of UInt8 or nothing = nothing`, `file: Text or nothing = nothing`, `cookies: List of Cookie = []`. 

A **`Connection`** has `number: Int`. To another program. Copies of it are still the same connection.

## numbers

Reading numbers that are written in a text. Every program has this part, without a `use`.

| Call | Gives | |
|---|---|---|
| `Int from line` | Int or fails | Fails if the text isn't a whole number, or if that is too large. |
| `Int8 from line` | Int8 or fails |  |
| `Int16 from line` | Int16 or fails |  |
| `Int32 from line` | Int32 or fails |  |
| `UInt8 from line` | UInt8 or fails |  |
| `UInt16 from line` | UInt16 or fails |  |
| `UInt32 from line` | UInt32 or fails |  |
| `UInt64 from line` | UInt64 or fails |  |
| `Float from line` | Float or fails | Fails if the text isn't a number. |
| `Float32 from line` | Float32 or fails |  |
