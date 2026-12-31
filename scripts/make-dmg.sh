#!/bin/bash
# Builds the dCleaner DMG: a branded disk image window with dCleaner.app,
# an Applications drop link and the "Install dCleaner" helper app that shows
# the click-to-copy quarantine command.
#
# Usage: scripts/make-dmg.sh [app-bundle] [output.dmg]
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
APP="${1:-$ROOT/target/universal-apple-darwin/release/bundle/macos/dCleaner.app}"
VERSION="$(node -p "require('$ROOT/package.json').version")"

if [[ ! -d "$APP" ]]; then
  echo "error: app bundle not found at $APP" >&2
  echo "Build it first, for example: npm run tauri build -- --target universal-apple-darwin --bundles app" >&2
  exit 1
fi

BUNDLE_DIR="$(cd "$(dirname "$APP")/.." && pwd)"
if [[ "$APP" == *"universal-apple-darwin"* ]]; then
  SUFFIX="universal"
else
  SUFFIX="native"
fi
OUT="${2:-$BUNDLE_DIR/dmg/dCleaner_${VERSION}_${SUFFIX}.dmg}"
VOLUME_NAME="dCleaner"

WORK="$(mktemp -d)"
MNT=""
ATTACHED=0

cleanup() {
  if [[ "$ATTACHED" == "1" && -n "$MNT" ]]; then
    hdiutil detach "$MNT" -force >/dev/null 2>&1 || true
  fi
  rm -rf "$WORK"
}
trap cleanup EXIT

echo "Building Install dCleaner helper..."
bash "$ROOT/scripts/build-installer.sh" "$WORK/Install dCleaner.app"

echo "Rendering disk image background..."
swift "$ROOT/scripts/dmg-background.swift" "$WORK/background.png"

echo "Staging disk image contents..."
STAGE="$WORK/stage"
mkdir -p "$STAGE/.background"
ditto "$APP" "$STAGE/dCleaner.app"
ditto "$WORK/Install dCleaner.app" "$STAGE/Install dCleaner.app"
ln -s /Applications "$STAGE/Applications"
cp "$WORK/background.png" "$STAGE/.background/background.png"
rm -f "$STAGE/.DS_Store"

SIZE_MB="$(du -sm "$STAGE" | cut -f1)"
IMAGE_MB="$((SIZE_MB + 24))"

mkdir -p "$(dirname "$OUT")"
rm -f "$OUT" "$WORK/rw.dmg"
hdiutil create \
  "$WORK/rw.dmg" \
  -srcfolder "$STAGE" \
  -volname "$VOLUME_NAME" \
  -fs HFS+ \
  -format UDRW \
  -size "${IMAGE_MB}m" \
  >/dev/null

ATTACH_OUTPUT="$(hdiutil attach "$WORK/rw.dmg" -readwrite -noverify -noautoopen)"
MNT="$(printf '%s\n' "$ATTACH_OUTPUT" | awk -F '\t' '/Apple_HFS/ {print $NF; exit}')"
if [[ -z "$MNT" || ! -d "$MNT" ]]; then
  echo "error: could not mount the disk image" >&2
  exit 1
fi
ATTACHED=1
VOLUME_NAME="$(basename "$MNT")"

if [[ -f "$ROOT/src-tauri/icons/icon.icns" ]] && command -v SetFile >/dev/null 2>&1; then
  cp "$ROOT/src-tauri/icons/icon.icns" "$MNT/.VolumeIcon.icns"
  SetFile -a C "$MNT" >/dev/null 2>&1 || true
fi

echo "Arranging Finder window..."
arrange_window() {
  osascript - "$MNT" "$VOLUME_NAME" <<'APPLESCRIPT'
on run argv
    set mountPath to item 1 of argv
    set volumeName to item 2 of argv
    tell application "Finder"
        tell disk volumeName
            open
            set current view of container window to icon view
            set toolbar visible of container window to false
            set statusbar visible of container window to false
            set the bounds of container window to {200, 120, 860, 600}
            set viewOptions to the icon view options of container window
            set arrangement of viewOptions to not arranged
            set icon size of viewOptions to 96
            set text size of viewOptions to 12
            set background picture of viewOptions to (POSIX file (mountPath & "/.background/background.png")) as alias
            set position of item "dCleaner.app" of container window to {170, 170}
            set position of item "Applications" of container window to {490, 170}
            set position of item "Install dCleaner" of container window to {160, 314}
            update without registering applications
            delay 2
        end tell
    end tell
end run
APPLESCRIPT
}

# Finder sometimes commits stale defaults when the window is closed for the
# first time on a fresh image. Re-open after each close to verify the layout
# persisted, and apply it again if needed.
arranged=0
for attempt in 1 2 3; do
  if ! arrange_window; then
    break
  fi
  osascript - "$VOLUME_NAME" <<'APPLESCRIPT' >/dev/null 2>&1 || true
on run argv
    set volumeName to item 1 of argv
    tell application "Finder"
        tell disk volumeName
            close
        end tell
    end tell
end run
APPLESCRIPT
  sleep 1
  result=$(osascript - "$VOLUME_NAME" <<'APPLESCRIPT' 2>/dev/null
on run argv
    set volumeName to item 1 of argv
    tell application "Finder"
        tell disk volumeName
            open
            delay 1
            set vo to icon view options of container window
            set summary to {arrangement of vo, icon size of vo, text size of vo, position of item "dCleaner.app", position of item "Applications", position of item "Install dCleaner.app"}
            close
            return summary
        end tell
    end tell
end run
APPLESCRIPT
)
  if [[ "$result" == "not arranged, 96, 12, 170, 170, 490, 170, 160, 314" ]]; then
    arranged=1
    break
  fi
  if [[ "$attempt" -gt 1 ]]; then
    echo "warning: layout attempt $attempt did not stick ($result); retrying" >&2
  fi
done

if [[ "$arranged" != "1" ]]; then
  echo "warning: could not arrange the Finder window (no GUI session?); the disk image was still created" >&2
fi

# Give Finder time to flush .DS_Store (window layout and background picture)
# to the volume before the image is detached and compressed.
for _ in $(seq 1 20); do
  [[ -f "$MNT/.DS_Store" ]] && break
  sleep 0.5
done
sync
sleep 2
hdiutil detach "$MNT" >/dev/null
ATTACHED=0

echo "Compressing disk image..."
hdiutil convert "$WORK/rw.dmg" -format UDZO -imagekey zlib-level=9 -o "$OUT" >/dev/null

if [[ -n "${APPLE_SIGNING_IDENTITY:-}" ]]; then
  codesign --force --sign "$APPLE_SIGNING_IDENTITY" "$OUT"
fi

echo "Built $OUT"
