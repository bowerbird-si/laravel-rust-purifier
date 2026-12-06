# Changelog

All notable changes to this package. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow the package standards'
versioning rules: while the version is `0.x`, a minor release may break, a patch never does.

## [Unreleased]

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
