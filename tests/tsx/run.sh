#!/bin/sh
set -eu
root=$(CDPATH= cd -- "$(dirname "$0")/../.." && pwd)
app=$(mktemp -d "${TMPDIR:-/tmp}/nsh-sqlite.XXXXXXXX")
app=$(CDPATH= cd -- "$app" && pwd)
trap 'rm -rf "$app"' EXIT
cd "$app"
nsh init --template ts --name SQLiteTest .
cp "$root"/tests/tsx/*.tsx .
nsh add --path "$root"
nsh check
nsh test App.test.tsx
