# Deadlock live match collector

A Windows x64 console application intended to send a minimal live snapshot to the Deutsche Deadlock Community Twitch overlay. This repository is preparing its first public release; the v3 contract below is a development candidate, not a claim that the current source tree, backend or downloadable release is ready. The complete runtime and release tooling must be integrated and verified before use.

[Setup instructions in German](packaging/Anleitung.txt) · [Versioned API contract and synthetic test vectors](docs/contract/README.md)

## Memory reader and fair play

The collector uses a pinned read-only game-process memory reader. It does not modify the game, automate play, or intentionally provide hidden opponent information. Reading process memory can nevertheless be restricted by game, anti-cheat or tournament rules. Read-only access is not a guarantee of permission or safety from sanctions. Do not use it in real games until the applicable Valve, event and fair-play rules have been checked and the intended use is authorized. See the pinned reader in [Cargo.toml](Cargo.toml).

## Beim ersten Start unter Windows

Windows kann „Der Computer wurde durch Windows geschützt“ anzeigen. Der Collector hat keine Windows-Codesignatur. Vergleiche vor dem Start die SHA-256-Prüfsumme der ZIP mit `SHA256SUMS` aus demselben Release. Stimmen die Werte überein und vertraust du der Quelle, kannst du den Start bestätigen, sofern Windows diese Möglichkeit anbietet. [Microsoft: SmartScreen-App-Reputation](https://learn.microsoft.com/windows/apps/package-and-deploy/smartscreen-reputation)

Meldet dein Virenscanner eine konkrete Bedrohung oder stellt die EXE unter Quarantäne, lass sie dort. Melde Erkennungsname, Collector-Version und SHA-256-Prüfsumme der EXE im [Issue-Tracker](https://github.com/EarlySalty/deadlock-live-match-collector/issues). Gib niemals den Kanalschlüssel weiter.

## Intended v3 data flow

The collector checks the running game, local player and source eligibility. It sends only the local hero and observed game time, optional observed pause and game-reported Mid-Boss state in normal mode (no estimated spawn times). The API v3 upload schema 2 adds a random per-process writer identifier and ordering counters for replay defense. The real match ID remains volatile and local, not on the wire. No score, souls, player rows, third-party details, team data, game mode, loadouts, structures, other objective data, names, account IDs or raw memory are sent under this contract.

Example synthetic upload (not a real match):
```json
{"schema_version":2,"writer_id":"123e4567-e89b-42d3-a456-426614174000","sequence":1,"match_epoch":1,"hero":"Infernus","game_seconds":60,"paused":false,"midboss":{"present":false,"source":"game","next_spawn_in_seconds":90}}
```

The endpoint is HTTPS POST `/twitch/api/v3/live-match`, at most 2048 encoded UTF-8 bytes including JSON escaping. No v2 upload fallback. The channel key (`dlm_` plus 64 ASCII hexadecimal characters) is entered without echo and passed only in the Authorization header. Never paste it into OBS, reports or URLs. The first accepted writer binds the key; after restarting the collector, rotate the key in the dashboard before sending again. Ctrl+C stops sending. A 204 acknowledgment is not proof of a live display. Temporary failures require bounded backoff and fresh observations, not queued resends; a rejected key or writer conflict requires user intervention. The final integrated client must be checked for these behaviors.

## Public visibility and privacy

Anyone who knows the Twitch channel name can query the public overlay data at `GET /twitch/api/v2/public/live-match?streamer=...`; the URL is not a secret. The intended projection is limited to hero, game time, pause, Mid-Boss, status and server receipt time. These values may be linked to a streamer and correlated with public match or stream data. They are not anonymous. The authenticated dashboard status endpoint is scoped to its own channel and returns only status.

The community service operator handles the channel association and the latest snapshot; internal writer identifiers and ordering metadata support replay defense. The candidate's 12-second display window is not a storage/deletion promise. A long unchanged pause can disappear from the overlay; a pause toggle alone does not refresh the display and the collector must not invent a heartbeat. The local technical target closes an epoch at 60 seconds without a fresh observation and removes the snapshot through periodic cleanup; it is not an actual production retention guarantee. Rotation/revocation and purge behavior, actual deletion deadlines, operator access, logs, backups and restore must be verified. No final privacy notice or retention period is asserted here; an approved notice and technical enforcement are prerequisites for release.

## Verify a download

Once an approved release exists, obtain the ZIP, `SHA256SUMS` and `clamav-report.txt` from that same release. The report records the extracted executable's SHA-256, scan result and signature database information. A matching checksum or clean scan is not a guarantee of safety.

For a release ZIP, substitute the actual version in these commands:
```powershell
Get-FileHash .\live-match-collector-<version>-win64.zip -Algorithm SHA256
gh attestation verify .\live-match-collector-<version>-win64.zip --repo EarlySalty/deadlock-live-match-collector
```

## Build and review

Use the pinned Rust toolchain and Windows x64 MSVC build tools for a native build:
```powershell
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked --release
```
The Windows release workflow cross-compiles the GNU target and bundles setup instructions and dependency notices. See [release workflow](.github/workflows/release.yml) and [packaging script](packaging/package-win64.sh). Third-party licenses do not grant a blanket license for the collector itself; first-party rights and redistribution terms must be resolved before publication.

## Release checklist (all required before publication)

- Integrate the minimized client, independent contract and backend; compare exact schema/vector fingerprints and the deployed revision; verify no legacy route fallback or excluded fields. Complete backend Rust tests and frontend typecheck/build.
- In an authorized isolated environment, test authenticated HEAD/POST, missing/invalid/revoked keys, cross-channel authorization, status/projection allowlists, replay, concurrent writes/rotation, body limits, rate limits and timeouts. Confirm data minimization and tested deletion, log/backup/restore behavior; obtain approved privacy notice.
- Only after separately authorized deployment, verify actual endpoint, revision and overlay. The unauthenticated preflight uses this synthetically valid v3 body and must return exactly 401 (not 404, 410 or another status):
```sh
curl --disable --silent --show-error --output /dev/null --write-out '%{http_code}\n' \
  --connect-timeout 5 --max-time 10 --request POST \
  --header 'Content-Type: application/json' \
  --data-binary '{"schema_version":2,"writer_id":"123e4567-e89b-42d3-a456-426614174000","sequence":1,"match_epoch":1,"hero":"Infernus","game_seconds":42}' \
  https://deutsche-deadlock-community.de/twitch/api/v3/live-match
```
  No Authorization and no redirects. A 401 demonstrates routing/auth rejection only; it cannot establish authenticated ingestion, schema compatibility or a live display.
- Verify Windows x64 execution, console prompt/hidden input, panic/exit, attach/detach/restart/rotation, real allowed game-source behavior, pause/frozen source and reconnect; review current Valve, tournament and fair-play rules separately before real-game testing.
- Complete a documented 24-hour soak with rate-limit and network/DB outage scenarios, no stale reanimation, no payload/key logging; rehearse rollback and restore (including old data and revoked key protection).
- Verify license rights and all bundled notices. Require independent review and the prescribed integration approval, protected main and controlled tag authorization, exact successful CI for the candidate SHA and the verified release environment. Check Windows package, checksum, scanner report and build attestation against that SHA. The manual workflow creates only a draft; inspect draft artifacts and obtain separate final publication approval.
