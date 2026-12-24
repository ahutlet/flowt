#!/bin/sh
# Runs the tests with the compiler in build/. The programs are in tests/, and what runs
# them is a tool in Rust, in tests/harness/.
#
#     ./test.sh                        everything
#     ./test.sh --test programs        only the .flowt programs in tests/
#     FLOWT_TEST=for_ ./test.sh --test programs    only those with "for_" in their path
#     FLOWT_COMPILER=path/to/flowt ./test.sh       with another compiler
set -eu
cd "$(dirname "$0")/tests/harness"
exec cargo test --release "$@"
