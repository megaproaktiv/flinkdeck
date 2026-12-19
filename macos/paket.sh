#!/bin/bash
# Builds dist/Flinkdeck.app. With --install it is also copied to /Applications.
set -euo pipefail
cd "$(dirname "$0")/.."

VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
APP=dist/Flinkdeck.app
WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT

cargo build --release
BIN=target/release/flinkdeck

rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources" "$WORK/icon.iconset"
cp "$BIN" "$APP/Contents/MacOS/flinkdeck"
cp README.md CHANGELOG.md "$APP/Contents/Resources/"

for s in 16 32 128 256 512; do
  "$BIN" --write-icon "$WORK/icon.iconset/icon_${s}x${s}.png" "$s"
  "$BIN" --write-icon "$WORK/icon.iconset/icon_${s}x${s}@2x.png" "$((s * 2))"
done
iconutil -c icns "$WORK/icon.iconset" -o "$APP/Contents/Resources/Flinkdeck.icns"

cat > "$APP/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleName</key><string>Flinkdeck</string>
<key>CFBundleDisplayName</key><string>Flinkdeck</string>
<key>CFBundleIdentifier</key><string>local.flinkdeck</string>
<key>CFBundleExecutable</key><string>flinkdeck</string>
<key>CFBundleIconFile</key><string>Flinkdeck</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>$VERSION</string>
<key>CFBundleVersion</key><string>$VERSION</string>
<key>CFBundleDevelopmentRegion</key><string>de</string>
<key>LSMinimumSystemVersion</key><string>12.0</string>
<key>LSUIElement</key><true/>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
EOF
plutil -lint -s "$APP/Contents/Info.plist"

# Signed for this Mac only. Other Macs need a developer signature and notarisation.
codesign --force --sign - "$APP"
codesign --verify --strict "$APP"
echo "Gebaut: $APP ($VERSION)"

if [ "${1:-}" = "--install" ]; then
  TARGET=/Applications/Flinkdeck.app
  if [ -e "$TARGET" ]; then
    ID=$(plutil -extract CFBundleIdentifier raw "$TARGET/Contents/Info.plist" 2>/dev/null || true)
    if [ "$ID" != "local.flinkdeck" ]; then
      echo "$TARGET ist ein anderes Programm und bleibt unangetastet." >&2
      exit 1
    fi
    rm -rf "$TARGET"
  fi
  ditto "$APP" "$TARGET"
  codesign --verify --strict "$TARGET"
  echo "Kopiert nach $TARGET"
fi
