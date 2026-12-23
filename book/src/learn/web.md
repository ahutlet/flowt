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

## Asking other sites

```flowt
use network

to status_of address: Text returns Int or fails
    page = fetch from address otherwise fail
    return page.status

print status_of "http://example.com/" otherwise 0
```
