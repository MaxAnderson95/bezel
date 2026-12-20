#!/bin/bash
# Prints the Sparkle appcast for one release. It lists only that release, because Sparkle needs nothing older.
#
# Environment:
#   APP_NAME                display name, such as Tock
#   FEED_URL                where the appcast is served, the app's SUFeedURL
#   GH_REPO                 owner/repo that hosts the release
#   TAG                     release tag, such as v1.2.3
#   ASSET                   file name of the macOS archive attached to the release
#   APP_VERSION             CFBundleShortVersionString of the archived app
#   BUNDLE_VERSION          CFBundleVersion of the archived app, which Sparkle compares
#   MINIMUM_SYSTEM_VERSION  LSMinimumSystemVersion of the archived app
#   ED_SIGNATURE            sign_update -p output for the archive
#   LENGTH                  archive size in bytes
#   NOTES_HTML              path to the release notes as HTML
set -euo pipefail

for name in APP_NAME FEED_URL GH_REPO TAG ASSET APP_VERSION BUNDLE_VERSION MINIMUM_SYSTEM_VERSION ED_SIGNATURE LENGTH NOTES_HTML; do
	[[ -n "${!name:-}" ]] || { echo "appcast.sh: $name is not set" >&2; exit 2; }
done

release="https://github.com/$GH_REPO/releases"
# A literal ]]> would end the CDATA section early.
notes="$(sed 's/]]>/]]]]><![CDATA[>/g' "$NOTES_HTML")"

cat <<EOF
<?xml version="1.0" encoding="utf-8"?>
<rss version="2.0" xmlns:sparkle="http://www.andymatuschak.org/xml-namespaces/sparkle">
  <channel>
    <title>$APP_NAME</title>
    <link>$FEED_URL</link>
    <item>
      <title>$APP_NAME $APP_VERSION</title>
      <pubDate>$(LC_ALL=C date -u '+%a, %d %b %Y %H:%M:%S +0000')</pubDate>
      <sparkle:version>$BUNDLE_VERSION</sparkle:version>
      <sparkle:shortVersionString>$APP_VERSION</sparkle:shortVersionString>
      <sparkle:minimumSystemVersion>$MINIMUM_SYSTEM_VERSION</sparkle:minimumSystemVersion>
      <sparkle:fullReleaseNotesLink>$release/tag/$TAG</sparkle:fullReleaseNotesLink>
      <description><![CDATA[$notes]]></description>
      <enclosure url="$release/download/$TAG/$ASSET" length="$LENGTH" type="application/octet-stream" sparkle:edSignature="$ED_SIGNATURE"/>
    </item>
  </channel>
</rss>
EOF
