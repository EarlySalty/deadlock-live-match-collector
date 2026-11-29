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

Only removals and the local changes listed below; no reading logic was rewritten.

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

## Refreshing

`assets/heroes.json` is a per-game-version snapshot. The collector embeds it with `include_str!` and parses it through `HeroCatalog::from_json`, so a broken snapshot is reported as an outdated source instead of a panic. A new hero that is not in it is
uploaded without a hero name (the collector never invents one). To refresh it, or to move
to a newer upstream revision, copy the crates again from the chosen upstream revision,
repeat the removals above, update the revision here and regenerate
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
