#!/bin/sh
# Puts Flowt for one kind of computer in a file for a release: the compiler, the library
# and the runtime that it needs beside it, the skills for agents, and the examples.
# build/flowt has to be there, and to run on this computer:
#
#     ./build.sh
#     tools/package.sh linux-x86-64 out
set -eu
name=$1
mkdir -p "$2"
out=$(cd "$2" && pwd)
cd "$(dirname "$0")/.."

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/flowt/bin" "$work/flowt/docs"

# The text for clang is the same for every computer.
build/flowt llvm compiler/flowt.flowt "$work/flowt.ll" "$work/flowt.c" "$work/part.ll"
libraries="-lm"
case $name in
    # Without anything from the system, so that it runs on any Linux.
    linux-*) target="-static -s" ;;
    macos-x86-64) target="-target x86_64-apple-macos12 -Wl,-S,-x" ;;
    macos-arm64) target="-target arm64-apple-macos12 -Wl,-S,-x" ;;
    *) echo "There is no release for $name." >&2; exit 1 ;;
esac
# shellcheck disable=SC2086
clang -O3 -Wno-override-module -pthread $target "$work/flowt.ll" "$work/flowt.c" "$work/part.ll" -o "$work/flowt/bin/flowt" $libraries

# Only what is in the repository, and not what was built beside it.
git ls-files examples library runtime skills | while read -r file; do
    mkdir -p "$work/flowt/$(dirname "$file")"
    cp "$file" "$work/flowt/$file"
done
cp LICENSE "$work/flowt/LICENSE"
cp docs/start.md docs/guide.md docs/library.md docs/reading_test.md SPEC.md "$work/flowt/docs/"
tar -czf "$out/flowt-$name.tar.gz" -C "$work" flowt
ls -l "$out/flowt-$name.tar.gz"
