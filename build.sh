#!/bin/sh
# Builds Flowt. All it needs is clang.
#
# The compiler is written in Flowt, so something has to build the first one. That is
# compiler/starter.tar.gz: an earlier compiler, already translated for clang, with the
# library and the runtime that it was made for. It builds the compiler here, and what comes
# out builds it once more, with the library here. That one goes to build/flowt.
#
#     ./build.sh              builds with the compiler in build/ if there is one
#     ./build.sh --starter    begins with the starter
#     ./build.sh --renew      also makes a new starter, once the compiler here uses
#                             something that the old starter doesn't know
set -eu
cd "$(dirname "$0")"
root=$(pwd)
main=$root/compiler/flowt.flowt
export FLOWT_LIBRARY="$root/library"
mkdir -p build/starter build/first build/second

start() {
    echo "Building the starter."
    rm -rf build/starter/library build/starter/runtime
    tar -xzf compiler/starter.tar.gz -C build/starter
    libraries=
    [ "$(uname -s)" = Darwin ] || libraries="-ldl -lm"
    # shellcheck disable=SC2086
    clang -O1 -Wno-override-module -pthread build/starter/*.ll build/starter/flowt.c -o build/starter/flowt $libraries
    with=$root/build/starter/flowt
    its_library=$root/build/starter/library
}

# Builds the compiler with another one, in a folder, and with a library.
build() {
    (cd "$2" && FLOWT_LIBRARY=$3 "$1" build "$main")
}

if [ "${1:-}" = --starter ] || [ ! -x build/flowt ]; then
    start
else
    with=$root/build/flowt
    its_library=$root/library
fi
echo "Building the compiler."
if ! build "$with" build/first "$its_library"; then
    [ "$with" = "$root/build/flowt" ] || exit 1
    # The one in build/ may be too old, or broken.
    start
    build "$with" build/first "$its_library"
fi
echo "Building it with itself."
build "$root/build/first/flowt" build/second "$root/library"

# Both came from the same source, so they have to agree on it.
build/first/flowt llvm "$main" build/first/flowt.ll
build/second/flowt llvm "$main" build/second/flowt.ll build/second/flowt.c build/second/part.ll
if ! cmp -s build/first/flowt.ll build/second/flowt.ll; then
    echo "The compiler that was built with itself writes something else, so it isn't right." >&2
    exit 1
fi
mv build/second/flowt build/flowt
if [ "${1:-}" = --renew ]; then
    # What is beside the library but isn't ours is large, and the compiler needs none of it.
    rm -rf build/second/library build/second/runtime
    cp -r library build/second/library
    mkdir build/second/runtime
    cp runtime/*.c build/second/runtime/
    tar -czf compiler/starter.tar.gz -C build/second flowt.ll flowt.c part.ll library runtime
    ls -l compiler/starter.tar.gz
fi
echo "build/flowt is ready."
