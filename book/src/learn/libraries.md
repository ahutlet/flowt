# Libraries from other people

Somebody may have written a part of your program already. `flowt add` puts it beside your
program:

```sh
flowt add github.com/someone/charts
```

It says first what that is, and asks:

```
charts 1.2.0, from github.com/someone/charts
  Its author says: Draws charts as pictures for web pages.
  800 lines of Flowt, no C, nothing unsafe
  It uses files. It doesn't use the network, email, databases or other programs.

Add this to the program? (yes or no)
```

After a "yes", the program can use it:

```flowt
use charts
```

The first line after the name is what the author says. The rest comes from the code itself.
If a library that draws charts wants the network, or has code in C, that is worth a question.
C can do anything, and Flowt can't check it.

## What happens

- The library is copied into the folder `libraries` beside your program. It belongs to your
  program now, which works without the network, and also if the library is gone one day.
- If the library needs others, those come with it, and you see them before you agree.
- Nothing from a library runs while it is added.
- `libraries/list.txt` says which versions you have and where they are from. Keep it, and the
  whole folder, with your program.

## Later

| Command | Does |
|---|---|
| `flowt update charts` | goes to the newest version, and says first what is different |
| `flowt remove charts` | takes it out again |
| `flowt add` | looks whether every library is still as it was added |
| `flowt add github.com/someone/charts 1.2.0` | adds exactly this version |

A version has three numbers. If the first one changes, the library works differently, and your
program may need changes too. If only the others change, everything should go on as before.

A program has one version of each library. If two of them need versions that don't fit
together, Flowt says which ones, and adds nothing.

## Make one yourself

A library is a folder in git, on GitHub or any other site with `https://`:

- **`charts.flowt`**, with the name of the folder. What others can use starts with `public`.
  It can use more files beside it.
- **`README.md`**. Its first plain line is what people see before they agree.
- **`LICENSE`**, which says what others may do with it.
- **Tests**, so that you notice when a change breaks something. `flowt test` does them.

The name can have letters, digits and `_`, because `use` has to work with it. Then give it a
version and send that to the site:

```sh
git tag v1.0.0
git push origin v1.0.0
```

That is all. There is no account to make, and nobody to ask. If your library needs another
one, use `flowt add` in its folder, and keep the folder `libraries` in git.

Never move a version to other files. Flowt notices, and refuses it. Make a new one instead.
