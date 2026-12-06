# Laravel integration and casts

Register PurifierServiceProvider in Laravel for Rust, resolve the singleton purifier, use async helpers and apply CleanHtml model cast wrappers.

## Registering `PurifierServiceProvider`

Add `PurifierServiceProvider` in `Application::configure()`. It advertises `provides() == ["purifier"]`, sets `PurifierConfig::default()` if no `PurifierConfig` was supplied via `with_config`, registers `Purifier` and `dyn PurifierService` as singletons pointing to the same compiled instance, and eagerly compiles and validates all policies during `boot`:

```rust
use laravel::Application;
use laravel_rust_purifier::{DirectiveMap, PurifierConfig, PurifierServiceProvider};
use serde_json::json;

let mut notes = DirectiveMap::new();
notes.insert("HTML.Allowed".into(), json!("p,strong,em"));
let config = PurifierConfig::default()
    .with_profile("notes", notes)
    .with_ignore_non_strings(true);

let app = Application::configure()
    .with_config(move |sections, _| {
        sections.set(config.clone());
    })
    .with_providers(|providers| {
        providers.add(PurifierServiceProvider);
    })
    .create();
```

If any profile directive or encoding in `PurifierConfig` is invalid, application boot fails immediately rather than deferring the error to the first request.

## Resolving `Purifier` and calling helpers

Resolve the singleton in any of three ways:

1. **Route handler injection:** accept `laravel::container::Inject<Purifier>` (or resolve `dyn PurifierService`).
2. **Application or container resolution:** call `app.resolve::<Purifier>().await` (or `container.resolve::<Purifier>().await?`).
3. **Async helper functions:** inside an active request or application context, call `laravel_rust_purifier::clean(input, policy).await?` or `laravel_rust_purifier::clean_value(&value, policy).await?`.

### HTTP status code mapping

The async `clean` and `clean_value` helpers convert `PurifierError` into `laravel::Error` with explicit HTTP status codes:

| `PurifierError` variant | HTTP status | Meaning |
| --- | --- | --- |
| `ResourceLimit`, `UnstableFragment` | `422` | Submitted fragment exceeded size/depth/node limits or failed to stabilize. |
| All other variants (`MissingConfig`, `InvalidSetting`, `InvalidIframePattern`, etc.) | `500` | Application configuration or trusted policy failure. |

When calling `Purifier::clean` directly on an injected `Purifier`, you receive `Result<String, PurifierError>` so you can format your own validation response.

## Model cast wrappers (`CleanHtml`, `CleanHtmlInput`, `CleanHtmlOutput`)

The adapter provides three typed wrappers matching `mews/purifier`'s Eloquent casts. Pass `Option<PolicySelector>` to `::new(...)` (`None` selects `"default"`):

| Wrapper | `set` (write / store) | `get` (read / display) | Typical use |
| --- | --- | --- | --- |
| `CleanHtml` | Sanitizes via `clean_value` | Sanitizes via `clean_value` | Defense-in-depth cleaning on both storage and read. |
| `CleanHtmlInput` | Sanitizes via `clean_value` | Returns `&Value` unchanged | Clean once on write; serve stored HTML directly. |
| `CleanHtmlOutput` | Returns `&Value` unchanged | Sanitizes via `clean_value` | Preserve raw input in storage; sanitize on every read. |

```rust
use laravel_rust_purifier::{CleanHtml, CleanHtmlInput, CleanHtmlOutput, PolicySelector, Purifier};
use serde_json::json;

fn apply_casts(purifier: &Purifier) -> Result<(), laravel_rust_purifier::PurifierError> {
    let policy = Some(PolicySelector::Profile("notes".into()));
    let both = CleanHtml::new(policy.clone());
    let on_write = CleanHtmlInput::new(policy.clone());
    let on_read = CleanHtmlOutput::new(policy);

    let raw = json!("<p><strong>Note</strong><script>x()</script></p>");
    assert_eq!(both.set(purifier, &raw)?, "<p><strong>Note</strong></p>");
    assert_eq!(on_write.set(purifier, &raw)?, "<p><strong>Note</strong></p>");
    assert_eq!(on_write.get(&raw), &raw);
    assert_eq!(on_read.set(&raw), &raw);
    assert_eq!(on_read.get(purifier, &raw)?, "<p><strong>Note</strong></p>");
    Ok(())
}
```

## Nested JSON payloads (`clean_value`)

`purifier.clean_value(&value, selector)` recursively cleans every leaf in a `serde_json::Value` array or object while preserving object keys and key order:

- With `ignore_non_strings = false` (default), numbers, `true` (`"1"`), `false` (`""`), and `null` (`""`) are converted to strings and sanitized.
- With `PurifierConfig::default().with_ignore_non_strings(true)`, non-string scalar leaves are returned unchanged while string leaves are sanitized.
