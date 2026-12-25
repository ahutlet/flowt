# Pages from files

HTML is easier to read and to change in a file of its own. This is `pages/hens.html`:

```html
<h1>{{title}}</h1>
{{for hen in hens}}
  <li class="{{hen.kind}}">{{hen.name}}: {{hen.eggs}} eggs</li>
{{else}}
  <p>There are no hens.</p>
{{end}}
```

And this is the program:

```flowt
use network
use pages

thing Hen
    name: Text
    kind: Text
    eggs: Int

thing Farm
    title: Text
    hens: List of Hen

to respond to request: Request with farm: Farm returns Response
    page = page_from "pages/hens.html" with farm otherwise
        return plain_page of problem with 500
    return web_page of page

farm = Farm(title: "Our hens", hens: [Hen(name: "Bella", kind: "brown", eggs: 3)])
serve_sharing farm at "localhost:8080" by respond otherwise fail
```

The names in the file are the fields of the thing. The file is read each time, so a change
shows with the next visit, without starting the program again.

## What a file can have

| | |
|---|---|
| `{{hen.name}}` | a value. `{{price with 2 decimals}}` works as in Flowt |
| `{{for hen in hens}}` | a part for each item, up to `{{end}}`. For a map it is `{{for name, age in ages}}` |
| `{{if hen.is_sold}}` | a part that is only there sometimes. `{{if not hen.is_sold}}` and `{{if hen.kind is "brown"}}` work too |
| `{{else}}`, `{{else if ...}}` | what is there if not |
| `{{include "menu.html"}}` | another file, such as a menu that every page has |
| `{{json hens}}` | the value for a script, without quotes around it: `const hens = {{json hens}};` |

## Nobody can change your page

If a visitor calls a hen `<script>...</script>`, the page shows exactly those letters, and
nothing runs. You don't have to think of it: every value goes through that, and Flowt knows
whether it stands in a text, in an address or in a script. A name in a link, as in
`href="/hens?name={{name}}"`, can be "Salt & Pepper". Where that isn't enough, you get an
error that says what to write.

Only `{{html note}}` puts a value into the page as it is. That is for HTML that your program
made itself.
