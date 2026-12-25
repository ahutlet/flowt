# Logins and uploads

## Passwords

A site never stores a password. It stores what `password_hash` makes of it, and from that
nobody gets the password back:

```flowt
use logins

stored = password_hash of "corn and oats" otherwise fail
print password_fits "corn and oats" to stored
print password_fits "corn" to stored
```

```text
true
false
```

Trying one password takes about a twentieth of a second, on purpose. So somebody who steals
the list can't try millions of them.

Somebody can also try passwords on the site itself. `may_sign_in` says no after ten of them
for one name from one address, for 15 minutes:

```flowt
use logins
use network

to answer_login request: Request with key: SiteKey about stored: Text returns Response
    fields = form of request
    name = copy of fields["name"] otherwise ""
    if not (may_sign_in name from request with key)
        return plain_page of "That was often. Try again in 15 minutes." with 429
    if not (password_fits (fields["password"] otherwise "") to stored)
        return plain_page of "That isn't right." with 403
    response = redirect to "/"
    sign_in name in changing response with key
    return response
```

The tries stay in a file beside the key, `site.key.tries`, so they still count after a
restart. Nobody can read a name or an address in it.

## Who is signed in

`sign_in` lets the browser remember for 30 days who somebody is, and `signed_in_name` reads
it from the next request:

```flowt
use logins
use network

to respond to request: Request with key: SiteKey returns Response
    if request.path is "/login"
        # Check the password here first.
        response = redirect to "/"
        sign_in "Alex" in changing response with key
        return response
    name = signed_in_name of request with key otherwise "nobody"
    return web_page of "<h1>Hello {escaped of name}</h1>"

key = site_key at "site.key" otherwise fail
serve_sharing key at "localhost:8080" by respond otherwise fail
```

The key is made the first time, in the file `site.key`. Whoever has it can sign in as
anybody, so keep it out of git. If you delete it, everybody has to sign in again.

The [spec](/reference/language#_31-logins) has a whole site with a form for the password.

## Files from visitors

A form can send files if the page says so:

```html
<form method="post" enctype="multipart/form-data" action="/photo">
  <input type="file" name="photo">
  <button>Send</button>
</form>
```

`uploads of request` has them:

```flowt
use files
use network

to respond to request: Request returns Response
    for upload in uploads of request
        if not (is_picture upload)
            return plain_page of "Only pictures, please." with 400
        save_bytes upload.bytes to "photos/{upload.name}" otherwise
            return plain_page of "That couldn't be stored." with 500
    return redirect to "/"

serve at "localhost:8080" by respond otherwise fail
```

The visitor chooses the name, and what the browser says about the kind of file can be wrong.
`is_picture` looks at the bytes themselves. The name never leads out of the folder, but a
second file with the same name takes the place of the first.

A request can be up to 16 MB.

## Small things that the browser keeps

```flowt
use network

response = web_page of "<h1>Hello</h1>"
add Cookie(name: "colour", value: "red", days: 365) to changing response.cookies
```

`cookies of request` has them the next time, by name. A visitor can change these, so never
trust one that says who somebody is. That is what `sign_in` is for.
