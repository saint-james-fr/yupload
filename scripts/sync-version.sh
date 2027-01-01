#!/usr/bin/env bash
# Propagate root VERSION into package.json, Tauri config, Cargo manifest and lockfile.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
version_file="$root/VERSION"
[[ -f "$version_file" ]] || { echo "missing $version_file" >&2; exit 1; }
version="$(tr -d '[:space:]' <"$version_file")"

if [[ ! "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9]+)?$ ]]; then
  echo "VERSION must be X.Y.Z or X.Y.Z-N: the Windows installer only takes a numeric prerelease (got: $version)" >&2
  exit 1
fi

node --input-type=module -e "
import { readFileSync, writeFileSync } from 'node:fs';
const path = '$root/package.json';
const data = JSON.parse(readFileSync(path, 'utf8'));
data.version = '$version';
writeFileSync(path, JSON.stringify(data, null, 2) + '\n');
"

tauri_conf="$root/src-tauri/tauri.conf.json"
NEW_VERSION="$version" perl -i -pe 's/"version": "[^"]*"/"version": "$ENV{NEW_VERSION}"/' "$tauri_conf"

cargo_toml="$root/src-tauri/Cargo.toml"
NEW_VERSION="$version" perl -i -pe '
  if (/^\[package\]$/) { $in_package = 1; }
  elsif (/^\[/) { $in_package = 0; }
  if ($in_package && /^version = "[^"]*"/) { s/^version = "[^"]*"/version = "$ENV{NEW_VERSION}"/; }
' "$cargo_toml"

cargo_lock="$root/src-tauri/Cargo.lock"
NEW_VERSION="$version" perl -0777 -i -pe '
  s/(\[\[package\]\]\nname = "yupload"\nversion = ")[^"]*(")/$1$ENV{NEW_VERSION}$2/
' "$cargo_lock"

echo "synced $version from VERSION"
