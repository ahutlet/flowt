#!/bin/sh
# Puts a built Flowt and its examples in one file for a release:
#
#     tools/package.sh target/release/flowt linux-x86-64 out
set -eu
program=$1
name=$2
out=$3

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$out" "$work/flowt/bin" "$work/flowt/docs"
cp "$program" "$work/flowt/bin/flowt"
chmod 755 "$work/flowt/bin/flowt"
cp LICENSE "$work/flowt/LICENSE"
cp docs/start.md docs/guide.md docs/library.md docs/reading_test.md SPEC.md "$work/flowt/docs/"
# Only what is in the repository, and not what was built beside it.
git ls-files examples | while read -r file; do
    mkdir -p "$work/flowt/$(dirname "$file")"
    cp "$file" "$work/flowt/$file"
done
tar -czf "$out/flowt-$name.tar.gz" -C "$work" flowt
ls -l "$out/flowt-$name.tar.gz"
