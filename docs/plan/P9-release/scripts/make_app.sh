#!/bin/sh
# SPDX-License-Identifier: MIT
# make_app.sh - build target/rMagic.app (macOS), with rMagic's icon.
#
#   sh docs/plan/P9-release/scripts/make_app.sh
#
# Builds rmagic (release), writes the icon set with `rmagic --write-iconset` and turns it
# into AppIcon.icns with macOS's iconutil, and assembles:
#   rMagic.app/Contents/{Info.plist, MacOS/rmagic, Resources/AppIcon.icns, Resources/runtime}
# (rmg_core::find_cad_root finds Resources/runtime). Started from Finder, rmagic opens in
# the home folder with `-T scmos`.
# Not yet self-contained: Tcl is Homebrew's tcl-tk@9 (decision U3a); bundling Tcl and
# signing/notarising are P9 tasks.
set -eu
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../../../.." && pwd)
cd "$ROOT"
export PATH=/opt/homebrew/opt/rustup/bin:$PATH
cargo build --release -q -p rmagic
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
APP=target/rMagic.app
rm -rf "$APP" target/app
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources" target/app
target/release/rmagic --write-iconset target/app/rMagic.iconset
iconutil -c icns target/app/rMagic.iconset -o "$APP/Contents/Resources/AppIcon.icns"
cp target/release/rmagic "$APP/Contents/MacOS/rmagic"
cp -R runtime "$APP/Contents/Resources/runtime"
cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>rMagic</string>
  <key>CFBundleDisplayName</key><string>rMagic</string>
  <key>CFBundleIdentifier</key><string>org.rmagic.rmagic</string>
  <key>CFBundleExecutable</key><string>rmagic</string>
  <key>CFBundleIconFile</key><string>AppIcon</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$VERSION</string>
  <key>CFBundleVersion</key><string>$VERSION</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST
echo "built $APP (version $VERSION)"
