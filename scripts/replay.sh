#!/bin/sh
# Compares the product with the executable Lean model, counter by counter and
# word by word.
set -eu
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
SUBLIME_TRACE_DIR="$tmp" cargo test --locked --release --lib -q -- --ignored --exact testing::replay::export_traces > "$tmp/log" 2>&1 || { cat "$tmp/log"; exit 1; }
(cd lean && lake build replay > "$tmp/lake" 2>&1) || { cat "$tmp/lake"; exit 1; }
lean/.lake/build/bin/replay < "$tmp/trace" > "$tmp/lean"
cmp "$tmp/rust" "$tmp/lean"
echo "replay: $(grep -c '^[+-]' "$tmp/trace") updates, $(grep -c '^state' "$tmp/rust") full states," \
 "$(grep -c '^inline' "$tmp/rust") inline and $(grep -c '^tail' "$tmp/rust") tail chunks agree"
