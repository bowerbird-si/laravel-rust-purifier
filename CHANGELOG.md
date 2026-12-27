# Changelog

All notable changes to this package. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow the package standards'
versioning rules: while the version is `0.x`, a minor release may break, a patch never does.

## [Unreleased]

## [0.5.0] - 2026-12-27

Requires `laravel-rust` 0.7 (was 0.5).

### Changed

- **Breaking:** requires `laravel-rust` 0.7 (was 0.5).

### Migration from 0.4

Update your dependencies in `Cargo.toml`.

Before:

```toml
[dependencies]
laravel-rust = "0.5"
laravel-rust-purifier = "0.4"
```

After:

```toml
[dependencies]
laravel-rust = "0.7"
laravel-rust-purifier = "0.5"
```

If you use only `laravel-rust-purifier-core`, update it to `"0.5"`. The core crate remains independent of Laravel.

## [0.4.0] - 2026-12-22

Requires `laravel-rust` 0.5 (was 0.4).

### Changed

- **Breaking:** requires `laravel-rust` 0.5 (was 0.4).

### Added

- A Discord community badge, a "Questions and help" contact in the issue chooser and `SUPPORT.md`.
- `LICENSES/MIT.txt`, at the root and in `crates/core/`. From kit `v0.3.24` on, `oss-check` requires the MIT licence text next to the upstream's MIT notice, because the port is recorded as `MIT AND LGPL-2.1-or-later` in `parity.toml`. The crates' `include` lists are unchanged, so the files are not packaged.

### Fixed

- The docs site's install command names the current version.

### Migration from 0.3

Update your dependencies in `Cargo.toml`.

Before:

```toml
[dependencies]
laravel-rust = "0.4"
laravel-rust-purifier = "0.3"
```

After:

```toml
[dependencies]
laravel-rust = "0.5"
laravel-rust-purifier = "0.4"
```

If you use only `laravel-rust-purifier-core`, update it to `"0.4"`. The core crate remains independent of Laravel.

## [0.3.1] - 2026-12-22

### Added

- `ResourceLimits` (re-exported from both `laravel-rust-purifier-core` and `laravel-rust-purifier`)
  with builder methods and getters for explicit sanitizer budgets (`max_bytes`, `max_nodes`,
  `max_markup`, `max_tag_attrs`, `max_total_attrs`, and `max_depth`). Defaults are unchanged.
- `PurifierConfig::with_resource_limits` and `PurifierConfig::resource_limits`,
  `Policy::with_resource_limits` and `Policy::resource_limits`, and `Purifier::resource_limits`.

## [0.3.0] - 2026-12-17

Requires `laravel-rust` 0.4 (was 0.3).

### Changed

- **Breaking:** requires `laravel-rust` 0.4 (was 0.3).

### Migration from 0.2

Update your dependencies in `Cargo.toml`.

Before:

```toml
[dependencies]
laravel-rust = "0.3"
laravel-rust-purifier = "0.2"
```

After:

```toml
[dependencies]
laravel-rust = "0.4"
laravel-rust-purifier = "0.3"
```

If you use only `laravel-rust-purifier-core`, update it to `"0.3"`. The core crate remains independent of Laravel.

## [0.2.1] - 2026-12-14

### Added

- `Purifier::has_profile` checks whether a named profile is configured in both the core and Laravel crates.

## [0.2.0] - 2026-12-11

Requires `laravel-rust` 0.3 (was 0.2).

### Changed

- **Breaking:** requires `laravel-rust` 0.3 (was 0.2).

### Migration from 0.1

Update both dependencies in your application's `Cargo.toml`.

Before

```toml
[dependencies]
laravel-rust = "0.2"
laravel-rust-purifier = "0.1"
```

After

```toml
[dependencies]
laravel-rust = "0.3"
laravel-rust-purifier = "0.2"
```

If you use the framework-free `laravel-rust-purifier-core` directly, change its version to
`"0.2"`. It still does not require the framework.

## [0.1.0] - 2026-12-06

### Added

- The package scaffold.
- Independent HTML fragment purification with named policies, CSS and URI validation,
  a Laravel service provider, and input and output casts.
- Rust tests against the 87 frozen PHP observations, with native expectations
  for documented differences.
- implement independent HTML sanitizer and Laravel adapter

### Fixed

- reject unrepresentable raw-text legacy encoding fallback in clean_bytes
- enforce legacy encoding round-trip, parser budgets, hook ordering and parity accuracy
