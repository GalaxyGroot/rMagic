#!/bin/bash
# SPDX-License-Identifier: MIT
# package.sh - build rMagic's release package for this system (P9-3), self-contained:
# rmagic plus Tcl 9 (library + script folder) and Magic's runtime files. Nothing else
# needs to be installed on the user's machine.
#
#   bash scripts/package.sh <version>        (e.g. 0.1.0)
#
# Needs Tcl 9 at $TCL_PREFIX (macOS default: Homebrew tcl-tk@9). Output in dist/:
#   macOS:   rMagic-v<v>-macos-arm64.zip     rMagic.app (Tcl and libtommath in Frameworks)
#   Linux:   rMagic-v<v>-linux-x86_64.tar.gz  {bin,lib,share/rmagic}
#   Windows: rMagic-v<v>-windows-x86_64.zip   {rmagic.exe (command line),
#            rmagic-gui.exe (window), DLLs, lib\magic, lib\tcl9.0}
# Each unpacks into a folder with the same name as the archive, with README.md and the licences.
#            (MSYS2/MinGW shell)
# Each package is unpacked into a scratch folder and run once (batch mode, a Magic command
# and a scmos cell) without the build machine's Tcl, so a missing piece fails here.
set -euo pipefail
VER=${1:?usage: package.sh <version>}
# the window, the console and --version show the version in Cargo.toml
have=$(sed -n 's/^version = "\([^"]*\)".*/\1/p' "$(dirname "$0")/../Cargo.toml" | head -n 1)
[ "$VER" = "$have" ] || {
  echo "!! version $VER does not match version $have in Cargo.toml" >&2
  exit 1
}
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/.." && pwd)
cd "$ROOT"
mkdir -p dist target
case "$(uname -s)" in
  Darwin) OS=macos; NAME=rMagic-v$VER-macos-arm64 ;;
  Linux) OS=linux; NAME=rMagic-v$VER-linux-x86_64 ;;
  MINGW*|MSYS*) OS=windows; NAME=rMagic-v$VER-windows-x86_64 ;;
  *) echo "!! unknown system $(uname -s)" >&2; exit 1 ;;
esac
TCL=${TCL_PREFIX:-/opt/homebrew/opt/tcl-tk@9}
[ -f "$TCL/lib/tcl9.0/init.tcl" ] || { echo "!! no Tcl 9 script library in $TCL/lib/tcl9.0" >&2; exit 1; }
# room in the Mach-O headers for install_name_tool's longer library paths (below)
[ "$OS" = macos ] && export RUSTFLAGS="${RUSTFLAGS:-} -C link-arg=-Wl,-headerpad_max_install_names"
cargo build --release -p rmagic 2>&1 | tee target/package-build.log
if grep -q "no icon in the .exe" target/package-build.log; then
  echo "!! the icon was not put into the .exe files (crates/rmagic/build.rs)" >&2; exit 1
fi
# docs_into <folder>: README and licences (rMagic's, Magic's, Tcl's)
docs_into() {
  cp README.md LICENSE LICENSE-magic "$1/"
  # what README.md shows and links to
  cp -R assets "$1/"
  cp "$TCL/lib/tcl9.0/license.terms" "$1/LICENSE-tcl"
}

SMOKE=$(mktemp -d)
cat > "$SMOKE/smoke.tcl" <<'EOF'
load rmg_smoke -silent
box 0 0 10 10
paint metal1
save rmg_smoke
gds write rmg_smoke
puts "rmg-smoke [tech name] [llength [cellname list allcells]]"
quit -noprompt
EOF
# smoke <rmagic>: batch run in a clean folder, without the build machine's Tcl variables
smoke() {
  local out
  # twice: the second run opens the saved cell and replaces its files
  for _ in 1 2; do
    out=$(cd "$SMOKE" && env -u TCL_LIBRARY -u TCL_PREFIX -u CAD_ROOT "$1" -dnull -noconsole -T scmos smoke.tcl < /dev/null 2>&1) || true
    echo "$out" | tail -5
    echo "$out" | grep -q "rmg-smoke scmos" || { echo "!! smoke test failed: $1" >&2; exit 1; }
    if echo "$out" | grep -q "I/O error"; then echo "!! smoke test: saving failed" >&2; exit 1; fi
  done
  [ -s "$SMOKE/rmg_smoke.mag" ] && [ -s "$SMOKE/rmg_smoke.gds" ] || { echo "!! smoke test: no output files" >&2; exit 1; }
}

case "$OS" in
macos)
  sh "$HERE/make_app.sh"
  APP=target/rMagic.app
  FW="$APP/Contents/Frameworks"
  mkdir -p "$FW"
  cp -R "$TCL/lib/tcl9.0" "$APP/Contents/Resources/tcl9.0"
  # copy every non-system library rmagic needs into Frameworks and point the binaries at
  # the copies (@executable_path for rmagic, @loader_path between the libraries)
  bundle() {
    local bin=$1 ref=$2
    otool -L "$bin" | tail -n +2 | awk '{print $1}' | while read -r dep; do
      case "$dep" in /usr/lib/*|/System/*|@*) continue ;; esac
      local name
      name=$(basename "$dep")
      if [ ! -f "$FW/$name" ]; then
        cp -L "$dep" "$FW/$name"
        chmod u+w "$FW/$name"
        install_name_tool -id "@rpath/$name" "$FW/$name"
        bundle "$FW/$name" "@loader_path"
      fi
      install_name_tool -change "$dep" "$ref/$name" "$bin"
    done
  }
  bundle "$APP/Contents/MacOS/rmagic" "@executable_path/../Frameworks"
  # changed binaries must be signed again (ad hoc) or macOS refuses to run them on arm64
  for f in "$FW"/*.dylib "$APP/Contents/MacOS/rmagic"; do codesign --force --sign - "$f"; done
  codesign --force --sign - "$APP"
  if otool -L "$APP/Contents/MacOS/rmagic" "$FW"/*.dylib | grep -q -e /opt/homebrew -e "$TCL"; then
    echo "!! the app still refers to the build machine's libraries" >&2; otool -L "$APP/Contents/MacOS/rmagic" "$FW"/*.dylib >&2; exit 1
  fi
  smoke "$ROOT/$APP/Contents/MacOS/rmagic"
  PKG="dist/$NAME.zip"
  rm -f "$PKG"
  P=target/pkg/$NAME
  rm -rf target/pkg
  mkdir -p "$P"
  ditto "$APP" "$P/rMagic.app"
  docs_into "$P"
  ditto -c -k --keepParent "$P" "$PKG"
  ;;
linux)
  P=target/pkg/$NAME
  rm -rf target/pkg
  mkdir -p "$P/bin" "$P/lib" "$P/share/rmagic"
  cp target/release/rmagic "$P/bin/"
  cp -L "$TCL"/lib/libtcl9.0.so "$P/lib/"
  cp -R "$TCL/lib/tcl9.0" "$P/lib/tcl9.0"
  cp -R runtime/magic "$P/share/rmagic/magic"
  # find the bundled Tcl next to the binary, not the build machine's
  patchelf --set-rpath '$ORIGIN/../lib' "$P/bin/rmagic"
  if ldd "$P/bin/rmagic" | grep -q "not found"; then ldd "$P/bin/rmagic" >&2; exit 1; fi
  docs_into "$P"
  smoke "$ROOT/$P/bin/rmagic"
  PKG="dist/$NAME.tar.gz"
  tar czf "$PKG" -C target/pkg "$NAME"
  ;;
windows)
  P=target/pkg/$NAME
  rm -rf target/pkg
  mkdir -p "$P/lib"
  cp target/release/rmagic.exe target/release/rmagic-gui.exe crates/rmagic/rmagic.ico "$P/"
  docs_into "$P"
  cp -R "$TCL/lib/tcl9.0" "$P/lib/tcl9.0"
  cp -R runtime/magic "$P/lib/magic"
  # every DLL rmagic.exe loads that is not part of Windows: Tcl, zlib, MinGW's runtime
  copy_dlls() {
    ldd "$1" | awk '/=>/ {print $3}' | while read -r dll; do
      case "$dll" in /c/[Ww][Ii][Nn][Dd][Oo][Ww][Ss]/*) continue ;; esac
      local name
      name=$(basename "$dll")
      if [ ! -f "$P/$name" ]; then cp "$dll" "$P/"; copy_dlls "$P/$name"; fi
    done
  }
  # (TCL_PREFIX is a Windows path, D:/tcl9, for build.rs; PATH needs the MSYS form)
  PATH="$(cygpath -u "$TCL")/bin:$PATH" copy_dlls "$P/rmagic.exe"
  ls "$P"
  # run with only Windows' own folders on PATH: the DLLs must come from the package
  PATH="/usr/bin:/c/Windows/System32:/c/Windows" smoke "$ROOT/$P/rmagic.exe"
  PATH="/usr/bin:/c/Windows/System32:/c/Windows" "$P/rmagic-gui.exe" --version
  PKG="dist/$NAME.zip"
  rm -f "$PKG"
  (cd target/pkg && zip -qr "../../$PKG" "$NAME")
  ;;
esac
rm -rf "$SMOKE"
echo "package: $PKG ($(du -h "$PKG" | cut -f1))"
