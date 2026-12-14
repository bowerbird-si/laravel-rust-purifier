# laravel-rust-purifier guide

Independent Rust implementation of the behaviour of [`mews/purifier`](https://github.com/mewebstudio/Purifier) for sanitizing untrusted rich-text HTML. It provides allowlist profiles, CSS and URI filtering, and Laravel for Rust service integration.

Use `laravel-rust-purifier` in a Laravel for Rust application for `PurifierServiceProvider`, async `clean()` helpers and model cast wrappers, or depend on `laravel-rust-purifier-core` directly when you do not need a web framework.

> **Output context:** Sanitized output is intended for an HTML element body only. Do not interpolate it unescaped into `<script>`, `<style>`, URL fields, or HTML attribute values.

## Start here

- [Getting started](getting-started.md) — install the adapter or core crate, register `PurifierServiceProvider`, and configure your first profile.
- [Migrating from PHP](migrating-from-php.md) — map `mews/purifier` calls to Rust and review policy and encoding differences.

## Policies and integration

- [Profiles and directives](profiles-and-directives.md) — packaged profiles, `PolicySelector`, every supported directive, `clean_with_hook`, and custom elements/attributes.
- [Laravel integration and casts](laravel-and-casts.md) — `PurifierServiceProvider`, `Inject<Purifier>`, `dyn PurifierService`, async helpers, HTTP status codes and `CleanHtml*` casts.
- [Security, limits and encodings](security-and-limits.md) — output context rules, 1 MiB / 128-depth resource caps, blocked embeds, iframe regex rules and `clean_bytes`.

## Recipes and reference

- [Cookbook](cookbook.md) — compiled, test-backed recipes for wiki profiles, YouTube/custom iframes, nested JSON, policy hooks, custom elements and Laravel casts.
- [Troubleshooting](troubleshooting.md) — fixes for unknown profile fallbacks, `from_settings`, `FinalizedPolicy`, `InvalidIframePattern`, `ResourceLimit` and legacy encodings.

Community package, not affiliated with Laravel.
