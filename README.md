<div align="center">

<img src="assets/png/bezel-icon-256.png" alt="Bezel" width="120" height="120">

# Bezel

**A small, fast remote desktop client for Windows machines.**

</div>

<img src="assets/screenshots/main.png" alt="Bezel's Main window in dark mode, with the Connections sidebar, four Tabs and a remote desktop, and a second Session in its own window">

The screenshot uses made-up hosts.

## Install

**macOS 13 or newer, Apple silicon:** download `Bezel-<version>-macos-arm64.dmg` from the [latest release](https://github.com/MaxAnderson95/bezel/releases/latest), open it, and drag Bezel to Applications. It updates itself.

**Windows, 64-bit:** download `Bezel-<version>-windows-x64.zip` from the same release, unzip it, and run `bezel.exe`. It isn't code signed, so SmartScreen may warn the first time. Download new releases by hand.

## Use

- **⌘K** connects to any host or finds a saved Connection or open Session.
- **The sidebar** holds your Connections in Groups. Double-click one to open it. Pin the sidebar or let it auto-hide with **⌃⌘S**.
- **Credentials** are named logins that many Connections share, so a password changes in one place.
- **Certificates** you trust are remembered, and Bezel asks again only if one changes.
- **⌘C and ⌘V** copy and paste between the Mac and Windows. Sound plays on the Mac.
- **Dropped networks** reconnect to the same Windows session on their own.

## Files

On macOS, settings and Connections are in `~/Library/Application Support/Bezel/bezel.toml`, passwords are in the Keychain, and logs are in `~/Library/Logs/Bezel`. On Windows they're in `%USERPROFILE%\.local\share\bezel`, Credential Manager and `%USERPROFILE%\.local\state\bezel`.

## Build from source

```sh
scripts/bundle.sh && open target/release/Bezel.app   # macOS
cargo build --release -p bezel                       # Windows: target\release\bezel.exe
cargo test --workspace
```

## License

MIT
