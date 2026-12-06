# Specification — HTML purification for Laravel for Rust

This document describes the observable contract of mews/purifier 3.4.4 with the specific PHP
engine and runtime in [the parity manifest](../parity.toml). It is the handoff for an independent
implementation, not a description of the upstream program's design. Only Session 1 may inspect the
PHP source or tests. Session 2 uses this spec, the generated facts, published usage documentation
and public standards. If a case is ambiguous, ask for a new observation before guessing.

## 1. Public specifications

- [HTML 5.2](https://www.w3.org/TR/2017/REC-html52-20171214/) and the [HTML Living Standard's
  parsing and fragment serialization rules](https://html.spec.whatwg.org/multipage/parsing.html)
  supply the markup vocabulary, content models, character references and parser recovery rules.
- [HTML 4.01](https://www.w3.org/TR/html401/) and [XHTML 1.0](https://www.w3.org/TR/xhtml1/)
  supply the legacy vocabulary, doctype variants and void-element syntax relevant to the PHP oracle.
- [CSS Syntax Level 3](https://www.w3.org/TR/css-syntax-3/) and [CSS Style Attributes](https://www.w3.org/TR/css-style-attr/)
  define declaration syntax. Use the relevant public CSS property specifications to validate values.
- [RFC 3986](https://www.rfc-editor.org/rfc/rfc3986) defines URI component boundaries and relative
  references. [The Encoding Standard](https://encoding.spec.whatwg.org/) defines UTF-8 and legacy
  encoding labels. Use public standards data for entity and encoding handling.

A standard tells us how to interpret the input. It does not by itself tell us which tags a
configuration permits or how PHP serializes an individual fragment. Match the PHP observations
where this document promises byte-level compatibility. Never treat a permissive parser or a
matching fixture as sufficient to authorize a construct the effective policy excludes.

## 2. Workspace and public boundary

- `crates/core` publishes `laravel-rust-purifier-core`. It owns the fragment parser integration,
  typed HTML/CSS/URI policy, profile selection, sanitization, formatting and serialization, and
  typed configuration errors. It has no Laravel dependency. Make a UTF-8 fragment-to-fragment
  operation usable independently of the adapter. If a legacy encoding is supported, expose an
  explicit bytes boundary rather than interpreting invalid bytes as a Rust string.
- `crates/laravel-rust-purifier` publishes `laravel-rust-purifier`. It depends on the core and uses
  the Laravel for Rust 0.2 range. It owns configuration and service registration, a `clean`
  convenience entry point, collection traversal and cast-like integrations. Keep framework
  objects and global container state out of the core. Register an application-scoped instance,
  with the application policy supplied by the adapter. Do not expose a PHP-engine type.

Use immutable, reusable policies with explicit constructors or builders and non-exhaustive typed
errors. Supply a typed policy selector for the default, a named profile or per-call directives.
Do not coerce Rust values to strings silently. A typed input or collection adapter can offer
equivalent opt-in mixed-value handling. Keep distinct the PHP behaviour below and the proposed
native API. If Session 2 omits or changes an upstream ability, keep the row planned until it is
implemented or its divergence is reviewed and documented.

## 3. Public call and integration behaviour

### 3.1 Service, facade, helper and hook

A purifier instance requires application configuration under `purifier`. Direct construction
without that configuration fails. Its ordinary scalar call, `Purifier::clean`, accepts an HTML
fragment and returns a sanitized fragment as a string, without a document wrapper. The output
may be empty. It is not a boolean validation result. The public `getInstance` method returns
the same underlying, default-configured sanitizer across calls. Native callers should be able
to access the equivalent configured core sanitizer without depending on an upstream engine API.

Array input produces an array with the same keys, order and nesting. Each scalar leaf is a separate
purification with the same selected policy. Duplicate IDs in different leaves are not duplicates
within one fragment. An empty array yields an empty array. Non-string leaves are passed unchanged
only when `ignoreNonStrings` is exactly true. Otherwise the engine treats supported scalar values
as text and may error for non-convertible types. A bypassed value is not sanitized HTML.

The optional third argument to `Purifier::clean` is a trusted application callback. For scalar
input, it can alter a fresh per-call configuration before purification when the policy argument
is non-null, even when that argument selects the defaults. With automatic finalization and
the packaged definition extensions, the callback receives a finalized policy. Mutations in
the hook require `finalize` off in that configuration. The hook is not invoked without a
policy argument or for any leaf of an array call. The callback's return value is not the output and an
error from the callback propagates. The callback does not change the default policy for later calls.
The facade forwards to the configured service. The global `clean` helper, when no function by
that name already exists, resolves the same service and accepts input plus the optional policy,
but no callback.

### 3.2 Provider and casts

`PurifierServiceProvider` merges packaged defaults under the `purifier` config key. This is a
top-level merge, not a pointwise merge of subsections. A supplied `settings` map must therefore
carry any packaged profiles the application wants to retain. The provider advertises `purifier`
and registers it as a singleton. Resolving the purifier class alias returns that same service.
In Laravel it makes the package configuration publishable as the application's `purifier.php`.
In Lumen it asks the framework to load the `purifier` configuration. Composer advertises the
provider and the facade alias to Laravel discovery. Port the effects that make sense on Laravel
for Rust, not Composer, Lumen or PHP's vendor publishing commands.

The three Eloquent casts all accept an optional policy at construction. `CleanHtml` cleans on
both read and write. `CleanHtmlInput` cleans on write and passes the stored value through on read.
`CleanHtmlOutput` passes input through on write and cleans on read. Each cleaning branch uses the
same service and policy semantics as the helper. None uses the model, field name or other
attributes to influence purification. Pass-through is identity, not a sanitization guarantee.
The package defines no middleware, validation rule, route, view, event or package-specific command
in this release.

## 4. Configuration and policy selection

### 4.1 Application settings

- `encoding` defaults to UTF-8. It identifies the source encoding and the encoding in which PHP
  returns the cleaned fragment. See the byte cases for the legacy boundary. Malformed input does
  not justify reinterpreting invalid bytes as markup.
- `finalize` defaults to true. The normal policy becomes fixed on first use. Disabling automatic
  finalization exposes PHP config mutability, not a different HTML filter.
- `ignoreNonStrings` defaults to false. There is no `ignorePath` key, per-path ignore rule, or
  request-path exclusion in 3.4.4.
- `cachePath` defaults to `storage/app/purifier` relative to the application. A supplied nonempty
  path is prepared when the service is constructed. This caches reusable definitions, not
  user-supplied HTML or sanitization results.
- `cacheFileMode` defaults to octal 0755 and configures cache permissions. The filesystem and
  process umask can narrow the observed directory mode. Neither cache option changes HTML
  semantics. A Rust implementation that needs no serialized definition cache should account
  for both rows explicitly.
- `settings` maps profile names to directive maps, alongside the definition extensions below.
  Directive names are case-sensitive dotted names. Use booleans and typed collections natively
  even where PHP also parses directive strings.

### 4.2 Profiles and scope

With no policy (including a null policy), use the service's configured default. A valid name,
including an explicit `default`, selects that named profile. An empty policy map selects the
default, but a **nonempty** map replaces the profile directive set for the call. It does not
merge with the `default` profile. A missing nonempty profile name uses engine defaults, not
the packaged default profile. Top-level encoding and cache values remain authoritative over
the corresponding duplicate keys in a per-call map. App-wide definition extensions still apply to
per-call policies. Policy and hook changes do not leak across calls on the same instance.

- `default` uses HTML 4.01 Transitional and a narrow rich-text vocabulary. Ordinary emphasis,
  divisions, links, lists, paragraphs, breaks, inline spans and images are supported. Link
  destinations and titles, paragraph and span styles, and image source, alternate text and
  dimensions are allowed where their values are valid. Tables, headings and code are not within
  this curated profile. Paragraph synthesis and empty-element cleanup are on. Styles are
  restricted to simple font, text-decoration, left-padding, colour and alignment properties.
  The emitted behaviour is tested with synthetic cases, not a table imported from PHP.
- `test` enables IDs on otherwise eligible elements. It does not inherit the curated default
  markup or formatting policy.
- `youtube` enables safe iframe processing and matches embed URLs for the `www.youtube.com`
  embed path and the `player.vimeo.com` video path. The profile admits explicit HTTP and HTTPS as
  well as scheme-relative references to those paths. It is not a general rule allowing all
  pages on either host. This profile also does not inherit the curated default policy.
- An app may provide any additional named policy, for example a wiki profile retaining headings,
  code and tables. A profile name is a choice made by trusted application code, not an HTML input
  directive.

### 4.3 Definition extensions

An application may supply `settings.custom_definition` with an `id`, a `rev` revision and
an optional `debug` switch, plus `elements` and `attributes` descriptions. The identity and
revision distinguish cached definitions. Debug or an omitted debug setting on that definition
disables definition caching. Independently, `settings.custom_elements` describes elements, and
`settings.custom_attributes` adds attribute definitions to specific elements or globally.
An element description supplies its name, content category, allowed child model, inherited
attribute collection and optional typed attributes, in that order. An attribute description
identifies its scope, name and value constraint, in that order. A fourth true field declares
a required attribute. A wildcard scope requests a global attribute. PHP also supports
application-provided PHP validators for attributes. Session 2 should use typed native validators
and may need to record differences for PHP-specific class names or content-model syntax.

The shipped defaults make additional public HTML semantic structures, media and text markup
eligible when policy allows them. Defining an element does not add it to an explicit element
allowlist. Likewise, adding an attribute definition does not add it to an explicit attribute
allowlist. The shipped additional definitions include iframe full-screen permission, legacy
table sizing/border attributes, and an enumerated anchor `target` definition. Do not import
the definition data or its internal content-model grammar. Establish supported elements, value
constraints and valid child models from public standards and observed cases.

## 5. HTML, CSS and URI behaviour

### 5.1 Markup eligibility and repair

`HTML.Doctype` selects the available vocabulary and relevant serialization conventions. The
curated default names HTML 4.01 Transitional. Treat document wrappers and declarations as input
noise for the fragment API. `HTML.Allowed` restricts both elements and attributes using a
comma-separated list with optional bracketed attribute names separated by vertical bars.
`HTML.AllowedElements` and `HTML.AllowedAttributes` express the restrictions independently
and take precedence for the corresponding lists when specified. Attribute entries may qualify
an element or use wildcard element scope. An allowlist restricts what eligible definitions
accept. It does not make undefined elements or attributes available.

Preserve a wiki's headings, code, emphasis, links, tables and images only when the policy
admits them. Table sections, rows and cells must form a coherent tree. Preserve code text
whitespace where its container semantics call for it. An unsupported passive container can
lose its tags while its allowed descendants or text survive. Discard stylesheet and script
bodies, event-handler attributes and other ineligible active markup. In the default profile,
ordinary text between removed object or iframe tags remains as fallback text. An image without
a usable source cannot be emitted as if it were a valid image. `class`, `id` and `style` are
separate allowlist entries. Allowing one does not authorize either of the others.

Repair unclosed elements and mismatched nesting into balanced markup. End paragraphs, list items
and table cells where their content model requires it, and reject stray closing tags. HTML
parsing conventions are the starting point. Use cases to pin down PHP's particular balancing and
serialization. The tested mismatched emphasis closes the inner element without reopening it.
The table repair case closes cells and rows without inserting a body section.

`AutoFormat.AutoParagraph` groups loose text and inline runs into paragraphs where appropriate.
Blank lines can split those runs. Explicit block boundaries retain their meaning.
`AutoFormat.RemoveEmpty` removes eligible empty elements, including ordinary whitespace-only
containers, but must not remove meaningful void elements simply for lacking children. Both
options default to on in the wrapper's `default` profile, not in every policy. Treat nonbreaking
spaces and required attributes according to the observed cases rather than a blanket trim.

### 5.2 Text, attributes and encoding

Decode HTML character references in context. Serialize escaped delimiter characters once, preserve
ordinary Unicode text and preserve the meaning of nonbreaking spaces. Unknown named references
remain text, with the ampersand escaped when needed. Emit normalized tags and double-quoted
attributes. Treat line breaks and void-element spacing as parts of the oracle's string contract,
not differences to silently ignore. The HTML 4.01 Strict case uses bare void tags, while
the XHTML case uses a space before the final slash. The UTF-8 fixture includes multibyte
text, an emoji and mixed line endings. PHP converts carriage returns and CRLF to LF and drops invalid bytes in
the UTF-8 probe. The Windows-1252 case returns the cleaned bytes in that encoding, including
the non-ASCII characters. The byte fixtures carry no invalid UTF-8 in JSON.

An allowed `id` only survives if `Attr.EnableID` is active and the value is valid and unique
within the fragment. `Attr.IDPrefix` is prepended when configured. An allowed `class` value
is separate from ID uniqueness and must remain a valid class list. An opted-in anchor `target`
is validated against the named frame or reserved target vocabulary. `Attr.AllowedFrameTargets`
controls the standard definition. The application's custom target definition, including the
packaged enumeration, can replace that validator. `HTML.TargetBlank` adds a new-window target
to eligible external links. `HTML.Nofollow` adds the corresponding relationship to eligible
external links. The observed new-window and named targets can add `noreferrer noopener`.
The link cases distinguish external, local and missing-href anchors.

### 5.3 CSS declaration filtering

Inline styles are considered only on elements for which `style` is an allowed attribute.
Interpret the value as a declaration list. Keep only supported properties whose values
validate. `CSS.AllowedProperties` restricts this set further by CSS property name. It does
not supply value semantics for an otherwise unsupported property. Normalize case where CSS is
case-insensitive. The tested named colour is emitted in uppercase hexadecimal form, and
retained declarations end in semicolons. Discard invalid declarations independently of valid
neighbours, and remove an empty style attribute. Do not admit active CSS, external
stylesheets or arbitrary CSS URL values as a result of a permissive markup policy. The curated default includes text formatting
and colour, not arbitrary layout declarations.

### 5.4 URI-bearing attributes and iframes

Evaluate URI attributes after HTML reference decoding, according to their attribute context.
`URI.AllowedSchemes` supplies an allowlist for explicit schemes, represented as a map from
scheme names to true or as a list of admitted names. The PHP oracle still accepts HTTP in
the HTTPS-only probe while it strips FTP. Do not describe that PHP option as a complete
explicit HTTPS-only control. A native policy that rejects HTTP needs a reviewed difference.
Unsupported schemes such as the ones tested in `uri-disallowed-schemes` lose the attribute.
Relative paths, query strings, same-document fragments and network-path references are not
themselves explicit schemes. The containing attribute, origin policy and iframe constraint
still determine eligibility. Preserve URI meaning during serialization, including re-escaping
ampersands in HTML attributes. Dropping an anchor's invalid destination need not discard its
label. A rejected required source may cause the element itself to disappear. Purification does
not fetch a URL.

`HTML.SafeIframe` is off by default. To retain an iframe, the element must be eligible under
the markup policy and the iframe switch must be on. A retained source must be allowed by the
attribute policy and be a valid permitted URI matching `URI.SafeIframeRegexp`. A regular
expression is a trusted application policy, not user input. When constructing a new policy, constrain scheme, authority
and path to the exact intended origins and embedding endpoints. Merely configuring the
expression does not turn on iframes. A rejected or missing source can leave a source-less
iframe in PHP output when the element is otherwise eligible. An absent or unusable expression
must not broaden iframe access. The PHP fixtures use ordinary accepted and rejected embed URLs.

## 6. Conformance files and result contract

`conformance/cases/<group>.json` is authored input and `conformance/fixtures/<group>.json`
is generated output. The groups have the same basenames. Input is an object containing a
`cases` list. Every case has a globally unique, stable `id`, a primary parity `ability` ID
and an `op`. A fixture is an object with `format_version` (1), a `generated_by` object
(generator path, full PHP version and installed package versions), the `group` name and a
`cases` list of objects with exactly `id` and `out`. Join inputs and outputs on the group
and case ID, and include the ID in failures. Fixture counts are cases, not scalar leaves.
A successful fixture run is not proof of Rust coverage.

`input` is a JSON string or a recursively nested collection of strings and JSON scalars.
A list represents a sequential PHP array and an object represents an associative PHP array.
The cases avoid ambiguous numeric-only object shapes. JSON object order mirrors input order in
the oracle; check order in native collection tests if the JSON reader does not preserve it.
`policy` is absent/null, a profile name or a map of calls' directive values. An empty JSON
object is an empty policy map. `app_config` optionally contains application settings addressed
by their dotted path relative to `purifier`. There is a fresh service and scratch cache per case.

- `clean`, `helper` and `facade` return the observed output as `out`. Compare strings byte
  for byte after JSON decoding and collections recursively.
- `clean_bytes` takes the `hex` input instead of `input` and returns an object with a lower-case
  `hex` field for the output bytes.
- `sequence` executes the listed `steps` on a single service. Each step has its own `input`
  and optional `policy`. The output is the ordered list of results.
- `hook` supplies `hook_settings` as changes from an application callback. The result gives
  `calls` and `cleaned`.
- `cast` selects `cast` from `both`, `input` and `output` and `direction` from `get`
  and `set`. It records the clean result, or only an `unchanged` boolean when
  `compare_input` requests an identity check.
- `instance` records `same_instance` and `cleaned` for direct use of the configured
  sanitizer. `provider` records `provides`, `singleton`, `class_alias`,
  `publishes_config`, `cache_directory` and the four-digit octal string `effective_mode`.
  These are framework observations, not paths or serialized configuration.
- `missing_config` records an `error` field with the stable category `missing_config`.
  Unexpected exceptions stop generation instead of becoming fixture data.

Regenerate with the image digest and lock file specified in the parity manifest.
[Conformance instructions](../conformance/README.md) give the one regeneration command. No
upstream source, source-derived table, original test content, formatted config dump or cache
file belongs in the committed fixtures.

## Provenance / Session Log

- **2026-12-06 — Session 1, Spec Writer.** Compatibility references: mews/purifier 3.4.4
  (commit `b2705cc6c832ce7229373418e191d71b6c037841`, MIT) and ezyang/htmlpurifier 4.19.1
  (LGPL-2.1-or-later). Inspected the pinned wrapper and prepared an oracle using its public
  API, with synthetic inputs. Wrote the behaviour spec, coverage inventory and conformance
  harness. Generated and reviewed 87 facts in the pinned FrankenPHP container on CI.
  No Rust implementation code was written.

- **2026-12-06 — Session 2, Implementer.** Implemented the Rust core and adapter independently
  from this specification, the threat model, public standards and the synthetic conformance
  cases and frozen fixtures. Did not inspect, download or run either upstream PHP package's
  source or tests. The native security decisions and their fixture differences are in
  [decision 0001](decisions/0001-sanitizer-boundary.md).
