#!/usr/bin/env bash
# DELETE BEFORE THE MERGE (#716). Writes vendor/syntect/notepad-extra.patch from the files in vendor/syntect.
#   bash delete-before-merge-716/make-patch.sh
# Then `bash scripts/vendored-crates.sh check` has to pass.
set -euo pipefail
cd "$(dirname "$0")/.."
copy=$PWD/vendor/syntect
new=$(mktemp -d); trap 'rm -rf "$new"' EXIT
curl -fsSL https://static.crates.io/crates/syntect/syntect-5.3.0.crate | tar -xz -C "$new"
mkdir "$new/a"; cp -r "$copy" "$new/b"
rm "$new/b/VENDORED.md" "$new/b/notepad-extra.patch" "$new/b/upstream.toml"
for file in "$new"/b/*; do cp -r "$new/syntect-5.3.0/$(basename "$file")" "$new/a/"; done
cd "$new"
git diff --no-index --no-prefix a b > "$copy/notepad-extra.patch" || true
wc -l "$copy/notepad-extra.patch"
