#!/bin/sh
# Compiles the Icon Composer document assets/Bezel.icon into assets/Assets.car (the layered icon
# macOS 26 and later show, with their dark, tinted and clear styles) and assets/Bezel.icns (the
# flat icon older macOS shows). scripts/bundle.sh puts both in Bezel.app. Run after changing the
# icon; needs Xcode 26 or later for actool.
set -eu
cd "$(dirname "$0")/.."
if [ -z "${DEVELOPER_DIR:-}" ] && ! xcrun --find actool >/dev/null 2>&1; then
  export DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer
fi
work=$(mktemp -d "${TMPDIR:-/tmp}/bezel-icon.XXXXXX")
trap 'rm -rf "$work"' EXIT
xcrun actool assets/Bezel.icon --compile "$work" --platform macosx --target-device mac \
  --minimum-deployment-target 13.0 --app-icon Bezel \
  --output-partial-info-plist "$work/partial.plist" --errors --warnings >/dev/null
cp "$work/Assets.car" "$work/Bezel.icns" assets/
echo assets/Assets.car assets/Bezel.icns
