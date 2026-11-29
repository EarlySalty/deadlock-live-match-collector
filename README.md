<div align="center">

<img src="packaging/ddc-logo.png" alt="Deutsche Deadlock Community logo" width="112">

# Deadlock Live Match Collector

**A native Windows desktop companion for the Deutsche Deadlock Community Twitch integration.**

[![CI/CD](https://github.com/EarlySalty/deadlock-live-match-collector/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/EarlySalty/deadlock-live-match-collector/actions/workflows/ci.yml)
[![Published version (including previews)](https://img.shields.io/github/v/release/EarlySalty/deadlock-live-match-collector?include_prereleases&sort=semver&label=version&color=8957e5)](https://github.com/EarlySalty/deadlock-live-match-collector/releases)
[![Windows x64](https://img.shields.io/badge/Windows-x64-0078D4)](https://github.com/EarlySalty/deadlock-live-match-collector/releases)
[![Rust](https://img.shields.io/badge/built%20with-Rust-CE412B)](https://www.rust-lang.org/)

[**All releases & downloads**](https://github.com/EarlySalty/deadlock-live-match-collector/releases) · [Setup guide (DE)](packaging/Anleitung-Direkt.md) · [Roadmap](docs/ROADMAP.md) · [Security](SECURITY.md)

</div>

## Download

**[Open the releases page →](https://github.com/EarlySalty/deadlock-live-match-collector/releases)**

Take the topmost release and download `live-match-collector.exe` from its assets. No GitHub account is needed. The version badge above always shows the newest published version, including pre-releases.

Every release page lists the SHA-256 of its EXE, a VirusTotal link for that exact file, the build and scan evidence and the command to verify its build provenance:

```powershell
Get-FileHash .\live-match-collector.exe -Algorithm SHA256
gh attestation verify live-match-collector.exe --repo EarlySalty/deadlock-live-match-collector
```

Releases are built, scanned and published automatically by the [release workflow](https://github.com/EarlySalty/deadlock-live-match-collector/actions/workflows/release.yml) when a new version lands on `main`. A published version is never replaced.

## Try it with your Twitch dashboard

1. Sign in at [deutsche-deadlock-community.de/twitch/live-collector](https://deutsche-deadlock-community.de/twitch/live-collector) with your Twitch account.
2. Under **Verbindungsschlüssel**, click **Schlüssel erstellen** and copy the key. It is shown only once.
3. Start the downloaded EXE. It installs itself for your Windows user, opens its status window and adds a tray icon. No administrator rights are needed.
4. Paste the key and save it. The first status line should change to **Verbunden · Schlüssel bestätigt**.
5. Start Deadlock and play a match. The second status line goes from **Wartet auf Deadlock** through **Mit Deadlock verbunden · kein Match** to **Live-Daten werden übertragen**, and the dashboard page shows the connection and the live values.

Closing the window keeps the collector running in the tray; right-click the tray icon to exit. Autostart is off until you turn it on. The [German setup guide](packaging/Anleitung-Direkt.md) explains every status and button.

> [!NOTE]
> Live reading against the current game build is in its first real-match test. If a status stays on **Spiel nicht lesbar** or the dashboard shows no values during a match, please open an [issue](https://github.com/EarlySalty/deadlock-live-match-collector/issues) with the version and the exact status text.

## How live data is read

> [!WARNING]
> The collector reads live match data directly from the memory of the running Deadlock process. The open-source reader [deadlock-rs](https://github.com/deadlock-plus/deadlock-rs) (MIT OR Apache-2.0) is vendored into this repository as our own code under `crates/` and compiled into the EXE; nothing is downloaded at build or run time. See [crates/VENDORED.md](crates/VENDORED.md) for the exact upstream revision and what was removed.

- The game process is opened with query and read rights only (`PROCESS_QUERY_INFORMATION | PROCESS_VM_READ`). There is no write path, no code injection, no remote thread and no hook. The packaging check rejects an EXE that contains process write or injection API names.
- The reader also sees values that are never uploaded, such as player names and Steam IDs. They stay in the collector's memory and are discarded when the sample is mapped.
- Only the fields listed in [docs/contract](docs/contract/README.md) are uploaded: the local player's own values and values every player sees on the scoreboard. Hidden enemy information (health, items, farm and damage breakdowns of other players) is removed before the upload is built.
- Missing values stay empty; the collector never estimates or invents a value. Matches that the game marks as excluded from statistics, or where that flag cannot be read, are not uploaded. When the game build changes in a way the reader does not know, the collector waits for an update instead of sending partial data.
- Reading another process's memory may conflict with the game's terms of service or anti-cheat software. Check this yourself before use; you use the collector at your own risk.

## Features

- Native Windows interface with status window and notification-area controls
- Per-user installation and in-place updates without administrator rights
- Masked connection-key input, stored in the Windows Credential Manager
- Read-only live match reader with schema-drift stop
- Upload to the Deutsche Deadlock Community backend (API v3, schema 3) over HTTPS
- Optional sign-in autostart
- Update notifications with manual installation; nothing is downloaded or run automatically

See the [roadmap](docs/ROADMAP.md) for what is still open.

## Security & build integrity

[![Release workflow](https://github.com/EarlySalty/deadlock-live-match-collector/actions/workflows/release.yml/badge.svg)](https://github.com/EarlySalty/deadlock-live-match-collector/actions/workflows/release.yml)

A release is published only after all gates pass for the exact file: reproducible Windows builds, ClamAV, VirusTotal, RustSec, Gitleaks, dependency verification and GitHub build attestations. The scan results on a release page are a snapshot for that file, not a guarantee of safety. The executable is unsigned; never disable endpoint protection or ignore a specific warning.

See [security and privacy](SECURITY.md) and [release verification](docs/release-security.md).

## Development & documentation

The project is written in Rust. Live data comes from the vendored deadlock-rs reader crates in `crates/`, which are workspace members built from this repository; `Cargo.lock` contains no git source.

| Resource | Contents |
| --- | --- |
| [Roadmap](docs/ROADMAP.md) | Remaining work and production prerequisites |
| [API contract](docs/contract/README.md) | API v3 / upload schema 3 and synthetic test vectors |
| [Development history](docs/archive/development-history.md) | Technical design, historical changes and validation plans |
| [CI/CD](https://github.com/EarlySalty/deadlock-live-match-collector/actions) | Build, tests and release evidence |

To run the local Rust checks with the pinned toolchain:

```sh
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets --all-features -- -D warnings
cargo test --locked --workspace --all-targets
cargo test --locked --workspace --all-targets --all-features
```

## Community

[Deutsche Deadlock Community](https://deutsche-deadlock-community.de/) · [Issues](https://github.com/EarlySalty/deadlock-live-match-collector/issues) · [Discussions](https://github.com/EarlySalty/deadlock-live-match-collector/discussions)

For bug reports, include the version, Windows version and relevant non-sensitive details. Do not share connection keys, personal data or memory dumps.

## Licensing

The source is publicly visible; no open-source license has been granted for the collector's own code. Third-party notices accompany historical ZIP releases; future EXE-only releases link the matching notices archive in tagged source. See [Security](SECURITY.md) for distribution and usage limits.
