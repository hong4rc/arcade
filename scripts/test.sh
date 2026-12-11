#!/usr/bin/env bash
# Runs the whole test suite: every test through cargo-nextest, then the doc tests
# (nextest does not run those). Exits non-zero when anything fails.
# Extra arguments go to nextest, for example: scripts/test.sh -E 'test(notice)'
# Each test runs in a process of its own, which the tests that measure the processor time of
# their process rely on: run under plain `cargo test`, the other tests' work is counted too.
# ARCADE_TOOLS_DIR moves the nextest download, as for scripts/fetch-nextest.sh.
set -euo pipefail
cd "$(dirname "$0")/.."

nextest="${ARCADE_TOOLS_DIR:-.tools}/nextest/cargo-nextest"
[ -x "$nextest" ] || ./scripts/fetch-nextest.sh

"$nextest" nextest run --workspace --no-fail-fast "$@"
cargo test --doc --workspace
