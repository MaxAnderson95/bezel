# bezel

Bezel is a lightweight RDP client written in Rust using [Rune](https://github.com/anomalyco/rune).

## Read first

1. `CONTEXT.md`: the domain terms (Connection, New host, Session, Tab, Main window, Session window, Group, Credential, Trusted certificate). Use them in code, copy and commits.
2. `docs/adr/`: recorded decisions.
3. `docs/spec.md`: the v1 product and architecture contract, with milestones.
4. `docs/research/landscape.md`: Rune and IronRDP findings with source paths.

## Layout

- `crates/bezel-core`: no UI, no network. The Library (`bezel.toml`), the Trust decision and certificate details, key mapping, usernames and addresses. Unit tested.
- `crates/bezel-rdp`: the Session engine. The only crate that names IronRDP types; its interface is `Session::connect`, `SessionHandle` and the `Event` channel.
- `crates/bezel`: the Rune app. `platform.rs` holds every macOS-specific path. `updater.rs` wraps Sparkle's `SPUStandardUpdaterController` through objc2, with gentle reminders: a scheduled update shows Sparkle's alert only when Sparkle can take focus and no Session is live, and otherwise waits as "Update to X.Y.Z" in the tab row. `build.rs` links Sparkle.framework on macOS only.
- `scripts/sparkle.sh`: downloads Sparkle 2.11.0's release tarball into `target/sparkle/2.11.0`, checks its SHA-256 and prints the folder. `build.rs`, `scripts/bundle.sh` and the release workflow's `sign_update` all use that copy.
- `site/`: the static site at `https://bezel.maxanderson.tech`, deployed by `.github/workflows/pages.yaml` from `main` only. `/` is a placeholder; `/updates/macos/appcast.xml` is added at deploy time from the latest release.

## Contracts

Changing any of these breaks existing users or the spec:

- The `bezel.toml` format in the spec's Data section: written atomically under a lock file, each change applied to the file as it is on disk then, never overwritten when it fails to parse, with unknown tables carried through a save.
- Keychain items with service `tech.maxanderson.bezel.<credential id>` and account `<credential id>`: one item per service, as `rune::Credentials` keeps them (`crates/bezel/src/keychain.rs`). Reading a Credential moves an item left under the old `io.github.maxanderson95.bezel.<credential id>` service; deleting one removes both.
- The bundle ID `tech.maxanderson.bezel` (`scripts/bundle.sh`).
- `SUFeedURL` `https://bezel.maxanderson.tech/updates/macos/appcast.xml` and `SUPublicEDKey` in `scripts/bundle.sh`. Every installed copy polls that feed and verifies updates against that key, so changing either strands them on their current version. The private half is the `SPARKLE_ED_PRIVATE_KEY` secret, shared by all of Max's Mac apps; never generate a new one.
- Rune and IronRDP revisions: one pin each in the workspace `Cargo.toml`. A Rune bump also updates every `[patch.crates-io]` entry to the same rev from Rune's own `Cargo.toml`; an IronRDP bump also updates `IRONRDP_REVISION` in `crates/bezel-rdp/src/lib.rs`.

## Develop and verify

```sh
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run -p bezel                                  # the app
target/debug/bezel --list-scenes                    # fixture scenes
target/debug/bezel --snap out.png --scene certificate --theme dark --scale 2 --settle
BEZEL_UPDATE_GOLDENS=1 cargo test -p bezel --test goldens   # after an intended visual change
scripts/bundle.sh                                   # Bezel.app for this Mac, signed ad hoc
scripts/build-dmg.sh target/release/Bezel.app target/release/Bezel.dmg   # the release disk image layout
scripts/icon.sh                                     # assets/Assets.car and Bezel.icns from assets/Bezel.icon
```

Views use `rune-kit` components and `rune-theme-opencode` tokens only: no colour literals. Render every view you touch with `--snap` in light and dark. Every scene has goldens in light and dark (`crates/bezel/tests/golden`), compared by `cargo test` on macOS (Linux skips them: lavapipe anti-aliases text differently); a new scene fails until its goldens are written, and every changed golden is looked at before it is committed. Renders that miss land in `target/tmp/golden-actual`, which CI uploads as an artifact. Behaviour against a real Windows host is checked by hand with `docs/testing.md`.

## Release signing

`.github/workflows/release.yaml` runs on an annotated `vX.Y.Z` tag that matches the Cargo.toml version. It builds Bezel.app, signs it with Developer ID through `scripts/bundle.sh` (`CODESIGN_IDENTITY`, hardened runtime, secure timestamp), notarizes and staples it, and checks it with `spctl`. Stapling the app before it goes into the disk image lets a copied app pass Gatekeeper offline. `scripts/bundle.sh` is the only place that signs the app; without `CODESIGN_IDENTITY` it signs ad hoc, still with the hardened runtime. It writes `APP_VERSION` (the tag's version without a prerelease suffix; locally the Cargo version) to `CFBundleShortVersionString` and the UTC build time (`YYYYMMDDHHMMSS`) to `CFBundleVersion`. The release has `Bezel-<tag>-macos-arm64.dmg`, `Bezel-<tag>-windows-x64.zip` (unsigned `bezel.exe`), `SHA256SUMS` and generated notes.

The disk image is the only macOS asset, for downloads and Sparkle updates alike. Its contract: the volume is named `Bezel`, is APFS in the lzfse-compressed `ULFO` format, read-only and unencrypted, and its root holds exactly the signed, notarized and stapled `Bezel.app` and a symlink named `Applications` pointing at `/Applications`, with no background, `.DS_Store` layout, hidden files or license agreement. `scripts/build-dmg.sh <app> <dmg>` builds that layout from an already-built app with `ditto` and `hdiutil create` and does not sign or notarize, so local builds and the release produce the same image; CI runs it on the ad hoc debug bundle. The release order is: notarize and staple the app, build the disk image, sign it with the same Developer ID (`--timestamp`, no `--options runtime`, which applies only to code), notarize and staple it, check it with `spctl -a -t open --context context:primary-signature` (`Notarized Developer ID`), mount it read-only to check its root and verify the app inside with `codesign --verify --strict --deep` and `spctl`, then sign it for Sparkle. Stapling changes the file, so the Sparkle signature comes last.

Bezel.app embeds `Sparkle.framework` in `Contents/Frameworks` without its XPC services, which only sandboxed apps use, and its executable has the `@executable_path/../Frameworks` rpath (build.rs's rpath to `target/sparkle` is removed). `scripts/bundle.sh` signs Sparkle's `Autoupdate` and `Updater.app`, then the framework, then the app; never `--deep`. An ad hoc signature has no Team ID, so the hardened runtime's library validation would refuse the embedded Sparkle and the app would stop in dyld before main: ad hoc builds sign the app with `scripts/ad-hoc.entitlements` (`com.apple.security.cs.disable-library-validation`), and Developer ID builds sign with no entitlements.

The macOS job (dry runs too) signs the stapled disk image with Sparkle's `sign_update` from `scripts/sparkle.sh`, verifies the signature, and outputs it with the disk image's length and the app's `CFBundleShortVersionString`, `CFBundleVersion` and `LSMinimumSystemVersion`. Sparkle compares `CFBundleVersion`, which is why it is the build time. For a stable release the publishing job renders the generated notes to HTML through GitHub's markdown API, writes `appcast.xml` with `scripts/appcast.sh`, attaches it to the release (`SHA256SUMS` does not list it), and runs `gh workflow run pages.yaml --ref main`. GitHub Pages serves only deployments from `main`, so `pages.yaml` never deploys from a tag; it also runs on pushes to `main` that touch `site/`. Prereleases never reach the feed.

The macOS job stops before building unless the repository has:

| Kind | Name | Contents |
|---|---|---|
| secret | `DEVELOPER_ID_P12` | Base64 of the `.p12` holding the Developer ID Application identity |
| secret | `DEVELOPER_ID_P12_PASSWORD` | The `.p12` export password |
| secret | `APP_STORE_CONNECT_API_KEY` | The App Store Connect API `.p8` key's text |
| variable | `APP_STORE_CONNECT_API_KEY_ID` | The key's Key ID |
| variable | `APP_STORE_CONNECT_API_ISSUER_ID` | The Issuer ID |
| secret | `SPARKLE_ED_PRIVATE_KEY` | The Sparkle EdDSA private key, as exported by `generate_keys -x` |
