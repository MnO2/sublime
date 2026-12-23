#!/bin/sh
# Local checks before a release. Publishes nothing and needs no network.
set -eu
cd "$(dirname "$0")/.."
fail() { echo "release check: $1" >&2; exit 1; }
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

grep -q '^publish = false$' Cargo.toml || fail "publish must stay false"
! grep -q '^license' Cargo.toml || fail "a licence was set, update docs/06 and this check"
[ "$(cargo tree --locked --offline --edges all | wc -l | tr -d ' ')" = 1 ] || fail "the crate has dependencies"
[ ! -e build.rs ] && [ ! -e .gitmodules ] || fail "build script or submodule"
grep -q '^#!\[forbid(unsafe_code)\]$' src/lib.rs || fail "unsafe code is not forbidden"
! grep -rnE '\bunsafe\b|extern "C"|#\[link|include_bytes!' src | grep -v 'forbid(unsafe_code)' || fail "native code"
! grep -rniE 'n3slami|github\.com|gpl' src CRATE.md || fail "reference to outside code in the package"

# Development dependencies: every licence offers a permissive choice.
for part in fuzz bench; do
 cargo metadata --locked --offline --format-version 1 --manifest-path "$part/Cargo.toml" 2> /dev/null | python3 -c '
import json, re, sys
allowed = {"MIT", "Apache-2.0", "BSD-2-Clause", "Unlicense", "NCSA", "Unicode-3.0"}
for p in json.load(sys.stdin)["packages"]:
    if p["source"] is None: continue
    terms = [t.strip("() ") for t in re.split(r" AND ", p["license"] or "")]
    if not all(allowed & set(re.split(r" OR |/", t)) for t in terms) or "registry" not in p["source"]:
        sys.exit("review {name} {version}: {license} from {source}".format(**p))
' || fail "development dependency"
done

# In a git checkout Cargo adds .cargo_vcs_info.json, which names the commit.
cargo package --locked --offline --allow-dirty --list 2> /dev/null > "$tmp/list"
! grep -vE '^(src/.*\.rs|CRATE\.md|Cargo\.lock|Cargo\.toml(\.orig)?|\.cargo_vcs_info\.json)$' "$tmp/list" || fail "unexpected file in the package"
cargo package --locked --offline --allow-dirty --target-dir "$tmp/target" > "$tmp/log" 2>&1 || { cat "$tmp/log"; fail "package"; }
tar -xzf "$tmp"/target/package/*.crate -C "$tmp"
(cd "$tmp"/sublime-sketch-* && cargo test --offline --release > "$tmp/log" 2>&1) || { cat "$tmp/log"; fail "tests of the packaged copy"; }
grep '^test result' "$tmp/log"
echo "release check: $(wc -l < "$tmp/list" | tr -d ' ') files, $(du -k "$tmp"/target/package/*.crate | cut -f1) KiB"
echo "still open: licence, repository and documentation links, decision to publish"
