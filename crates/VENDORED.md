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

Only removals and the three local changes listed below; no reading logic was rewritten.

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
- `deadlock-reader`: the tests `overridden_class_names_stay_pinned` and `overrides_stick`
  build their `Tunables` with struct update syntax instead of a clippy `allow`.

## Refreshing

`assets/heroes.json` is a per-game-version snapshot. The collector embeds it with `include_str!` and parses it through `HeroCatalog::from_json`, so a broken snapshot is reported as an outdated source instead of a panic. A new hero that is not in it is
uploaded without a hero name (the collector never invents one). To refresh it, or to move
to a newer upstream revision, copy the crates again from the chosen upstream revision,
repeat the removals above, update the revision here and regenerate
`packaging/third-party-notices.zip` with `python3 packaging/release_assets.py
write-notices <package zip>`.
