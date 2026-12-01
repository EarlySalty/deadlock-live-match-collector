# Deadlock Live Match Collector 0.4.4 Preview

This Windows x64 candidate uploads once per second and reuses the upload connection. Deploy the compatible schema 3 backend before distributing it. The local build has no release approval.

## What's new

- Mid-Boss health and kills, Rift contest state, and visible Urn carry value reach the overlay.
- Urn spawn and Rejuvenator duration estimates are labeled. Bridge spawn estimates are available while per-bridge pickup verification remains open.
- The collector reports local respawn, ultimate readiness and cooldown, active buffs, and bonus counters. The backend projects the widget fields to the public overlay.
- An updated local candidate replaces a previously installed 0.4.3 executable.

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
- A successful real-match upload against the production backend and native DPI rendering acceptance are pending.
- The bundled hero list is a snapshot; while you play a hero added after it, nothing is uploaded for that match and the collector asks for a newer version.
- The executable is unsigned. Do not disable security software or ignore specific antivirus warnings.

Third-party notices are linked from the tagged source. The internal Windows ZIP remains a build and verification input; it is not a public release asset. Full build and scan evidence is linked above (90-day Actions artifact retention).
