#!/bin/sh
# Installs Flowt from the files in a folder, the way a new user would, and uses
# it. The release workflow does this before it publishes anything.
#
#     tools/try_release.sh files
set -eu
files=$(cd "$1" && pwd)
script=$(cd "$(dirname "$0")/.." && pwd)/install.sh
work=$(mktemp -d)
site=
game=
finish() {
    [ -z "$game" ] || kill "$game" 2> /dev/null || true
    [ -z "$site" ] || kill "$site" 2> /dev/null || true
    rm -rf "$work"
}
trap finish EXIT

if command -v sha256sum > /dev/null; then
    (cd "$files" && sha256sum ./*.tar.gz | sed 's| \./| |' > SHA256SUMS)
else
    (cd "$files" && shasum -a 256 ./*.tar.gz | sed 's| \./| |' > SHA256SUMS)
fi
python3 -m http.server 8765 --bind 127.0.0.1 --directory "$files" > /dev/null 2>&1 &
site=$!
sleep 2
kill -0 "$site" 2> /dev/null || { echo "Something else uses port 8765."; exit 1; }

export HOME="$work"
export FLOWT_DOWNLOAD=http://127.0.0.1:8765
sh "$script"
PATH="$HOME/.local/bin:$PATH"
cd "$HOME/.flowt"
flowt --version
flowt run examples/thermostat.flowt > "$work/shown"
diff "$work/shown" examples/thermostat.out
flowt build examples/chess/chess.flowt
./chess 127.0.0.1:8766 &
game=$!
sleep 2
curl -fsS http://127.0.0.1:8766/ | grep -q chess.js
curl -fsS -d 'moves=e2e4 e7e5 d1h5 b8c6 f1c4 g8f6&level=6' http://127.0.0.1:8766/move | grep -q h5f7
rm chess
flowt skills
grep -q "^name: flowt$" "$HOME/.claude/skills/flowt/SKILL.md"
cmp docs/guide.md "$HOME/.agents/skills/flowt/guide.md"
cmp docs/library.md "$HOME/.agents/skills/flowt/library.md"

# Again, over examples that someone changed.
echo "# My own line" >> examples/thermostat.flowt
sh "$script" > "$work/shown"
grep -q "examples-before-" "$work/shown"
grep -q "My own line" "$HOME"/.flowt/examples-before-*/thermostat.flowt
if grep -q "My own line" examples/thermostat.flowt "$HOME/.flowt/examples/thermostat.flowt" 2> /dev/null; then
    echo "The new examples have an old line."
    exit 1
fi

# A damaged file installs nothing.
for file in "$files"/*.tar.gz; do
    printf 'x' >> "$file"
done
if sh "$script" > "$work/shown" 2>&1; then
    echo "It installed a damaged file."
    exit 1
fi
grep -q "damaged" "$work/shown"
flowt --version
echo "Everything works."
