# Development roadmap

## Desktop preview v0.3.0 (published, live runtime blocked)

The [public desktop preview](https://github.com/EarlySalty/deadlock-live-match-collector/releases/tag/v0.3.0) is available for isolated evaluation. Its release workflow and exact-file security gates passed. Live match collection and production deployment remain blocked.

- Collector-owned game model, source trait and API v3/schema 3 contract.
- Automated checks: Rust default/all features, contract and packaging regressions, graph/SBOM, RustSec, Gitleaks, workflow lint, Windows x64 PE and two clean builds, ClamAV. See actual run evidence; configuration alone is not a passing result.
- Owner decision pending for licensing of own code. Public source visibility is not an open-source license; retain third-party notices.

## Version 0.4.0 (in development on main)

- Live data from the vendored deadlock-rs reader (`crates/`, revision in `crates/VENDORED.md`), attached read-only to the running game.
- Mapping to schema 3 in `src/reader_source.rs`: enemy rows keep only scoreboard values, sides are relative to the single playing local player, missing values stay empty, schema drift stops the upload.
- Desktop status shows game closed, attaching, attach failed, attached without match, in match, uploading and backend errors.

## Required before real live operation

1. Verify attach and every mapped field against the current game build in a real match, and refresh `crates/deadlock-data/assets/heroes.json` and the vendored revision when the game changes.
2. Test the adapter, Windows console/TLS/transport, real match transitions and actual backend/bot consumer in an isolated authorized environment; verify retention, replay, rotation and access boundaries.
3. Independently reproduce the build with documented/pinned native toolchain inputs; retain actual AV evidence and investigate historical findings. Evaluate legitimate signing. Keep the existing GitHub-hosted release gates and exact-file submission scope; no scanner bypass.
4. Obtain explicit production approval for source permission, distribution rights, privacy, backend deployment and stable release. The v0.3.0 desktop-preview exception is not production authorization.

No date for production operation is asserted.
