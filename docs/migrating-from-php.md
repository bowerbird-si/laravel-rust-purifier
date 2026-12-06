# Migrating from PHP

| PHP | Rust |
| --- | --- |
| `Purifier::clean($html)` | `purifier.clean(html, None)?` |
| `clean($html, 'wiki')` | `clean(html, Some(&PolicySelector::Profile("wiki".into()))).await?` |
| `Purifier::clean($array)` | `purifier.clean_value(&value, None)?` |
| `Purifier::clean($html, $config, $hook)` | `purifier.clean_with_hook(&value, Some(&selector), hook)?` |
| `Purifier::getInstance()` | `purifier.get_instance()` |
| `CleanHtml`, `CleanHtmlInput`, `CleanHtmlOutput` | Construct the same-named wrapper with a selector and call its read or write method |
| Provider and class alias | Register `PurifierServiceProvider` and resolve `Purifier` or `dyn PurifierService` |

`PurifierConfig::from_settings` merges a PHP-shaped config object at the
top level. A supplied `settings` object replaces packaged profiles and
custom definitions. To add one profile without replacing the other profiles,
use `with_profile`. Hooks take effect only for scalar calls with an explicit
selector and can edit directives only when `finalize` is disabled.
`ignoreNonStrings` preserves non-string leaves without sanitizing them.
Likewise, an input-only cast's read path and an output-only cast's write
path do not sanitize.

## Behaviour to account for

- There is no PHP config publication, Lumen configuration load, Composer
  discovery, or disk-backed definition cache. The legacy cache settings
  are accepted for migration but do not write files.
- Disallowed object and iframe subtrees lose their fallback text. Explicit
  URI scheme lists are exact, so HTTPS-only does not silently retain HTTP.
  This does not prohibit relative or network-path references.
- The HTML, CSS and URI grammars are deliberately restricted. An allowlist
  narrows eligible definitions rather than authorizing arbitrary attributes,
  browser features, functions, or URI schemes. Percent-encode non-ASCII URI
  components. Frame regexes must be anchored and use Rust regex syntax.
- Definitions accept custom-element names with Block or Inline categories
  and Flow or Inline child models, and Text, Integer, Bool, or Enum
  attributes. They do not execute PHP validator classes. Only introduce
  custom elements whose application-defined behavior you trust.
- IDs are prefixed once and deduplicated per fragment, including when
  re-cleaning an already-prefixed fragment. Add an application-specific
  prefix if IDs are needed.
