<div align="center">

<img src="assets/png/bezel-icon-256.png" alt="Bezel" width="120" height="120">

# Bezel

**A small, fast remote desktop client for reaching Windows machines from your Mac or PC.**

Bezel is an RDP client written in Rust with [Rune](https://github.com/anomalyco/rune) and [IronRDP](https://github.com/Devolutions/IronRDP). It keeps your servers in a sidebar, opens each one in a Tab, and draws the remote desktop one remote pixel per screen pixel on Retina displays, resizing it as the window resizes.

</div>

<img src="assets/screenshots/main.png" alt="Bezel's Main window in dark mode, with the Connections sidebar, four Tabs and a remote desktop">

The screenshot uses made-up hosts, and the remote desktop is a placeholder.

## Install

Bezel runs on macOS and Windows. The guide below is written for the Mac and its keys.

### macOS

You need a Mac on macOS 13 or newer. The release is for Apple silicon; on an Intel Mac, build from source.

1. Download `Bezel-<version>-macos-arm64.dmg` (for example `Bezel-v0.5.0-macos-arm64.dmg`) from the [latest release](https://github.com/MaxAnderson95/bezel/releases/latest). `SHA256SUMS` in the same release lists its checksum.
2. Open it and drag `Bezel` onto the `Applications` folder in its window.
3. Close the window and eject the `Bezel` disk image.
4. Open Bezel from Applications. Releases are signed with Developer ID and notarized by Apple, so macOS opens them without a warning.

Bezel updates itself with [Sparkle](https://sparkle-project.org). It checks for a new release once a day and asks before installing one; while a Session is open, or when an update arrives while you are working in another app, the tab row shows **Update to X.Y.Z** instead of interrupting. Bezel > Check for Updates… looks now, and Settings > Updates has the installed version, **Check Now**, and switches for automatic checks and for installing updates automatically when Bezel quits. Copies built before the first release with Sparkle don't update themselves; install that release by hand once.

Upgrading from a build before Developer ID signing? macOS asks once per saved Credential whether Bezel may read its Keychain item; choose **Always Allow**.

### Windows

Each release also has `Bezel-<version>-windows-x64.zip` with `bezel.exe` for 64-bit Windows. There's no installer: unzip it anywhere and run `bezel.exe`. The build isn't code signed, so SmartScreen may warn the first time you run it; choose **More info**, then **Run anyway**. It doesn't update itself, so download the new zip from the [latest release](https://github.com/MaxAnderson95/bezel/releases/latest) to update.

## Use

**Connect to any host.** Press ⌘K, type a host name (`dc01.corp.lan`, `dc01:3390` or an IP address) and press Return. Bezel opens each Session in a Tab and asks for `DOMAIN\user`, `user@domain` or a local `user` and its password. It signs in with Kerberos when it can find a domain controller and NTLM otherwise, and shows the Windows login screen on servers with Network Level Authentication off.

**Find and switch from the keyboard.** The same ⌘K palette finds open Sessions and saved Connections by name or host: Return opens or switches to one, and ⌘Return opens it in its own window. ⌥Return edits a saved Connection, or opens another Session of one already open. ⌘1 to ⌘9 and ⇧⌘[ / ⇧⌘] switch Tabs, ⌘W disconnects one, and ⌃⌘F goes full screen. Drag a Tab off the tab row, or choose Move to new window, to give a Session its own window; Move to main window or dragging it back onto the tab row makes it a Tab again.

**Keep your servers in the sidebar.** Settings (⌘,) > Sidebar keeps your Connections pinned beside your Tabs or auto hidden, sliding out when you point at the window's left edge. Click the sidebar button or press ⌃⌘S to switch between the two. In full screen, ⌃⌘S opens the list over the desktop. Filter by name, host or Group, then use the arrow keys and Return. Click a Connection to select it, and double-click it (or press Return) to open it in a Tab; ⌥-double-click opens another Tab for the same Connection.

**Save Connections and Groups.** Use + beside Connections to add a Connection or Group. Opening a Connection signs in with its Credential, or asks for a username and password when it is set to "Ask each time". Right-click a Connection or Group for Edit, Duplicate, Move to group, Rename and Delete. Clear the filter to drag Connections between Groups, and switch A to Z to Custom to reorder Groups and Connections.

**Share a password across servers.** A Credential is a named username and password that any number of Connections share. When a password changes, change it once under Credentials, or type the new one where the failed sign-in asks for it, and every Connection using that Credential signs in with it.

**Check certificates once.** When a server's certificate doesn't come from an authority the Mac trusts, Bezel shows its fingerprint and asks. Tick "Remember this certificate" to be asked again only if it changes. Settings > Remote desktop > Trusted certificates lists the remembered ones, searches them by host and forgets one or all of them.

**Use Mac shortcuts on Windows.** ⌘ plus a key reaches Windows as Ctrl plus that key, so ⌘C and ⌘V copy and paste, and text copied on either side pastes on the other. ⌘ pressed alone is the Windows key; Settings can make ⌘ the Windows key in every combination instead. Sound from Windows plays on the Mac, and Mute in a Session's … menu silences it.

**Ride out a dropped network.** When the network drops, the desktop dims with "Reconnecting…" and Bezel tries to bring the same Windows session back for about 30 seconds before offering a Reconnect button.

Settings (⌘,) opens in the Main window and saves changes immediately. Click a Tab to switch Sessions, or use Back, Escape or ⌘W to return to the previous Tab without disconnecting.

## Files

On macOS:

- `~/Library/Application Support/Bezel/bezel.toml` holds Connections, Groups, Credential names and usernames, settings and remembered certificates. It can be edited by hand; Bezel never overwrites a copy it can't read.
- Passwords live only in the Keychain, one item per Credential named `tech.maxanderson.bezel.<credential id>`. Builds before the Developer ID signed release named them `io.github.maxanderson95.bezel.<credential id>`; Bezel moves each one the first time it needs it, and macOS asks for your login password once per Credential.
- `~/Library/Logs/Bezel` holds a daily log, kept for a week, with no passwords in it. "Copy details" under a connection error copies what the log would need.

On Windows, `bezel.toml` is in `%USERPROFILE%\.local\share\bezel`, passwords are in Windows Credential Manager, and the logs are in `%USERPROFILE%\.local\state\bezel`.

## Build from source

Install Rust through rustup (the pinned toolchain in `rust-toolchain.toml` installs itself), then:

```sh
scripts/bundle.sh                 # builds target/release/Bezel.app, signed ad hoc for this Mac
open target/release/Bezel.app
cargo run -p bezel                # runs it without a bundle
cargo test --workspace            # runs the tests
scripts/icon.sh                   # rebuilds the app icon from assets/Bezel.icon (needs Xcode 26)
```

The first macOS build downloads Sparkle 2.11.0 into `target/sparkle`. Set `CODESIGN_IDENTITY` to sign with one of your own identities instead of ad hoc. An ad hoc build is a different app to the Keychain, so macOS asks before it reads a Credential saved by a release, and again after each rebuild. On Windows, `cargo build --release -p bezel` builds `target\release\bezel.exe`. The code also builds on Linux so CI keeps it portable, but there is no Linux release.

Releases are built by GitHub Actions from annotated `v*` tags.

## License

MIT
