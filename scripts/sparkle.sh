#!/bin/sh
# Prints the folder holding Sparkle.framework and bin/sign_update from Sparkle's release
# tarball, downloading it into target/sparkle/<version> the first time and checking its SHA-256.
# crates/bezel/build.rs links the framework from there, scripts/bundle.sh embeds it, and the
# release workflow signs updates with its sign_update, so all three use the same Sparkle.
set -eu
version=2.11.0
sha256=34940e60a4f8a0b1c3bcbb8a6ecc15a0708b55d0b667e9a3bfc732df354bb89e
root=$(cd "$(dirname "$0")/.." && pwd)
cache="$root/target/sparkle/$version"
if [ ! -x "$cache/bin/sign_update" ] || [ ! -d "$cache/Sparkle.framework" ]; then
  work=$(mktemp -d "${TMPDIR:-/tmp}/sparkle.XXXXXX")
  trap 'rm -rf "$work"' EXIT
  curl -fsSL --retry 3 -o "$work/sparkle.tar.xz" \
    "https://github.com/sparkle-project/Sparkle/releases/download/$version/Sparkle-$version.tar.xz"
  actual=$(shasum -a 256 "$work/sparkle.tar.xz" | cut -d ' ' -f 1)
  if [ "$actual" != "$sha256" ]; then
    echo "sparkle.sh: Sparkle-$version.tar.xz has SHA-256 $actual, expected $sha256" >&2
    exit 1
  fi
  mkdir "$work/sparkle"
  tar -xJf "$work/sparkle.tar.xz" -C "$work/sparkle"
  mkdir -p "$(dirname "$cache")"
  rm -rf "$cache"
  mv "$work/sparkle" "$cache"
fi
echo "$cache"
