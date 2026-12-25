# Databases

A database keeps a lot of things in a file and finds them again quickly, also when several
people change them at once:

```flowt
use database

thing Hen
    name: Text
    eggs: Int

farm = open_database at "farm.db" otherwise fail
run_sql "create table if not exists hens (name text, eggs integer)" in farm otherwise fail

bella = Hen(name: "Bella", eggs: 5)
run_sql_with bella by "insert into hens values (:name, :eggs)" in farm otherwise fail

hens: List of Hen = []
read_rows "select * from hens order by eggs" in farm into changing hens otherwise fail
for hen in hens
    print "{hen.name}: {hen.eggs} eggs"
```

Run it twice, and Bella is there twice: the file stays.

The words between the quotes are **SQL**, the language that nearly all databases have. Agents
know it well. `create table` makes a table, `insert` adds a row, `update` changes rows,
`delete` takes them out, and `select` finds them.

## Putting things in

`:name` stands for the field `name`. With a list of hens it does the same for each of them,
and if one goes wrong, none of them counts.

Never write the values into the SQL yourself, as in `"... where name = '{name}'"`. Somebody
could type a name that is SQL and delete your table. With `:name` or `?` that can't happen.

## Taking things out

`read_rows` fills what is there already. The columns go into the fields with the same names.

| Into | You get |
|---|---|
| `hens: List of Hen = []` | all rows |
| `hen: Hen or nothing = nothing` | the first row, or nothing |
| `number = 0` | one number, such as from `select count(*) from hens` |

To look for something, `read_rows_with` fills each `?`:

```flowt
use database

farm = open_database at ":memory:" otherwise fail
run_sql "create table hens (name text, eggs integer)" in farm otherwise fail
run_sql "insert into hens values ('Bella', 5), ('Ada', 2)" in farm otherwise fail

names: List of Text = []
read_rows_with 4 by "select name from hens where eggs > ?" in farm into changing names otherwise fail
print names
```

```text
["Bella"]
```

`":memory:"` is a database that is gone at the end, which is good for trying things and for
[tests](/learn/tests).

## All or nothing

Some changes belong together, such as taking a seat and writing the bill for it.
`all_or_nothing` does them in a function. If that fails, none of them counts:

```flowt
use database

thing Seat
    number: Int
    member: Text

to take_seat in club: Database with seat: Seat returns nothing or fails
    run_sql_with seat.member by "insert into bills values (?)" in club otherwise fail
    run_sql_with seat by "insert into seats values (:number, :member)" in club otherwise fail

club = open_database at ":memory:" otherwise fail
run_sql "create table seats (number integer primary key, member text)" in club otherwise fail
run_sql "create table bills (member text)" in club otherwise fail
for name in ["Ann", "Bo"]
    all_or_nothing in club with Seat(number: 1, member: copy of name) by take_seat otherwise
        print "{name} has no seat."
bills = 0
read_rows "select count(*) from bills" in club into changing bills otherwise fail
print "{bills} bill"
```

```text
Bo has no seat.
1 bill
```

`last_id in club` is the number of the row that was added last, and `rows_changed in club`
says how many rows the last statement changed.

## On a site

All answers can share one database:

```flowt
use database
use network

to respond to request: Request with farm: Database returns Response
    names: List of Text = []
    read_rows "select name from hens" in farm into changing names otherwise return plain_page of problem with 500
    return plain_page of "{names}" with 200

farm = open_database at "farm.db" otherwise fail
run_sql "create table if not exists hens (name text, eggs integer)" in farm otherwise fail
serve_sharing farm at "localhost:8080" by respond otherwise fail
```

An answer that stops with an error takes back what it began.

## Where it comes from

This is [SQLite](https://sqlite.org), which is in every phone and most browsers. Flowt brings
it along, and your program has it inside, so nothing has to be installed. The first time you
build a program with a database, that takes about 20 seconds longer.
