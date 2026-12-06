# Troubleshooting

Common fixes for unknown profile fallbacks, from_settings overrides, FinalizedPolicy, InvalidIframePattern, custom elements and encoding errors.

## `PurifierError` reference

| Variant | Cause | Fix |
| --- | --- | --- |
| `MissingConfig` | Async `clean()` called outside an application with `PurifierServiceProvider`, or `Purifier::new(None)` | Register `PurifierServiceProvider`, pass `Some(PurifierConfig::default())`, or inject `Inject<Purifier>` |
| `InvalidSetting(key)` | Directive or config key has an unsupported type or value | Check the named key in [Profiles and directives](profiles-and-directives.md) |
| `InvalidIframePattern` | `URI.SafeIframeRegexp` is unanchored, invalid Rust regex syntax, or exceeds regex limits | Anchor with `^` or `\A` and keep the expression concise |
| `UnsupportedEncoding` | Configured encoding is not an ASCII-compatible `encoding_rs` label (or input bytes fail strict decode) | Use UTF-8 (`clean`) or a supported ASCII-compatible encoding in `clean_bytes` |
| `UnrepresentableOutput` | Sanitized output cannot round-trip losslessly into the configured legacy encoding | Prefer UTF-8 or reject the input rather than substituting replacement characters |
| `FinalizedPolicy` | `clean_with_hook` tried to mutate directives while `finalize = true` | Set `PurifierConfig::default().with_finalize(false)` |
| `ResourceLimit` | Input/output exceeded 1 MiB, nesting exceeded 128 levels, or DOM/JSON counts exceeded bounds | Reject with HTTP 422; never fall back to rendering unsanitized input |
| `UnstableFragment` | Sanitized HTML did not stabilize within the pass limit | Reject the malformed fragment rather than returning raw input |
| `HookRejected` | Application-supplied policy hook returned an error | Inspect your hook validation logic |

## Unknown profile name allows unexpected tags

**Symptom:** Passing `PolicySelector::Profile("wiki".into())` before registering `"wiki"` allows tags such as `<h2>` or `<table>` that the curated `"default"` profile strips.

**Cause:** Matching `mews/purifier` behavior, an unknown profile name compiles against **engine defaults**, not the curated `"default"` profile.

**Fix:** Define every profile via `PurifierConfig::with_profile`, and map untrusted user input through a fixed enum or allowlist before constructing `PolicySelector::Profile`.

## `PurifierConfig::from_settings` removes the `default`, `test` or `youtube` profiles

**Symptom:** After loading a JSON config with `PurifierConfig::from_settings(Some(&json!({"settings": {"wiki": ...}})))`, calling `clean(..., None)` or `Profile("youtube")` no longer applies the packaged profiles.

**Cause:** Supplying a `settings` object in `from_settings` replaces all packaged profiles and custom definitions.

**Fix:** Use `PurifierConfig::default().with_profile("wiki", directives)` to keep the packaged profiles, or declare `"default"` explicitly inside `settings`.

## `clean_with_hook` returns `PurifierError::FinalizedPolicy` or ignores the hook

**Symptom:** Calling `editor.set(...)` returns `Err(PurifierError::FinalizedPolicy)`, or the closure never runs at all.

**Cause:** Three separate rules govern hooks:
1. `PurifierConfig::default()` sets `finalize = true`, which blocks directive mutations inside hooks.
2. Passing `None` as the selector skips the hook.
3. Passing a JSON array or object skips the hook (hooks apply only to scalar `Value` calls).

**Fix:** Call `PurifierConfig::default().with_finalize(false)`, pass an explicit selector such as `Some(&PolicySelector::Default)`, and pass a scalar `Value`.

## `URI.SafeIframeRegexp` fails with `PurifierError::InvalidIframePattern`

**Symptom:** Compiling a policy with `HTML.SafeIframe = true` and a custom `URI.SafeIframeRegexp` returns `Err(PurifierError::InvalidIframePattern)`.

**Cause:** Iframe patterns must be anchored at the start (`^` or `\A`), use valid Rust `regex` syntax (optional `%...%` delimiters are stripped), stay within 4,096 bytes, and fit within the compiled regex/DFA size budget.

**Fix:** Anchor the pattern explicitly, for example `r"^https://player\.example\.test/embed/"`.

## Custom element or `data-*` attribute is stripped despite being registered

**Symptom:** A custom element or `data-*` attribute registered in `custom_elements` / `custom_attributes` still disappears from sanitized output.

**Cause:** Registering a definition makes it eligible, but an active `HTML.Allowed` (or `HTML.AllowedElements` / `HTML.AllowedAttributes`) allowlist still filters out tags and attributes not listed there. Also, custom elements missing a required attribute are dropped, and custom element names must be lowercase ASCII containing a hyphen.

**Fix:** Register the custom element/attribute AND include it in `HTML.Allowed` (for example `"note-callout[tone|data-revision],p"`).

## Plain text is wrapped in `<p>...</p>`

**Symptom:** `purifier.clean("<strong>Field notes</strong>", None)?` returns `"<p><strong>Field notes</strong></p>"`.

**Cause:** The curated `"default"` profile enables `AutoFormat.AutoParagraph = true`.

**Fix:** Set `"AutoFormat.AutoParagraph": false` in your profile or inline directive map when you want inline HTML fragments without paragraph wrapping.

## `PurifierError::ResourceLimit` on large or deeply nested HTML

**Symptom:** Cleaning a large document or deeply nested DOM/JSON payload returns `Err(PurifierError::ResourceLimit)` (or HTTP `422` from async `clean()`).

**Cause:** The purifier enforces 1 MiB byte budgets, 128-level nesting depth, and bounded tree node and attribute counts.

**Fix:** Reject oversized submissions with a validation error (422). Never catch `ResourceLimit` and fall back to rendering the original unsanitized HTML.

## `clean_bytes` returns `UnrepresentableOutput` or `UnsupportedEncoding`

**Symptom:** `clean_bytes` fails with `PurifierError::UnrepresentableOutput` or `PurifierError::UnsupportedEncoding`.

**Cause:** `UnsupportedEncoding` occurs when the configured encoding is not an ASCII-compatible `encoding_rs` label (or is `ISO-2022-JP`), or when legacy input bytes fail strict decoding. `UnrepresentableOutput` occurs when sanitized characters (such as C1 controls or non-representable characters inside raw-text elements like an allowed `<iframe>`) cannot round-trip losslessly in the configured legacy encoding.

**Fix:** Prefer UTF-8 (`clean(&str, ...)`) whenever possible. When legacy byte output is required, handle `UnrepresentableOutput` as a rejected input rather than substituting replacement characters.

## Async `laravel_rust_purifier::clean()` fails with `MissingConfig`

**Symptom:** Calling `laravel_rust_purifier::clean(...)` in a unit test or background task outside a Laravel request fails with `missing purifier configuration`.

**Cause:** The async helper resolves `Purifier` from `laravel::context::Context::current()`.

**Fix:** Run inside a Laravel application/request context with `PurifierServiceProvider` registered, inject `Inject<Purifier>`, resolve `app.resolve::<Purifier>().await`, or construct `Purifier::new(Some(PurifierConfig::default()))?` directly.
