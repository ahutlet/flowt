#!/bin/sh
# Tries what is in editors/ in real editors: the extension in VS Code, the plugin in
# Neovim, and the grammar on every Flowt file here. For Linux on x86-64, with node,
# clang, curl and xvfb. The editors go into a folder that can be used again.
#
#     tools/try_editors.sh target/release/flowt target/editors
set -eu
flowt=$(realpath "$1")
mkdir -p "$2"
tools=$(realpath "$2")
root=$(cd "$(dirname "$0")/.." && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/bin"
ln -s "$flowt" "$work/bin/flowt"
PATH="$work/bin:$PATH"
tree_sitter="npx --yes tree-sitter-cli@0.26.9"

echo "The grammar"
cd "$root/editors/tree-sitter-flowt"
cp -r . "$work/grammar"
(cd "$work/grammar" && $tree_sitter generate > /dev/null)
cmp src/parser.c "$work/grammar/src/parser.c" || { echo "Run tree-sitter generate."; exit 1; }
# Those in tests/reject are wrong on purpose. So are those in tests/fix, which have the right
# program beside them.
find "$root" -name "*.flowt" -not -path "*/reject/*" -not -path "*/fix/*" \
    -not -path "*/target/*" > "$work/files"
mkdir -p "$work/fixed"
for file in "$root"/tests/fix/*.fixed; do
    copy="$work/fixed/$(basename "$file" .fixed).flowt"
    cp "$file" "$copy"
    echo "$copy" >> "$work/files"
done
$tree_sitter parse -q --paths "$work/files"
for query in ../zed/languages/flowt/*.scm ../helix/queries/flowt/*.scm; do
    $tree_sitter query "$query" "$root/examples/small_inn.flowt" > /dev/null
done

echo "Neovim"
if [ ! -x "$tools/nvim/bin/nvim" ]; then
    mkdir -p "$tools/nvim"
    curl -fsSL https://github.com/neovim/neovim/releases/download/v0.12.7/nvim-linux-x86_64.tar.gz |
        tar -xz -C "$tools/nvim" --strip-components=1
fi
XDG_CONFIG_HOME="$work/config" XDG_DATA_HOME="$work/data" XDG_STATE_HOME="$work/state" \
    XDG_CACHE_HOME="$work/cache" \
    "$tools/nvim/bin/nvim" --clean --headless -l "$root/editors/neovim/test/run.lua"
echo

echo "VS Code"
if [ ! -x "$tools/VSCode-linux-x64/code" ]; then
    curl -fsSL https://update.code.visualstudio.com/latest/linux-x64/stable | tar -xz -C "$tools"
fi
if ! FLOWT=$flowt xvfb-run -a "$tools/VSCode-linux-x64/code" --no-sandbox --disable-gpu \
    --user-data-dir="$work/code" --extensions-dir="$work/extensions" \
    --disable-workspace-trust --skip-welcome --skip-release-notes --disable-telemetry \
    --extensionDevelopmentPath="$root/editors/vscode" \
    --extensionTestsPath="$root/editors/vscode/test/run.js" > "$work/shown" 2>&1; then
    tail -40 "$work/shown"
    exit 1
fi
grep "Everything works" "$work/shown"
