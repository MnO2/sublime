#!/bin/sh
# 100 seeds of 100,000 mixed operations against exact counts and the dense
# model. Failing traces are shrunk and saved to tests/regressions.
set -eu
cd "$(dirname "$0")/.."
cargo test --locked --release --lib -- --ignored --exact testing::soak::full_soak --nocapture
