# A web page

A web server is a function that gets a request and returns a response:

```flowt
use network

to respond to request: Request returns Response
    if request.path is "/"
        return web_page of "<h1>Hello</h1><a href=/hens>The hens</a>"
    if request.path is "/hens", return plain_page of "Bella and Rosa" with 200
    return plain_page of "There is no such page." with 404

serve at "localhost:8080" by respond otherwise fail
```

Run it and open http://localhost:8080. It answers several visitors at the same time, and
a slow one doesn't hold up the others.

## With data that changes

```flowt
use network
use text

thing Farm
    animals: List of Text

to respond to request: Request with changing farm: Farm returns Response
    if request.path is "/add"
        name = copy of request.query["name"] otherwise ""
        if name is not "", add give name to changing farm.animals
        return redirect to "/"
    rows = joined from farm.animals with "<br>"
    return web_page of "{rows}<form action=/add><input name=name></form>"

farm = Farm(animals: ["Bella"])
serve_with changing farm at "localhost:8080" by respond otherwise fail
```

`serve_with` gives the answers one after the other, so nothing gets mixed up. For large
tables that never change, `serve_sharing` is faster.

If one slow answer shouldn't hold up the others, put what changes into a shared value. Then
only the change itself is done one after the other:

```flowt
use network
use shared

to add_visit changing visits: Int with more: Int returns Int
    visits = visits + more
    return visits

to respond to request: Request with visits: Shared of Int returns Response
    seen = changed visits with 1 by add_visit
    return web_page of "You are visitor number {seen}."

serve_sharing (shared_of 0) at "localhost:8080" by respond otherwise fail
```

It is gone when the program ends. What has to stay belongs in a [database](/learn/database).

This small page has a fault: a name with `<` in it becomes part of the page. Everything
that people type has to go through `escaped of` first. The
[farm site](https://github.com/ahutlet/flowt/blob/main/examples/web/farm_site.flowt) in
the examples does it right.

## When something goes wrong

If an answer stops with an error, that visitor gets an error page, your terminal shows the
line, and the site goes on. With `serve_with`, the data is then as it was before.

`"localhost:8080"` is for this computer alone. `"0.0.0.0:8080"` is for everyone who can
reach it. Flowt serves `http://`, so a public site needs a program such as Caddy in front
of it that does `https://`.

## When it should end

After Ctrl+C or `docker stop`, nobody new gets in, and those who are waiting still get their
answer. Then the program goes on with the line after `serve`, which is the place for a last
word or for saving something.

## Pictures and other files

`file_page` sends a file from a folder. The path comes from the visitor, so it never
leaves that folder. Films work too, because browsers get the part that they ask for:

```flowt
use files
use network

to respond to request: Request returns Response
    if request.path is "/", return web_page of "<img src=/hen.jpg>"
    return file_page of request.path in "{program_folder}/public"

serve at "localhost:8080" by respond otherwise fail
```

## Asking other sites

```flowt
use network

page = fetch from "https://example.com/" otherwise fail
if page.status is 200, print page.body

picture = fetch_bytes from "https://example.com/hen.jpg" otherwise fail
print "The picture has {count of picture} bytes."
```

`send_request` sends something to a program on the web:

```flowt
use json
use network

headers = ["Content-Type": "application/json"]
order = json_of ["eggs": 12]
answer = send_request "POST" to "https://example.com/orders" with headers with order otherwise fail
print answer.status
```

Most programs on the web want [JSON](/learn/json) and answer with it.

## Programs that aren't websites

Databases, printers and chat servers have rules of their own for what goes over a
connection. Often it is lines of text:

```flowt
use network

database = connect to "localhost:6379" otherwise fail
send_line "PING" to database otherwise fail
print read_line from database otherwise fail
close database
```

`read_line` fails when the other side ends the connection, or sends nothing for 30
seconds.
