# Vendored deadlock-rs crates

The four crates in this directory are copies of crates from the upstream workspace
<https://github.com/deadlock-plus/deadlock-rs>, licensed `MIT OR Apache-2.0`. Each crate
directory keeps the upstream `LICENSE-MIT` and `LICENSE-APACHE` files unchanged.

- Upstream revision: `8b408b9103a022e7bac620bfa4916778b8fdfaa1` (upstream `main` on
  2026-11-29; no newer commit existed).
- Copied crates: `deadlock-core`, `deadlock-memory`, `deadlock-reader`, `deadlock-data`.
- Nothing is fetched from git at build time. The crates are workspace path members and
  `Cargo.lock` contains no git source.

## What was trimmed

Removals, plus the local changes listed here and under "Local logic changes".

- Workspace: the upstream workspace manifest, apps (`dlrs`, overlay) and every crate the
  reader path does not need (`deadlock-events`, `deadlock-walker`, `deadlock-replay`,
  `source2` and the git dependencies `valveprotos` and `haste_core`) are not copied.
  The upstream workspace lints are written into each vendored crate's own `[lints]`
  table, and `clippy.toml` and `rustfmt.toml` sit in this directory.
- `deadlock-reader`: removed modules `events`, `watcher` (feature `events`) and `steam`
  (local Steam account lookup from the registry), the features `events`, `positions`
  and `modifiers` together with every item gated on them, the `Error::Watcher` and
  `Error::SteamRegistryUnreadable` variants, the registry `windows-sys` dependency, the
  `examples/` and `tools/` directories, and the README rows for the removed modules.
  Without `positions` the reader cannot expose world coordinates at all. The
  `readme_modules` test threshold was lowered from 15 to 12 modules to match.
- `deadlock-data`: kept only `error`, `heroes`, `names` and `source` with the bundled
  hero snapshot `assets/heroes.json`. Removed `items` (and `assets/items.json`), `ranks`,
  `resolve`, `api`, `art`, `install`, `localization`, `map`, `vdata`, the features
  `client`, `vpk`, `art` and `online` with every item gated on them, `examples/` and
  `tests/`. The crate header documentation was shortened to describe what is left.
  No VPK reader, no `source2` and no network client are compiled.
- `deadlock-core`: removed the upstream `tests/workspace_hygiene.rs`, which checks files
  of the upstream workspace that are not copied.
- `deadlock-memory`: `Process::open` is private, so the Windows backend can only open the
  game through `attach` with `ACCESS_READ`, and a test pins that mask to `0x410`. Its
  `mock` feature stays off for the shipped binary and is only switched on through
  dev-dependencies for tests.
- `deadlock-memory`: the collector ships only for Windows, so the Linux (`linux.rs`,
  `process_vm_readv`) and macOS (`macos.rs`, Mach task port) backends, their `libc`
  dependency and the Linux/macOS branches of `attach_process` and `Reader::attach` were
  removed. `attach`, `procmaps` and `mock` stay because the Linux test build uses them;
  on other platforms the supervisor reports `Unsupported` and tests drive the reader
  through `Reader::with_memory` over `MockMemory`.
- All plain `//` and `/* */` code comments were stripped from the vendored crates to
  follow the repository rule against code comments; doc comments stay. The safety
  arguments of the Windows backend moved into doc comments on small named helpers in
  `process.rs` (`read_remote`, `query_region`, `close_owned_handle`, `empty_*_entry`,
  the `Snapshot` walk methods), the partial-copy clamp and the scan progress guard became
  the tested functions `usable_partial_bytes` and `next_scan_address`, and the clippy
  lint `undocumented_unsafe_blocks`, which only accepts `// SAFETY:` comments, was
  dropped from each crate's `[lints]` table.
- `deadlock-reader`: the tests `overridden_class_names_stay_pinned` and `overrides_stick`
  build their `Tunables` with struct update syntax instead of a clippy `allow`.

## Local logic changes

These change what the reader reports, not only what is compiled. Each one has to be
reapplied after a refresh.

- `deadlock-reader` `Drift::MissingField { class, field }` (`drift.rs`): a field the
  reader needs that has neither a schema offset nor a baked fallback. It is counted as
  drift, so the collector reports an outdated reader instead of a default value. The
  doc comments of `Drift::is_corrupting` and `Reader` were adjusted to name it.
- `deadlock-reader` `snapshot/mod.rs`: `PAUSE_FIELDS` lists `m_bGamePaused`,
  `m_bServerPaused`, `m_nPauseStartTick` and `m_nTotalPausedTicks`, and
  `note_missing_fields` records a `Drift::MissingField` for each one the schema cannot
  place, on every `LiveSnapshot::build`.
- `deadlock-reader` `snapshot/clock.rs`: `PauseState::is_paused` was replaced by
  `PauseState::paused() -> Option<bool>`, which is `Some(true)` when any read signal says
  paused, `Some(false)` only when all three were read and none does, and `None`
  otherwise. `PauseState::ever_paused` returns `Option<bool>` and is `None` without
  `m_nTotalPausedTicks`. `MatchClock::playing_seconds` (and so `display` and the
  timers' `match_time`) is `None` when `m_nTotalPausedTicks` is unknown instead of
  counting unknown paused time as zero. `LiveSnapshot::paused` follows `paused()`;
  `LAYOUT.md` and `README.md` describe the new semantics.
- `deadlock-reader` `fields.rs` and `schema-fields.json`: rows for
  `C_CitadelGameRules::m_bGamePaused`, `m_nPauseStartTick` and `m_nTotalPausedTicks`
  (no fallback), so the schema check covers every pause field. The
  `schema_fields_json` test no longer names a row count.
- `deadlock-reader` `supervise.rs`: `detach` keeps the retry gate closed instead of
  clearing it, and `attach_gate` doubles the retry interval per give-up and per failed
  attach of any kind other than "the game is not running", at most
  `MAX_BACKOFF_DOUBLINGS` times, until a read succeeds. `ProcessNotFound` resets it.
  `ModuleNotFound` and `ProcessGone` while the game is still loading count as "not
  running yet" for up to `STARTING_PATIENCE` attempts in a row, without backoff, and
  only then as a failed attach.
- `deadlock-memory` `process.rs`: `next_scan_address` uses a checked add, so a region
  end past `u64::MAX` ends the scan.
- `deadlock-reader` `cache.rs`, `timers.rs`, `supervise.rs`: test and doc durations are
  derived from `DEFAULT_REFRESH` and `DEFAULT_RETRY_INTERVAL` or named test constants
  instead of literals.
- `deadlock-memory`, `deadlock-reader`: the Windows-only doctests are wrapped in
  `#[cfg(windows)] fn main` so they compile on every host.

Every other field without a fallback row stays `Option` through to the collector's
sample: team sums carry `complete`, timers keep `None`, and nothing is folded into a
definite default, so only the pause and clock fields are promoted to drift.

## Refreshing

`assets/heroes.json` is a per-game-version snapshot. The collector embeds it with `include_str!` and parses it through `HeroCatalog::from_json`, so a broken snapshot is reported as an outdated source instead of a panic. While the local player's hero is not in it, nothing is
uploaded for that match and the collector shows that it needs an update (the collector
never invents a name). To refresh it, or to move to a newer upstream revision, copy the
crates again from the chosen upstream revision, repeat the removals above, reapply every
change under "Local logic changes", update the revision here and regenerate
`packaging/third-party-notices.zip` with `python3 packaging/release_assets.py
write-notices <package zip>`.

## Configuration notes

The TOML files carry no comments; their reasons live here.

- `clippy.toml` lists product and vendor names that `doc_markdown` would mistake for code
  items. They are names, not linkable items, so they stay unquoted. Its `msrv` is kept in
  step with `workspace.package.rust-version`, so `incompatible_msrv` catches a too-new API
  at edit time.
- `rustfmt.toml` pins `newline_style = "Unix"` because the default infers the ending per
  file and lets CRLF and LF coexist. The std, external, crate import grouping is
  convention only: `group_imports` and `imports_granularity` are nightly-only.
- Each crate's `[package.metadata.docs.rs]` sets `all-features` and several targets
  because docs.rs builds Linux with default features, which would hide the Windows-only
  items and the optional modules.
- `deadlock-data`'s `bundled` feature gates the `include_str!` of `assets/*.json`, about
  205 KB of the compiled binary.
- `deadlock-memory` depends on itself with `mock` as a dev-dependency because
  `#[cfg(test)]` covers unit tests but not `tests/`, which link the library as an ordinary
  dependency. Its `serde` feature derives `Serialize` on `Module` and `Region`; `mock`
  enables `mock::MockMemory`, a fake address space for tests, and is off by default so it
  never ships in release builds.
- `deadlock-reader` takes `serde_json` as an unconditional dev-dependency because
  dev-dependencies cannot be feature-gated, and enables `deadlock-memory/mock` there
  because that is the only way to turn the mock on for its tests without shipping it.
