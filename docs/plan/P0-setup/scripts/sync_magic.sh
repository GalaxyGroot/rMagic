#!/bin/sh
# SPDX-License-Identifier: MIT
# sync_magic.sh - make vendor/magic = ../magic-master + patches/*.patch (in order).
#
#   sh docs/plan/P0-setup/scripts/sync_magic.sh           sync and write vendor/magic.sha256
#   sh docs/plan/P0-setup/scripts/sync_magic.sh --check   verify vendor/magic is exactly that
#
# ../magic-master is only read, never changed. Magic's own CI (.github) and macOS Finder
# files are not copied. Fails if a patch does not apply cleanly.
set -eu
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../../../.." && pwd)
# ../magic-master is absent in a clone of rMagic alone (e.g. GitHub CI): then --check only
# verifies vendor/magic against its stored checksum
SRC=$(cd "$ROOT/../magic-master" 2>/dev/null && pwd || true)
VENDOR="$ROOT/vendor/magic"
SUM="$ROOT/vendor/magic.sha256"

# build <dest>: copy the source and apply the patches into <dest>
build() {
  rm -rf "$1"
  mkdir -p "$1"
  rsync -a --exclude '.git/' --exclude '/.github/' --exclude '.DS_Store' "$SRC/" "$1/"
  for p in "$ROOT"/patches/*.patch; do
    [ -e "$p" ] || continue
    patch -s -p1 -N -d "$1" < "$p" || { echo "!! $p does not apply" >&2; exit 1; }
  done
}

# tree_sum <dir>: one checksum over every file path and content. calma.html and ext.html
# are links in Magic (so not `-type f`), but plain copies once unpacked on Windows: skip them
tree_sum() {
  (cd "$1" && find . -type f ! -name '*.orig' \
     ! -path ./doc/html/calma.html ! -path ./doc/html/ext.html -print | LC_ALL=C sort | while IFS= read -r f; do
     printf '%s  %s\n' "$(shasum -a 256 "$f" | cut -d' ' -f1)" "$f"
   done) | shasum -a 256 | cut -d' ' -f1
}

if [ "${1:-}" = "--check" ]; then
  [ -d "$VENDOR" ] || { echo "!! vendor/magic missing: run sync_magic.sh" >&2; exit 1; }
  if [ -z "$SRC" ]; then
    have=$(tree_sum "$VENDOR")
    stored=$(cat "$SUM" 2>/dev/null || echo none)
    if [ "$have" = "$stored" ]; then
      echo "vendor/magic ok ($have; no ../magic-master: checked against vendor/magic.sha256)"
      exit 0
    fi
    echo "!! vendor/magic differs from vendor/magic.sha256 (have $have, stored $stored)" >&2
    exit 1
  fi
  TMP=$(mktemp -d)
  trap 'rm -rf "$TMP"' EXIT
  build "$TMP/magic"
  want=$(tree_sum "$TMP/magic")
  have=$(tree_sum "$VENDOR")
  stored=$(cat "$SUM" 2>/dev/null || echo none)
  if [ "$want" = "$have" ] && [ "$have" = "$stored" ]; then
    echo "vendor/magic ok ($have)"
  else
    echo "!! vendor/magic differs from ../magic-master + patches (want $want, have $have, stored $stored)" >&2
    echo "   run: sh docs/plan/P0-setup/scripts/sync_magic.sh" >&2
    exit 1
  fi
else
  [ -n "$SRC" ] || { echo "!! ../magic-master not found" >&2; exit 1; }
  build "$VENDOR"
  tree_sum "$VENDOR" > "$SUM"
  echo "vendor/magic synced: $(find "$VENDOR" -type f | wc -l | tr -d ' ') files, sha256 $(cat "$SUM")"
fi
