# Getting started

Install laravel-rust-purifier, register PurifierServiceProvider in Laravel for Rust, and clean untrusted HTML fragments with typed profiles.

## Choose a crate

| Crate | Purpose | Framework dependency |
| --- | --- | --- |
| `laravel-rust-purifier` | `PurifierServiceProvider`, `Purifier`, `PurifierService`, async `clean` / `clean_value`, `CleanHtml` / `CleanHtmlInput` / `CleanHtmlOutput`, plus core re-exports. | `laravel-rust` 0.2 |
| `laravel-rust-purifier-core` | Standalone `Purifier`, `PurifierConfig`, `Policy`, `PolicySelector`, `PolicyEditor`, `DirectiveMap` and `PurifierError` (`#![forbid(unsafe_code)]`). | None |

Install the Laravel adapter from crates.io:

```sh
cargo add laravel-rust-purifier
```

Or add it to `Cargo.toml`:

```toml
[dependencies]
laravel-rust-purifier = "0.1"
```

Without Laravel, install the standalone core crate instead:

```sh
cargo add laravel-rust-purifier-core
```

## Quick start (standalone)

```rust
use laravel_rust_purifier::{Purifier, PurifierConfig, PurifierError};

fn main() -> Result<(), PurifierError> {
    let purifier = Purifier::new(Some(PurifierConfig::default()))?;
    let html = purifier.clean("<strong>Field notes</strong>", None)?;
    assert_eq!(html, "<p><strong>Field notes</strong></p>");
    Ok(())
}
```

CI builds and runs this snippet in [quickstart.rs](../crates/laravel-rust-purifier/examples/quickstart.rs).

## Register in Laravel for Rust

Register `PurifierServiceProvider` in `Application::configure()`. The provider installs `PurifierConfig::default()` if you have not set a custom `PurifierConfig` in `with_config`, binds `Purifier` and `dyn PurifierService` as singletons, and compiles all configured profiles at boot:

```rust
use laravel::Application;
use laravel_rust_purifier::PurifierServiceProvider;

let app = Application::configure().with_providers(|providers| {
    providers.add(PurifierServiceProvider);
});
```

Inside a request or active application scope, call `laravel_rust_purifier::clean` or inject `Inject<Purifier>`:

```rust
let html = laravel_rust_purifier::clean("<strong>Field notes</strong>", None).await?;
assert_eq!(html, "<p><strong>Field notes</strong></p>");
```

## Add a custom profile

Use `PurifierConfig::with_profile` to add or replace a single named profile while keeping the packaged `default`, `test` and `youtube` profiles intact. Keep profile names, directives, regexes and custom definitions under application control:

```rust
use laravel_rust_purifier::{DirectiveMap, PolicySelector, PurifierConfig};
use serde_json::json;

let mut wiki = DirectiveMap::new();
wiki.insert("HTML.Allowed".into(), json!("h2,p,pre,code,table,tr,td,a[href]"));
let config = PurifierConfig::default().with_profile("wiki", wiki);

let app = app.with_config(move |sections, _| {
    sections.set(config.clone());
});
let wiki_policy = PolicySelector::Profile("wiki".into());
```

Pass `Some(&wiki_policy)` to `clean`. Note two important selector rules:

- Passing `None`, `Some(&PolicySelector::Default)`, or an empty `PolicySelector::Inline` map selects the application's `"default"` profile.
- Passing an **unknown** `PolicySelector::Profile("missing")` name uses the engine defaults (which differ from the curated `"default"` profile). Validate profile names at your application boundary.

## Output context and error handling

- Sanitized output is safe for insertion into an HTML element body, not into `<script>`, `<style>`, URL fields, or attribute values without context-appropriate escaping.
- Use `clean_bytes` when you must accept and emit an explicitly configured ASCII-compatible legacy encoding; `clean` always takes and returns UTF-8.
- Purification returns `Err(PurifierError::ResourceLimit)` or `Err(PurifierError::UnstableFragment)` when limits are exceeded. Reject the request and never fall back to rendering the original unsanitized input.

## Next steps

- [Profiles and directives](profiles-and-directives.md) — every directive, packaged profile, policy hook and custom element/attribute rule.
- [Laravel integration and casts](laravel-and-casts.md) — container resolution, HTTP error codes and `CleanHtml*` casts.
- [Security, limits and encodings](security-and-limits.md) — resource limits, blocked embeds, iframe rules and `clean_bytes`.
- [Cookbook](cookbook.md) — compiled recipes for common sanitization workflows.
- [Troubleshooting](troubleshooting.md) — diagnosing `FinalizedPolicy`, `InvalidIframePattern`, `ResourceLimit` and encoding errors.
