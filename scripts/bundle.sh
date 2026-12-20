#!/bin/sh
# Builds Bezel and wraps it in a signed Bezel.app. With BEZEL_BINARY set to an executable built
# elsewhere (the release workflow's Apple silicon build), that file goes into the app instead and
# nothing is built. CODESIGN_IDENTITY names the signing identity; the default, -, signs ad hoc for
# running on this Mac. The hardened runtime is always on, as notarization requires.
set -eu
cd "$(dirname "$0")/.."
binary=${BEZEL_BINARY:-}
if [ -z "$binary" ]; then
  cargo build --locked --release -p bezel
  binary=target/release/bezel
fi
app=target/release/Bezel.app
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
# Replace the executable's inode so a running copy keeps the previous build.
cp "$binary" "$app/Contents/MacOS/bezel.new"
mv -f "$app/Contents/MacOS/bezel.new" "$app/Contents/MacOS/bezel"
cp assets/Bezel.icns "$app/Contents/Resources/Bezel.icns"
version=$(cargo metadata --no-deps --format-version 1 | sed -n 's/.*"name":"bezel","version":"\([^"]*\)".*/\1/p')
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleExecutable</key><string>bezel</string>
  <key>CFBundleIconFile</key><string>Bezel</string>
  <key>CFBundleIdentifier</key><string>tech.maxanderson.bezel</string>
  <key>CFBundleName</key><string>Bezel</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>${version}</string>
  <key>CFBundleVersion</key><string>${version}</string>
  <key>LSMinimumSystemVersion</key><string>13.0</string>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST
identity=${CODESIGN_IDENTITY:--}
if [ "$identity" = - ]; then
  codesign --force --options runtime --sign "$identity" "$app"
else
  codesign --force --options runtime --timestamp --sign "$identity" "$app"
fi
codesign --verify --strict "$app"
echo "$app"
