#!/usr/bin/env bash
# Sets the version of every KeySwitch crate: the workspace version in Cargo.toml and the entries of the ks-* packages in
# Cargo.lock, so a `--locked` build still accepts the lock file. CI runs it before each build of a release.
#
# Usage: packaging/set-version.sh 1.0.42
set -euo pipefail

version="${1:-}"
if [[ ! "$version" =~ ^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$ ]]; then
    printf 'Usage: %s MAJOR.MINOR.PATCH (got "%s")\n' "$0" "$version" >&2
    exit 2
fi

project_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
manifest="$project_dir/Cargo.toml"
lock="$project_dir/Cargo.lock"

# The first `version = ` line of Cargo.toml is the one of [workspace.package].
perl -0pi -e 's/^version = "[^"]*"/version = "'"$version"'"/m' "$manifest"
perl -0pi -e 's/(name = "ks-[^"]+"\r?\nversion = ")[^"]*"/${1}'"$version"'"/g' "$lock"

current="$(sed -nE 's/^version = "([^"]+)"/\1/p' "$manifest" | head -n 1)"
if [[ "$current" != "$version" ]]; then
    printf 'Cargo.toml still says %s\n' "$current" >&2
    exit 1
fi
printf 'KeySwitch UA version: %s\n' "$version"
