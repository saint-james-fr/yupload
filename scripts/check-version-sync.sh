#!/usr/bin/env bash
# Fail when VERSION disagrees with derived manifests (run after editing VERSION: yarn sync:version).
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
version_file="$root/VERSION"
[[ -f "$version_file" ]] || { echo "missing $version_file" >&2; exit 1; }
want="$(tr -d '[:space:]' <"$version_file")"

if [[ ! "$want" =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9]+)?$ ]]; then
  echo "VERSION must be X.Y.Z or X.Y.Z-N: the Windows installer only takes a numeric prerelease (got: $want)" >&2
  exit 1
fi

read_json_version() {
  node --input-type=module -e "
import { readFileSync } from 'node:fs';
const data = JSON.parse(readFileSync(process.argv[1], 'utf8'));
console.log(data.version ?? '');
" "$1"
}

package_ver="$(read_json_version "$root/package.json")"
tauri_ver="$(read_json_version "$root/src-tauri/tauri.conf.json")"
cargo_ver="$(
  awk '
    /^\[package\]$/ { in_package = 1; next }
    /^\[/ { if (in_package) exit }
    in_package && /^version = "/ {
      gsub(/^version = "|"$/, "", $0)
      print
      exit
    }
  ' "$root/src-tauri/Cargo.toml"
)"
lock_ver="$(
  awk '
    /^\[\[package\]\]$/ { name = ""; version = ""; next }
    /^name = "/ { gsub(/^name = "|"$/, "", $0); name = $0 }
    /^version = "/ {
      gsub(/^version = "|"$/, "", $0)
      version = $0
      if (name == "yupload") { print version; exit }
    }
  ' "$root/src-tauri/Cargo.lock"
)"

fail=0
mismatch() {
  echo "version drift: $1 is $2, VERSION is $want (run yarn sync:version)" >&2
  fail=1
}

[[ -n "$package_ver" ]] || mismatch "package.json" "(missing)"
[[ "$package_ver" == "$want" ]] || mismatch "package.json" "$package_ver"
[[ -n "$tauri_ver" ]] || mismatch "src-tauri/tauri.conf.json" "(missing)"
[[ "$tauri_ver" == "$want" ]] || mismatch "src-tauri/tauri.conf.json" "$tauri_ver"
[[ -n "$cargo_ver" ]] || mismatch "src-tauri/Cargo.toml [package]" "(missing)"
[[ "$cargo_ver" == "$want" ]] || mismatch "src-tauri/Cargo.toml [package]" "$cargo_ver"
[[ -n "$lock_ver" ]] || mismatch "src-tauri/Cargo.lock (yupload)" "(missing)"
[[ "$lock_ver" == "$want" ]] || mismatch "src-tauri/Cargo.lock (yupload)" "$lock_ver"

exit "$fail"
