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
- `crates/bezel`: the Rune app. `platform.rs` holds every macOS-specific path.

## Contracts

Changing any of these breaks existing users or the spec:

- The `bezel.toml` format in the spec's Data section: written atomically under a lock file, each change applied to the file as it is on disk then, never overwritten when it fails to parse, with unknown tables carried through a save.
- Keychain items with service `tech.maxanderson.bezel.<credential id>` and account `<credential id>`: one item per service, as `rune::Credentials` keeps them (`crates/bezel/src/keychain.rs`). Reading a Credential moves an item left under the old `io.github.maxanderson95.bezel.<credential id>` service; deleting one removes both.
- The bundle ID `tech.maxanderson.bezel` (`scripts/bundle.sh`).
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
scripts/icon.sh                                     # assets/Bezel.icns from assets/bezel.svg
```

Views use `rune-kit` components and `rune-theme-opencode` tokens only: no colour literals. Render every view you touch with `--snap` in light and dark. Every scene has goldens in light and dark (`crates/bezel/tests/golden`), compared by `cargo test` on macOS (Linux skips them: lavapipe anti-aliases text differently); a new scene fails until its goldens are written, and every changed golden is looked at before it is committed. Renders that miss land in `target/tmp/golden-actual`, which CI uploads as an artifact. Behaviour against a real Windows host is checked by hand with `docs/testing.md`.

## Release signing

`.github/workflows/release.yaml` runs on an annotated `vX.Y.Z` tag that matches the Cargo.toml version. It builds Bezel.app, signs it with Developer ID through `scripts/bundle.sh` (`CODESIGN_IDENTITY`, hardened runtime, secure timestamp), notarizes and staples it, and checks it with `spctl` before zipping. `scripts/bundle.sh` is the only place that signs; without `CODESIGN_IDENTITY` it signs ad hoc, still with the hardened runtime. It writes `APP_VERSION` (the tag's version without a prerelease suffix; locally the Cargo version) to `CFBundleShortVersionString` and the UTC build time (`YYYYMMDDHHMMSS`) to `CFBundleVersion`. The release has `Bezel-<tag>-macos-arm64.zip`, `Bezel-<tag>-windows-x64.zip` (unsigned `bezel.exe`), `SHA256SUMS` and generated notes. The macOS job stops before building unless the repository has:

| Kind | Name | Contents |
|---|---|---|
| secret | `DEVELOPER_ID_P12` | Base64 of the `.p12` holding the Developer ID Application identity |
| secret | `DEVELOPER_ID_P12_PASSWORD` | The `.p12` export password |
| secret | `APP_STORE_CONNECT_API_KEY` | The App Store Connect API `.p8` key's text |
| variable | `APP_STORE_CONNECT_API_KEY_ID` | The key's Key ID |
| variable | `APP_STORE_CONNECT_API_ISSUER_ID` | The Issuer ID |
