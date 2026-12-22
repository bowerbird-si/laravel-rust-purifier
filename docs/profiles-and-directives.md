# Profiles and directives

Configure named profiles, inline policies, supported HTML/CSS/URI directives, per-call policy hooks and custom elements or attributes.

## Packaged profiles

`PurifierConfig::default()` compiles three named profiles with `encoding = "UTF-8"`, `finalize = true`, and `ignore_non_strings = false`:

| Profile | Key directives |
| --- | --- |
| `"default"` | `HTML.Doctype = "HTML 4.01 Transitional"`, `HTML.Allowed = "div,b,strong,i,em,u,a[href\|title],ul,ol,li,p[style],br,span[style],img[src\|alt\|width\|height]"`, 10 typography/color `CSS.AllowedProperties`, `AutoFormat.AutoParagraph = true`, `AutoFormat.RemoveEmpty = true`. |
| `"test"` | `Attr.EnableID = true` against engine defaults. |
| `"youtube"` | `HTML.SafeIframe = true` and `URI.SafeIframeRegexp` matching exact `www.youtube.com/embed/` and `player.vimeo.com/video/` prefixes. |

## Selecting a policy (`PolicySelector`)

Use `purifier.has_profile(name)` to check for a configured name before selecting a policy. The check is case-sensitive and returns `false` for an empty name or a name absent from the configuration.

| Selector | Effective policy |
| --- | --- |
| `None` or `Some(&PolicySelector::Default)` | Compiled `"default"` profile (or engine defaults if `"default"` was removed via `from_settings`). |
| `Some(&PolicySelector::Profile(name))` | Named profile if present in `config`; **engine defaults** if `name` is unknown; `"default"` if `name` is empty. |
| `Some(&PolicySelector::Inline(map))` | Compiles `map` against engine defaults for this call only; selects `"default"` if `map` is empty. |

Use `Policy::from_directives(&map)` directly when you want a standalone reusable `Policy` compiled against engine defaults without wrapping a full `Purifier`.

## Building configuration: builders vs `from_settings`

Use builder methods on `PurifierConfig::default()` when adjusting options without dropping the packaged profiles:

- `config.with_profile(name, directive_map)` — inserts or replaces one named profile.
- `config.with_encoding("Shift_JIS")` — sets the encoding label used by `clean_bytes`.
- `config.with_finalize(false)` — permits per-call edits inside `clean_with_hook`.
- `config.with_ignore_non_strings(true)` — keeps numbers, booleans and `null` unchanged in `clean_value`.
- `config.with_resource_limits(limits)` — sets an explicit `ResourceLimits` budget (validated by `Purifier::new`; defaults are unchanged).

Use `PurifierConfig::from_settings(Some(&json_value))` to load a PHP-shaped `purifier` configuration object (`encoding`, `finalize`, `ignoreNonStrings`, optional legacy `cachePath`/`cacheFileMode`, and `settings`). Supplying `settings` replaces all packaged profiles and custom definitions, so define `"default"` inside `settings` if you still want a curated default profile.

## Supported directives

Every directive key is validated at compile time; unknown keys or mistyped values return `PurifierError::InvalidSetting`:

| Directive | Accepted values | Behavior |
| --- | --- | --- |
| `HTML.Allowed` | Comma-separated tags with optional `tag[attr1\|attr2]` | Sets both allowed elements and scoped attributes. |
| `HTML.AllowedElements` | String list, JSON array, or `{name: bool}` map | Overrides allowed lowercase tag names. |
| `HTML.AllowedAttributes` | String list, JSON array, or `{name: bool}` map | Overrides allowed attributes (`tag.attr` or `*.attr` / bare `attr`). |
| `HTML.Doctype` | `"HTML 4.01 Strict"`, `"HTML 4.01 Transitional"`, `"XHTML 1.0 Strict"`, `"XHTML 1.1"`, `"XHTML 1.0 Transitional"`, `"HTML5"` | Controls strict mode and void element syntax. |
| `HTML.SafeIframe` | `bool` | Enables `<iframe>` only when `URI.SafeIframeRegexp` also matches `src`. |
| `URI.SafeIframeRegexp` | Anchored Rust regex string (optional `%...%` delimiters) or `null` | Must start with `^` or `\A`, max 4,096 bytes; bounded regex DFA limits. |
| `URI.AllowedSchemes` | Subset of `http`, `https`, `mailto`, `ftp`, `nntp`, `news`, `tel` | Restricts explicit URI schemes; unknown schemes are rejected. |
| `CSS.AllowedProperties` | String list, JSON array, or `{prop: bool}` map | Restricts allowed inline CSS properties within the crate's safe CSS grammar. |
| `AutoFormat.AutoParagraph` | `bool` | Wraps top-level text/inline runs in `<p>...</p>`. |
| `AutoFormat.RemoveEmpty` | `bool` | Drops empty formatting elements. |
| `Attr.AllowedFrameTargets` | String list, JSON array, or `{target: bool}` map | Restricts `target` values (for example `["_blank"]`). |
| `Attr.EnableID` | `bool` | Permits `id` attributes, deduplicated per fragment. |
| `Attr.IDPrefix` | Valid HTML ID prefix string | Prefixes allowed `id` values once (idempotent on re-clean). |
| `HTML.TargetBlank` | `bool` | Adds `target="_blank"` (with safe `rel` tokens) to external links. |
| `HTML.Nofollow` | `bool` | Adds `nofollow` to external links. |
| `Core.Encoding`, `Cache.SerializerPath`, `Cache.SerializerPermissions` | Accepted for config migration | Ignored at runtime (definitions compile in memory). |

## Per-call hooks (`clean_with_hook`)

`purifier.clean_with_hook(&value, Some(&selector), |editor| ...)` exposes a `PolicyEditor` (`editor.directives()`, `editor.is_finalized()`, `editor.set(key, val)`) for one call without mutating the shared `Purifier`:

- Hooks run **only** for scalar `Value` inputs when `Some(&selector)` is provided. Passing `None` or passing an array/object skips the hook and delegates to `clean_value`.
- `editor.set(...)` returns `Err(PurifierError::FinalizedPolicy)` unless `PurifierConfig::with_finalize(false)` was configured.
- When `ignore_non_strings` is `true`, the hook still runs before bypassing non-string scalars, so returning `Err(PurifierError::HookRejected)` still aborts the call.

## Custom elements and attributes

Register custom elements and attributes under `settings.custom_elements`, `settings.custom_attributes`, or `settings.custom_definition` in `PurifierConfig::from_settings`:

- **Custom elements:** `[name, category, children, common, optional_attrs_map]`. `name` must be lowercase ASCII containing a hyphen (for example `"note-callout"`). `category` is `"Block"` or `"Inline"`, `children` is `"Flow"` or `"Inline"`, and `common` is `"Common"` or `""`.
- **Custom attributes:** `[scope, attr, constraint, optional_required_bool]`. Constraints are `"Text"` (or `"CDATA"`), `"Integer"`, `"Bool"`, or `"Enum#a,b,c"`.
- **Guardrails:** Event attributes (`on*`) are always rejected. Extensions are restricted to `data-*`, `aria-*`, inert application-defined attributes on registered custom elements (blocking `href`, `src`, `srcdoc`, `style`, `id`, `name`, `class`, `rel`, `target`, `is`, `slot`, etc.), or an `Enum#...` constraint for `a.target`.
- **Explicit allowlist still applies:** Custom elements and attributes must also be allowed by `HTML.Allowed` (or `HTML.AllowedElements` / `HTML.AllowedAttributes`) in the active profile.
