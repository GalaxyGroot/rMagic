#!/bin/sh
# SPDX-License-Identifier: MIT
# build_tcl.sh - build Tcl 9 from source into a prefix (CI runners: macOS, Linux; Windows
# under MSYS2/MinGW). rMagic then finds it with TCL_PREFIX=<prefix>.
#
#   sh docs/plan/P7-platforms/scripts/build_tcl.sh <prefix> [version]    (default 9.0.2)
#
# Downloads tcl<version>-src.tar.gz from Tcl's GitHub mirror (tag core-9-0-2), falling
# back to SourceForge. Unix: unix/configure; Windows (MSYS2): win/configure.
set -eu
PREFIX=${1:?usage: build_tcl.sh <prefix> [version]}
VER=${2:-9.0.2}
TAG=core-$(echo "$VER" | tr . -)
WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT
cd "$WORK"
curl -fsSL -o tcl.tar.gz "https://github.com/tcltk/tcl/archive/refs/tags/$TAG.tar.gz" ||
  curl -fsSL -o tcl.tar.gz "https://prdownloads.sourceforge.net/tcl/tcl$VER-src.tar.gz"
tar xzf tcl.tar.gz
SRC=$(find . -maxdepth 1 -type d -name 'tcl*' | head -1)
case "$(uname -s)" in
  MINGW*|MSYS*) DIR=win ;;
  *) DIR=unix ;;
esac
# --disable-zipfs: keep the script library as files (lib/tcl9.0/init.tcl), which
# package.sh copies into the release package
cd "$SRC/$DIR"
./configure --prefix="$PREFIX" --enable-64bit --disable-zipfs > configure.log 2>&1 || { tail -30 configure.log; exit 1; }
make -j"$(nproc 2>/dev/null || sysctl -n hw.ncpu)" > make.log 2>&1 || { tail -30 make.log; exit 1; }
make install > install.log 2>&1 || { tail -30 install.log; exit 1; }
cp ../license.terms "$PREFIX/lib/tcl9.0/"   # package.sh ships it
echo "Tcl $VER installed in $PREFIX:"
ls "$PREFIX/lib" "$PREFIX/include" | head -20
