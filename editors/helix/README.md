# Flowt for Helix

Colours, mistakes while you type, fixes, explanations and formatting. It needs Flowt
0.3.1 or newer.

## Install it

```sh
git clone https://github.com/ahutlet/flowt
cd flowt
mkdir -p ~/.config/helix/runtime/queries
cp -n editors/helix/languages.toml ~/.config/helix/
cp -r editors/helix/queries/flowt ~/.config/helix/runtime/queries/
hx --grammar fetch
hx --grammar build
```

If you have a `languages.toml` already, `cp -n` leaves it alone. Then add what is in ours to
it by hand, with the line `use-grammars` at the top.

`hx --health flowt` shows whether everything is there. Space and then `k` explains the word
under the cursor, and Space and then `a` shows the fixes.
