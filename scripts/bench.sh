#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
rustc --edition 2021 -O harness/bench.rs -o "$tmp/dense"
"$tmp/dense" > "$tmp/base"
cat "$tmp/base"
case "${1:-base}" in
 base) exit 0;;
 candidate) ;;
 *) exit 2;;
esac
cargo build --locked --release --lib --target-dir "$tmp/build"
rustc --edition 2021 -O --cfg candidate harness/bench.rs --extern sublime="$tmp/build/release/libsublime.rlib" -L "dependency=$tmp/build/release/deps" -o "$tmp/new"
"$tmp/new" > "$tmp/actual"
cat "$tmp/actual"
cut -d, -f1-6,9 "$tmp/base" > "$tmp/left"
cut -d, -f1-6,9 "$tmp/actual" > "$tmp/right"
diff -u "$tmp/left" "$tmp/right"
