# Security, limits and encodings

Understand the HTML body output contract, resource budgets, blocked embeds, iframe and URI guardrails, and round-trip legacy byte encoding.

## HTML body output contract

Output from `clean`, `clean_value` and `clean_bytes` is sanitized for insertion into an **HTML element body** (for example, inside `<div>...</div>` or `<article>...</article>`).

Do not interpolate purified output raw into:

- `<script>` blocks or inline JavaScript event handlers
- `<style>` blocks
- URL attributes (`href`, `src`) or CSS values
- Unquoted or quoted HTML attribute values without HTML attribute escaping

## Resource budgets and fail-closed handling

Every sanitization pass enforces explicit bounds to prevent memory exhaustion, stack overflows and parser abuse. Defaults remain conservative and can be adjusted per instance with `ResourceLimits`:

| Budget | Default | Ceiling | Scope | Error returned |
| --- | --- | --- | --- | --- |
| Fragment / payload bytes (`max_bytes`) | 1 MiB (`1_048_576`) | 64 MiB (`67_108_864`) | Input, output, legacy escaping, and `clean_value` keys/leaves | `PurifierError::ResourceLimit` |
| Parse-tree nodes (`max_nodes`) | `8_192` | `1_048_576` | HTML5 fragment arena nodes | `PurifierError::ResourceLimit` |
| Markup openers (`max_markup`) | `8_192` | `1_048_576` | Potential `<` tag openers scanned per pass | `PurifierError::ResourceLimit` |
| Per-tag attributes (`max_tag_attrs`) | `128` | `4_096` | Attributes on any single HTML tag | `PurifierError::ResourceLimit` |
| Total attributes (`max_total_attrs`) | `8_192` | `1_048_576` | Total attributes scanned across a fragment | `PurifierError::ResourceLimit` |
| Nesting depth (`max_depth`) | `128` | `512` | HTML element tree and `clean_value` JSON nesting | `PurifierError::ResourceLimit` |
| Serialization stability | 4 passes | fixed | Re-parse stability check across passes | `PurifierError::UnstableFragment` |
| Iframe regex size | 4,096 bytes | fixed | Anchored pattern, bounded regex & DFA size | `PurifierError::InvalidIframePattern` |

To raise or tighten budgets for a specific workload (such as long wiki documents with large tables), attach a `ResourceLimits` value to `PurifierConfig` or a standalone `Policy`:

```rust
use laravel_rust_purifier::{Purifier, PurifierConfig, ResourceLimits};

let limits = ResourceLimits::default()
    .with_max_bytes(2 * 1024 * 1024)
    .with_max_nodes(65_536)
    .with_max_markup(65_536)
    .with_max_total_attrs(65_536);

let config = PurifierConfig::default().with_resource_limits(limits);
let purifier = Purifier::new(Some(config))?;
```

Any zero limit or value above its hard safety ceiling is rejected at construction time with `PurifierError::InvalidSetting("resource_limits")`.

Never fall back to displaying raw unsanitized input when `clean` returns an error. Reject the submission (HTTP 422) or render an error placeholder.

## Blocked embeds, links and CSS guardrails

- **Blocked embeds:** Prohibited `<object>`, `<iframe>` and `<svg>` elements are removed together with their fallback text, so untrusted content inside a blocked embed cannot leak into surrounding prose.
- **Anchored iframes:** `HTML.SafeIframe` only permits `<iframe>` when `URI.SafeIframeRegexp` is anchored (`^` or `\A`). The packaged `"youtube"` profile enforces exact YouTube (`www.youtube.com/embed/`) and Vimeo (`player.vimeo.com/video/`) host and path boundaries, rejecting lookalike hostnames.
- **Explicit URI schemes:** `URI.AllowedSchemes` accepts only a subset of `http`, `https`, `mailto`, `ftp`, `nntp`, `news` and `tel`. Under an HTTPS-only policy (`["https"]`), explicit `http://` links are stripped rather than left clickable.
- **External link hardening:** Links with `target="_blank"` (explicitly allowed or added via `HTML.TargetBlank`) receive `noopener` and `noreferrer` tokens in `rel`, and `opener` is stripped.
- **Restricted CSS grammar:** Inline `style` declarations are parsed with `cssparser` against an allowlist of safe CSS properties and values; CSS variables (`var(...)`), unknown functions and disallowed properties are dropped.
- **ID deduplication:** When `Attr.EnableID` is enabled, IDs are prefixed at most once (`Attr.IDPrefix`) and deduplicated per fragment so re-cleaning is idempotent.

## UTF-8 strings vs `clean_bytes` legacy encodings

- **`clean(&str, ...)`** always accepts and returns UTF-8.
- **`clean_bytes(&[u8], ...)`** decodes and re-encodes using `PurifierConfig::with_encoding(...)` (any ASCII-compatible `encoding_rs` label except `ISO-2022-JP`, which is rejected with `PurifierError::UnsupportedEncoding`).
- For UTF-8 bytes, invalid UTF-8 sequences are dropped without swallowing adjacent markup delimiters (`<`, `>`, `&`, quotes).
- For legacy encodings (such as `Shift_JIS`, `EUC-JP` or `Big5`), non-ASCII characters outside the target encoding are emitted as numeric HTML character references (`&#...;`) **only if** decoding and re-sanitizing the resulting bytes produces the exact same fragment. If a character sits inside a raw-text context (such as an allowed `<iframe>`) where numeric references would change meaning, or is a C1 control (`U+0080..=U+009F`), `clean_bytes` rejects the fragment with `PurifierError::UnrepresentableOutput` instead of emitting lossy substitutions.
