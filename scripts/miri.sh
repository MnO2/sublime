#!/bin/sh
# Core tests under Miri: overflow, layout assumptions and undefined behaviour
# in std usage. Arguments are targets; s390x-unknown-linux-gnu is big-endian,
# i686-unknown-linux-gnu has a 32-bit usize. Needs nightly with `miri` and
# `rust-src`. Loops take larger steps under Miri, see `testing::stride`. Tests
# that would still take minutes say so themselves, with `cfg_attr(miri, ignore)`.
set -eu
cd "$(dirname "$0")/.."
export MIRIFLAGS="${MIRIFLAGS:--Zmiri-disable-isolation}"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-target/miri}"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
[ $# -gt 0 ] || set -- "$(rustc +nightly -vV | sed -n 's/^host: //p')"
for target; do
 cargo +nightly miri setup --target "$target" > "$tmp/setup" 2>&1 || { cat "$tmp/setup"; exit 1; }
 for ignored in "" --ignored; do
  cargo +nightly miri test --locked --target "$target" --lib -- --list $ignored > "$tmp/list$ignored" 2> "$tmp/log" || { cat "$tmp/log"; exit 1; }
 done
 sed -n 's/: test$//p' "$tmp/list--ignored" > "$tmp/skipped"
 sed -n 's/: test$//p' "$tmp/list" | grep -vxF -f "$tmp/skipped" > "$tmp/tests"
 # shellcheck disable=SC2016
 xargs -P "${JOBS:-6}" -n 1 sh -c '
  cargo +nightly miri test --locked --target "$0" --lib -- --exact "$2" > "$1/$2" 2>&1 || { cat "$1/$2"; exit 1; }
 ' "$target" "$tmp" < "$tmp/tests"
 echo "$target: $(cat "$tmp"/*::* | grep -c '^test .* ok$') of $(wc -l < "$tmp/tests" | tr -d ' ') tests passed under Miri, $(wc -l < "$tmp/skipped" | tr -d ' ') skipped by their own mark"
 rm -f "$tmp"/*::*
done
