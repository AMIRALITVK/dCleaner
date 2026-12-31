#!/bin/bash
# Builds the "Install dCleaner" helper app that lives inside the DMG and
# provides the guided installer UI with a click-to-copy quarantine command.
#
# Usage: scripts/build-installer.sh <output.app>
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
OUT="${1:?usage: build-installer.sh <output.app>}"
SRC="$ROOT/scripts/installer/Installer.swift"
VERSION="$(node -p "require('$ROOT/package.json').version")"

if ! command -v xcrun >/dev/null 2>&1; then
  echo "error: xcrun is required to build Install dCleaner (install Xcode Command Line Tools)" >&2
  exit 1
fi

BUILD_DIR="$(mktemp -d)"
trap 'rm -rf "$BUILD_DIR"' EXIT
SDK="$(xcrun --show-sdk-path)"

for arch in arm64 x86_64; do
  xcrun swiftc \
    -O \
    -swift-version 5 \
    -parse-as-library \
    -target "${arch}-apple-macos11.0" \
    -sdk "$SDK" \
    -framework SwiftUI \
    -framework AppKit \
    "$SRC" \
    -o "$BUILD_DIR/installer-$arch"
done

rm -rf "$OUT"
mkdir -p "$OUT/Contents/MacOS" "$OUT/Contents/Resources"
lipo -create \
  "$BUILD_DIR/installer-arm64" \
  "$BUILD_DIR/installer-x86_64" \
  -output "$OUT/Contents/MacOS/Install-dCleaner"

cp "$ROOT/src-tauri/icons/icon.icns" "$OUT/Contents/Resources/AppIcon.icns"

cat > "$OUT/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key>
  <string>en</string>
  <key>CFBundleDisplayName</key>
  <string>Install dCleaner</string>
  <key>CFBundleExecutable</key>
  <string>Install-dCleaner</string>
  <key>CFBundleIconFile</key>
  <string>AppIcon</string>
  <key>CFBundleIdentifier</key>
  <string>com.dcleaner.installer</string>
  <key>CFBundleInfoDictionaryVersion</key>
  <string>6.0</string>
  <key>CFBundleName</key>
  <string>Install dCleaner</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleShortVersionString</key>
  <string>${VERSION}</string>
  <key>CFBundleVersion</key>
  <string>${VERSION}</string>
  <key>LSMinimumSystemVersion</key>
  <string>11.0</string>
  <key>NSHighResolutionCapable</key>
  <true/>
  <key>NSPrincipalClass</key>
  <string>NSApplication</string>
</dict>
</plist>
PLIST

printf 'APPL????' > "$OUT/Contents/PkgInfo"
codesign --force --deep --sign - "$OUT" >/dev/null 2>&1
