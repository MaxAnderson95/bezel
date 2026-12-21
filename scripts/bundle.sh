#!/bin/sh
# Builds Bezel and wraps it in a signed Bezel.app. With BEZEL_BINARY set to an executable built
# elsewhere (the release workflow's Apple silicon build), that file goes into the app instead and
# nothing is built. CODESIGN_IDENTITY names the signing identity; the default, -, signs ad hoc for
# running on this Mac. The hardened runtime is always on, as notarization requires.
# APP_VERSION sets CFBundleShortVersionString and must be MAJOR.MINOR.PATCH; it defaults to the
# bezel crate's version without any prerelease suffix. CFBundleVersion is the UTC build time,
# which Sparkle compares to find a newer release. Sparkle.framework comes from scripts/sparkle.sh,
# the copy build.rs linked.
set -eu
cd "$(dirname "$0")/.."
binary=${BEZEL_BINARY:-}
if [ -z "$binary" ]; then
  cargo build --locked --release -p bezel
  binary=target/release/bezel
fi
app=target/release/Bezel.app
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" "$app/Contents/Frameworks"
sparkle_dir=$(scripts/sparkle.sh)
# Replace the executable's inode so a running copy keeps the previous build.
cp "$binary" "$app/Contents/MacOS/bezel.new"
rpaths=$(otool -l "$app/Contents/MacOS/bezel.new")
if ! echo "$rpaths" | grep -q 'path @executable_path/../Frameworks '; then
  install_name_tool -add_rpath @executable_path/../Frameworks "$app/Contents/MacOS/bezel.new"
fi
# build.rs's rpath to the download serves cargo run; the app uses only its own copy.
if echo "$rpaths" | grep -qF "path $sparkle_dir "; then
  install_name_tool -delete_rpath "$sparkle_dir" "$app/Contents/MacOS/bezel.new"
fi
mv -f "$app/Contents/MacOS/bezel.new" "$app/Contents/MacOS/bezel"
cp assets/Bezel.icns assets/Assets.car "$app/Contents/Resources/"
sparkle="$app/Contents/Frameworks/Sparkle.framework"
rm -rf "$sparkle"
cp -R "$sparkle_dir/Sparkle.framework" "$sparkle"
# Sparkle only needs its XPC services in sandboxed apps.
rm -rf "$sparkle/Versions/B/XPCServices" "$sparkle/XPCServices"
version=${APP_VERSION:-}
if [ -z "$version" ]; then
  version=$(cargo metadata --no-deps --format-version 1 | sed -n 's/.*"name":"bezel","version":"\([^"]*\)".*/\1/p')
  version=${version%%-*}
fi
build=$(date -u +%Y%m%d%H%M%S)
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleExecutable</key><string>bezel</string>
  <key>CFBundleIconFile</key><string>Bezel</string>
  <key>CFBundleIconName</key><string>Bezel</string>
  <key>CFBundleIdentifier</key><string>tech.maxanderson.bezel</string>
  <key>CFBundleName</key><string>Bezel</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>${version}</string>
  <key>CFBundleVersion</key><string>${build}</string>
  <key>LSMinimumSystemVersion</key><string>13.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>SUFeedURL</key><string>https://bezel.maxanderson.tech/updates/macos/appcast.xml</string>
  <key>SUPublicEDKey</key><string>5E65lPsWGr/XatS/90R5gHIfOkRNhQ+q0M9mRuMpGVU=</string>
  <key>SUEnableAutomaticChecks</key><true/>
</dict>
</plist>
PLIST
identity=${CODESIGN_IDENTITY:--}
sign() {
  if [ "$identity" = - ]; then
    codesign --force --options runtime --sign "$identity" "$@"
  else
    codesign --force --options runtime --timestamp --sign "$identity" "$@"
  fi
}
# Inside out: Sparkle's helpers, then the framework, then the app. --deep would sign them all alike.
sign "$sparkle/Versions/B/Autoupdate"
sign "$sparkle/Versions/B/Updater.app"
sign "$sparkle"
# The hardened runtime loads only libraries signed by the app's own team. An ad hoc signature has
# none, so an ad hoc app would stop in dyld before main unless it turns library validation off. A
# Developer ID build signs Sparkle and the app with one team and keeps library validation.
if [ "$identity" = - ]; then
  sign "$app" --entitlements scripts/ad-hoc.entitlements
else
  sign "$app"
fi
codesign --verify --strict "$app"
echo "$app"
