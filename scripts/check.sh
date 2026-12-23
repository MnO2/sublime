#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
case "${1:-bootstrap}" in bootstrap|candidate) ;; *) exit 2;; esac
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
shasum -a 256 -c reference/SHA256SUMS
rustfmt --edition 2021 --check harness/*.rs harness/adapter.rs.in
rustc --edition 2021 -Dwarnings -O --test harness/model.rs -o "$tmp/test"
"$tmp/test"
./scripts/reference.sh
python3 scripts/audit.py
if [ "${1:-bootstrap}" = bootstrap ]; then
 echo "Bootstrap only. No implementation tested."
 exit 0
fi
for f in Cargo.toml Cargo.lock src/lib.rs tests/contract.rs; do
 test -s "$f" || { echo "M1 incomplete: missing $f" >&2; exit 2; }
done
cargo fmt --all --check
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo test --locked --all-features
cargo test --locked --release --test contract -- --exact candidate_contract > "$tmp/log" || { cat "$tmp/log"; exit 1; }
cat "$tmp/log"
grep -q '1 passed; 0 failed' "$tmp/log"
cargo test --locked --release --all-features
RUSTDOCFLAGS="-D warnings" cargo doc --locked --no-deps --all-features
# Separate workspaces that compile private modules of the crate, so a change
# there can break them. Linting the fuzz targets does not need nightly.
for part in bench fuzz; do
 cargo fmt --manifest-path "$part/Cargo.toml" --check
 cargo clippy --locked --manifest-path "$part/Cargo.toml" --all-targets -- -D warnings
done
cargo test --locked --manifest-path bench/Cargo.toml
./scripts/bench.sh candidate
