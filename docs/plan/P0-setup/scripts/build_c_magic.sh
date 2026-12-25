#!/bin/sh
# SPDX-License-Identifier: MIT
# build_c_magic.sh - build the C Magic reference natively from vendor/magic.
#
#   sh docs/plan/P0-setup/scripts/build_c_magic.sh notcl    no Tcl, no X (P1 reference)
#   sh docs/plan/P0-setup/scripts/build_c_magic.sh tcl      Tcl 9 ($TCL_PREFIX, default Homebrew tcl-tk@9), no Tk, no X (P2+)
#
# Output: target/cmagic/<variant>/install/usr/local/{bin/magic,lib/magic/sys,...}
# Logs:   target/cmagic/<variant>/{configure,make,install}.log
# The install's lib/magic/sys holds the generated tech files (scmos.tech, ...), display
# styles and fonts; P2's make_runtime.sh copies them from here.
set -eu
VARIANT=${1:-notcl}
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../../../.." && pwd)
OUT="$ROOT/target/cmagic/$VARIANT"
[ -d "$ROOT/vendor/magic" ] || { echo "!! run sync_magic.sh first" >&2; exit 1; }

case "$VARIANT" in
  notcl) OPTS="--without-tcl --without-tk" ;;
  tcl)
    TCL=${TCL_PREFIX:-/opt/homebrew/opt/tcl-tk@9}
    [ -f "$TCL/lib/tclConfig.sh" ] || { echo "!! no tclConfig.sh in $TCL/lib (brew install tcl-tk@9)" >&2; exit 1; }
    OPTS="--with-tcl=$TCL/lib --without-tk" ;;
  *) echo "usage: build_c_magic.sh notcl|tcl" >&2; exit 2 ;;
esac

rm -rf "$OUT"
mkdir -p "$OUT"
rsync -a "$ROOT/vendor/magic/" "$OUT/src/"
# a commit made on Windows loses the executable bits (configure, scripts/*)
chmod -R +x "$OUT/src"
cd "$OUT/src"
echo "== configure ($VARIANT)"
# shellcheck disable=SC2086
./configure $OPTS --without-x --without-cairo --without-opengl --disable-readline \
  > "$OUT/configure.log" 2>&1 || { tail -20 "$OUT/configure.log"; exit 1; }
echo "== make (log: $OUT/make.log)"
make -j"$(sysctl -n hw.ncpu 2>/dev/null || nproc)" > "$OUT/make.log" 2>&1 || true
[ -x magic/magic ] || [ -f tcltk/tclmagic.dylib ] || [ -f magic/tclmagic.dylib ] || \
  [ -f tcltk/tclmagic.so ] || [ -f magic/tclmagic.so ] || {
  grep -m10 "error:" "$OUT/make.log"; exit 1; }
echo "== install"
make install DESTDIR="$OUT/install" > "$OUT/install.log" 2>&1 || { tail -20 "$OUT/install.log"; exit 1; }
echo "C Magic ($VARIANT) installed in $OUT/install/usr/local"
