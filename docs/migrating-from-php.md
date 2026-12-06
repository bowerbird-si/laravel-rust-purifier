# Migrating from PHP

Map mews/purifier calls to laravel-rust-purifier and account for differences in policy compilation, custom definitions and encodings.

## Side-by-side example

PHP (`mews/purifier`):

```php
use Mews\Purifier\Facades\Purifier;

$clean = Purifier::clean($input, 'wiki');
```

Rust (`laravel-rust-purifier`):

```rust
use laravel_rust_purifier::{PolicySelector, clean};

let selector = PolicySelector::Profile("wiki".into());
let clean_html = clean(&input, Some(&selector)).await?;
```

## Call mapping

| PHP (`mews/purifier`) | Rust (`laravel-rust-purifier`) |
| --- | --- |
| `Purifier::clean($html)` | `purifier.clean(html, None)?` |
| `clean($html, 'wiki')` | `laravel_rust_purifier::clean(html, Some(&PolicySelector::Profile("wiki".into()))).await?` |
| `Purifier::clean($array)` | `purifier.clean_value(&value, None)?` |
| `Purifier::clean($html, $config, $hook)` | `purifier.clean_with_hook(&value, Some(&selector), hook)?` |
| `Purifier::getInstance()` | `purifier.get_instance()` |
| `CleanHtml`, `CleanHtmlInput`, `CleanHtmlOutput` | Construct the same-named wrapper with `Option<PolicySelector>` and call `.get(...)` or `.set(...)` |
| `PurifierServiceProvider` and `app('purifier')` | Register `PurifierServiceProvider` and resolve `Purifier` or `dyn PurifierService` |
| `config/purifier.php` | `PurifierConfig::default().with_profile(...)` or `PurifierConfig::from_settings(Some(&json))` |

## Configuration merging and hooks

- `PurifierConfig::from_settings` merges top-level keys (`encoding`, `finalize`, `ignoreNonStrings`), while supplying a `settings` object replaces all packaged profiles and custom definitions. Use `PurifierConfig::default().with_profile("wiki", directives)` to add one profile without replacing `default`, `test` and `youtube`.
- Hooks in `clean_with_hook` take effect only for scalar `Value` calls with an explicit `Some(&selector)` and can edit directives only when `finalize` is `false`.
- `ignoreNonStrings` preserves non-string leaves without sanitizing them. On an explicitly selected scalar call, the hook still runs before this bypass and any hook error propagates.
- `CleanHtmlInput::get` and `CleanHtmlOutput::set` return the original `&Value` without sanitizing.

## Policy and runtime differences

- **No config publish or disk cache:** Register `PurifierServiceProvider` explicitly. There is no PHP config publication, Lumen boot hook, Composer discovery, or disk-backed definition cache. Legacy `cachePath`, `cacheFileMode`, `Cache.SerializerPath`, `Cache.SerializerPermissions` and `Core.Encoding` keys are accepted for migration and ignored at runtime; custom definition metadata (`id`, `rev`, optional `debug`) is validated and discarded.
- **Blocked embeds drop fallback text:** Prohibited `object`, `iframe` and `svg` elements are removed together with their fallback text so blocked embed content is not carried into surrounding HTML.
- **Strict HTTPS schemes and iframe boundaries:** HTTPS-only `URI.AllowedSchemes` lists reject explicit `http://` links (relative and network-path references are governed separately). The packaged `youtube` profile matches exact YouTube and Vimeo embed host and path prefixes, rejecting lookalike hostnames.
- **Restricted HTML, CSS and URI grammars:** Allowlists narrow eligible definitions rather than enabling arbitrary attributes, CSS functions, or URI schemes. Percent-encode non-ASCII URI components. `URI.SafeIframeRegexp` must be anchored (`^` or `\A`) and use Rust regex syntax.
- **Custom elements and attributes:** Custom elements require lowercase ASCII names containing a hyphen, `Block`/`Inline` categories, `Flow`/`Inline` child models, and `Common` or `""`. Custom attributes use native `Text` (`CDATA`), `Integer`, `Bool`, or `Enum#...` validators in restricted scopes rather than PHP validator classes, and still require allowlisting in `HTML.Allowed`.
- **Legacy encodings via `clean_bytes`:** The string API is always UTF-8. Use `clean_bytes` for configured legacy encodings; unrepresentable output is rejected with `PurifierError::UnrepresentableOutput` rather than emitting silent replacements.
- **Per-fragment IDs:** IDs are prefixed once and deduplicated per fragment, including on re-clean.

See [Profiles and directives](profiles-and-directives.md), [Security, limits and encodings](security-and-limits.md), and [Troubleshooting](troubleshooting.md) for details.
