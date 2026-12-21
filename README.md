# bezel

> [!WARNING]
> This project is a work in progress. It is still being built and is not ready for use.

Bezel is a small, fast RDP client for connecting from a Mac to Windows machines, written in Rust with [Rune](https://github.com/anomalyco/rune) and [IronRDP](https://github.com/Devolutions/IronRDP). The remote desktop is drawn one remote pixel per screen pixel on Retina displays and follows the window as it resizes.

## Platforms

macOS on Apple silicon or Intel. The code also builds on Linux so CI keeps it portable, but only macOS is supported.

## Install

Download `Bezel-vX.Y.Z-macos-arm64.dmg` from the [latest release](https://github.com/MaxAnderson95/bezel/releases/latest) (`SHA256SUMS` in the same release lists its checksum), open it, drag Bezel onto the Applications folder, then close the window and eject the disk image. The app and the disk image are signed with Developer ID and notarized, so Bezel opens without a Gatekeeper warning.

The release is for Apple silicon. On an Intel Mac, or to build from source, install Rust through rustup (the pinned toolchain in `rust-toolchain.toml` installs itself) and run:

```sh
scripts/bundle.sh
open target/release/Bezel.app
```

`scripts/bundle.sh` builds a release binary and wraps it in `Bezel.app` with its icon and Sparkle, signed ad hoc for this Mac. Set `CODESIGN_IDENTITY` to sign with one of your own identities instead. `cargo run -p bezel` runs it without a bundle. The first macOS build downloads Sparkle 2.11.0 into `target/sparkle`.

## Updates

Bezel.app updates itself with [Sparkle](https://sparkle-project.org). It checks for a new release once a day and asks before installing one; while a Session is open, or when an update arrives while you are working in another app, the tab row shows "Update to X.Y.Z" instead of interrupting. Bezel → Check for Updates… looks now, and Settings → Updates has the installed version, Check Now, and switches for automatic checks and for installing updates automatically when Bezel quits. Copies built before the first release with Sparkle don't update themselves; install that release by hand once.

## Use

Press ⌘K, type a host name (`dc01.corp.lan`, `dc01:3390` or an IP address) and press Return. Bezel opens each Session in a Tab and asks for `DOMAIN\user`, `user@domain` or a local `user` and its password. It signs in with Kerberos when it can find a domain controller, NTLM otherwise, and shows the Windows login screen on servers with Network Level Authentication off.

The same ⌘K palette finds open Sessions and saved Connections by name or host: Return opens or switches to one, and ⌘Return opens it in its own window. ⌥Return edits a saved Connection, or opens another Session of one already open. ⌘1 to ⌘9 and ⇧⌘[ / ⇧⌘] switch Tabs, ⌘W disconnects one, and ⌃⌘F goes full screen. Drag a Tab off the tab row, or choose Move to new window, to give a Session its own window; Move to main window or dragging it back onto the tab row makes it a Tab again.

Settings (⌘,) → Sidebar keeps your Connections pinned beside your Tabs or auto hidden, sliding out when you point at the window's left edge. Click the sidebar button or press ⌃⌘S to switch between the two. In full screen, ⌃⌘S opens the list over the desktop. Filter by name, host or Group, then use the arrow keys and Return. Click a Connection to select it and double-click (or press Return) to open it in a Tab. ⌥-double-click opens another Tab for the same Connection.

Use + beside Connections to add a Connection or Group. Clicking a Connection signs in with its Credential, or asks for a username and password when it is set to "Ask each time". Right-click a Connection or Group for Edit, Duplicate, Move to group, Rename and Delete. Clear the filter to drag Connections between Groups. Switch A to Z to Custom to reorder Groups and Connections.

A Credential is a named username and password that any number of Connections share. When a password changes, change it once under Credentials, or type the new one where the failed sign-in asks for it, and every Connection using that Credential signs in with it.

When a server's certificate doesn't come from an authority the Mac trusts, Bezel shows its fingerprint and asks. Tick "Remember this certificate" to be asked only if it changes. Certificates in the sidebar lists the remembered ones and removes them.

⌘ plus a key reaches Windows as Ctrl plus that key, so ⌘C and ⌘V copy and paste, and text copied on either side pastes on the other. ⌘ pressed alone is the Windows key; Settings can make ⌘ the Windows key in every combination instead. Sound from Windows plays on the Mac, and Mute in a Session's … menu silences it.

When the network drops, the desktop dims with "Reconnecting…" and Bezel tries to bring the same Windows session back for about 30 seconds before offering a Reconnect button.

Settings (⌘,) opens in the Main window. Changes save immediately. Click a Tab to switch Sessions, or use Back, Escape or ⌘W to return to the previous Tab without disconnecting.

## Files

- `~/Library/Application Support/Bezel/bezel.toml` holds Connections, Groups, Credential names and usernames, settings and remembered certificates. It can be edited by hand; Bezel never overwrites a copy it can't read.
- Passwords live only in the Keychain, one item per Credential named `tech.maxanderson.bezel.<credential id>`. Builds before the Developer ID signed release named them `io.github.maxanderson95.bezel.<credential id>`; Bezel moves each one the first time it needs it, and macOS asks for your login password once per Credential.
- `~/Library/Logs/Bezel` holds a daily log, kept for a week, with no passwords in it. "Copy details" under a connection error copies what the log would need.

## License

MIT
