#!/bin/sh
# Packs an already-built app into the release disk image: the app and an Applications link at the
# root, nothing else, APFS with lzfse compression (ULFO). The volume is named after the app. It
# does not sign or notarize the image; the release workflow does.
#
# Usage: scripts/build-dmg.sh <path/to/App.app> <output.dmg>
set -eu
if [ "$#" -ne 2 ]; then
  echo "usage: build-dmg.sh <app> <dmg>" >&2
  exit 2
fi
app=${1%/}
dmg=$2
case $app in
  *.app) ;;
  *) app= ;;
esac
if [ -z "$app" ] || [ ! -d "$app" ]; then
  echo "build-dmg.sh: $1 is not an app bundle" >&2
  exit 2
fi
name=$(basename "$app" .app)
staging=$(mktemp -d "${TMPDIR:-/tmp}/build-dmg.XXXXXX")
trap 'rm -rf "$staging"' EXIT
# ditto keeps the framework symlinks and signatures intact.
ditto "$app" "$staging/$name.app"
ln -s /Applications "$staging/Applications"
mkdir -p "$(dirname "$dmg")"
hdiutil create -volname "$name" -srcfolder "$staging" -fs APFS -format ULFO -ov "$dmg" >&2
echo "$dmg"
