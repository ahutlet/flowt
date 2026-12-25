# Putting a site online

`flowt build` makes one program without anything that has to be installed beside it. So any
computer with the same system can run it, together with its pages. The
[guest book](https://github.com/ahutlet/flowt/tree/main/examples/guest_book) in the examples is
a whole site for trying this: with templates, a database, and a login for its owner.

## With Docker

Its [Dockerfile](https://github.com/ahutlet/flowt/blob/main/examples/guest_book/Dockerfile)
builds the program in one step, and then only keeps the program and its pages:

```sh
cd examples/guest_book
docker build -t guest-book .
docker run -p 8080:8080 -v guest-book:/data -e GUEST_BOOK_PASSWORD="corn and oats" guest-book
```

Three things in it matter for every site:

- **It listens at `0.0.0.0:8080`.** `localhost` would only be the inside of the container.
- **What has to stay is in `/data`,** which Docker keeps when you replace the program. Here
  that is the database and the key of the site.
- **The password comes from outside,** with `-e`, and isn't in the image.

`docker stop` ends it well: whoever is being answered still gets that.

## Work beside the site

A site works on 16 answers at the same time. What takes long, such as sending emails, goes
beside it, in the same program:

```flowt
use network
use shared
use time

to respond to request: Request with eggs: Shared of Int returns Response
    return plain_page of "{now_in eggs} eggs so far" with 200

to lay changing eggs: Int with more: Int
    eggs = eggs + more

eggs = shared_of 0
is_open = shared_of true
parallel for part in ["site", "hens"]
    if part is "site"
        serve_sharing eggs at "localhost:8080" by respond otherwise continue
        set is_open to false
    while part is "hens" and now_in is_open
        change eggs with 1 by lay
        pause_seconds 1.0
```

One round of the loop is the site, and the other one does the work until the site ends.

## With https://

A site that everyone can use needs `https://`. Put a program in front of it that does this,
such as [Caddy](https://caddyserver.com), which gets the certificates by itself. This is its
whole `Caddyfile`:

```
guests.example.com {
    reverse_proxy localhost:8080
}
```

Caddy says who asks, and Flowt believes that if it comes from the same computer or network. So
`request.visitor` is still the real visitor, `may_sign_in` counts for each of them, and
cookies only go out over `https://`.
