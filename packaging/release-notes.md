# Deadlock Live Match Collector 0.4.0 Preview

This Windows x64 pre-release is the first build that reads live match data again and uploads it to the Twitch integration. Attaching to the current Deadlock build has not yet been verified in a real match.

## What's new

- Live match data is read from the running Deadlock process with the vendored open-source deadlock-rs reader, compiled into the EXE. The process is opened with query and read rights only: no writing, no injection, no remote thread and no hook.
- Only the fields of upload schema 3 are sent: the local player's own values and scoreboard values every player can see. Player names, Steam IDs and hidden enemy values such as health and items are never uploaded. Missing values stay empty instead of being estimated.
- Matches the game excludes from statistics, or whose exclusion flag cannot be read, are not uploaded.
- The status window now separates game closed, connecting to the game, game not readable, connected without a match, match running, live data uploading and server errors.

## What's included

- Native Windows desktop and notification-area interface with high-DPI support and Deutsche Deadlock Community branding.
- Per-user installation without administrator privileges, with manual upgrades and downgrade protection.
- Optional sign-in autostart, tray controls and a clear separation between game and connection status.
- Masked connection-key entry and storage in Windows Credential Manager.
- Update notifications with release notes and a link to the official GitHub release. Updates are never downloaded, installed or executed automatically.

## Getting started

1. Download `live-match-collector.exe`.
2. Compare its SHA-256 with the value in the security and verification section before opening it.
3. Read the memory-reading notice in the linked setup guide, then follow its steps.
4. Close the window to keep the application in the tray, or choose Exit to stop it. Autostart is optional.

To opt into public pre-release notifications, set `DEADLOCK_COLLECTOR_PUBLIC_TEST_CHANNEL=1` in the process environment before starting the collector. The default channel excludes pre-releases.

## Known limitations

- Reading another process's memory may conflict with the game's terms of service or anti-cheat software. Check this yourself before use; you use the collector at your own risk.
- Attaching to the current game build and real-match acceptance against the production backend are pending.
- The bundled hero list is a snapshot; while you play a hero added after it, nothing is uploaded for that match and the collector asks for a newer version.
- The executable is unsigned. Do not disable security software or ignore specific antivirus warnings.

Third-party notices are linked from the tagged source. The internal Windows ZIP remains a build and verification input; it is not a public release asset. Full build and scan evidence is linked above (90-day Actions artifact retention).
