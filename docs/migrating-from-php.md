# Migrating from PHP

Map PHP purifier calls to the Rust API and account for differences in policy, configuration, and output.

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
`ignoreNonStrings` preserves non-string leaves without sanitizing them. On an
explicitly selected scalar call, the hook runs before this bypass and any hook
error still propagates.
Likewise, an input-only cast's read path and an output-only cast's write
path do not sanitize.

## Behaviour to account for

- There is no PHP config publication, Lumen configuration load, Composer
  discovery, or disk-backed definition cache. The legacy cache settings
  are accepted for migration but do not write files. Custom definition
  metadata (`id`, `rev`, and optional `debug`) is validated and discarded.
- Prohibited `object` and `iframe` elements are removed with their fallback
  text. Content from a blocked embed is not carried into the surrounding HTML.
- HTTPS-only URI scheme lists reject explicit `http://` to avoid allowing
  unencrypted navigation. They do not prohibit relative or network-path references.
- The built-in YouTube profile matches exact YouTube and Vimeo embed hosts
  and path prefixes. A lookalike hostname such as `www.youtube.com.evil.example`
  does not qualify.
- The HTML, CSS and URI grammars are deliberately restricted. An allowlist
  narrows eligible definitions rather than authorizing arbitrary attributes,
  browser features, functions, or URI schemes. Percent-encode non-ASCII URI
  components. Frame regexes must be anchored and use Rust regex syntax.
- Custom elements require lowercase ASCII names containing a hyphen. They
  support Block or Inline categories, Flow or Inline child models, and
  `Common` or no inherited attribute collection. Only introduce custom
  elements whose application-defined behavior you trust.
- Custom attributes support Text (also called CDATA), Integer, Bool, or Enum,
  not PHP validator classes. Extensions are limited to `data-*`, `aria-*`,
  eligible application-defined attributes on custom elements, and a typed
  `Enum` for anchor targets. An explicit allowlist still applies.
- Use `clean_bytes` for the configured legacy encoding. The string API is
  always UTF-8. Legacy output can use HTML character references in text and
  attribute values. Bytes that cannot preserve the sanitized fragment are
  rejected rather than returned with silent substitutions.
- IDs are prefixed once and deduplicated per fragment, including when
  re-cleaning an already-prefixed fragment. Add an application-specific
  prefix if IDs are needed.
