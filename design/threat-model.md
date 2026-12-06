# Threat model

This document describes the security boundaries, threats, and mitigations for `laravel-rust-purifier` (`security_sensitive = true`). An HTML sanitizer sits directly on the boundary between attacker-controlled rich text and victim browsers rendering application pages. Any bypass results in stored or reflected cross-site scripting (XSS), session hijacking, or denial of service.

## 1. Assets and security goals

- **Browser execution integrity:** Output from `Purifier::clean` (or the core sanitizer) must never execute script in any standards-compliant HTML5 browser when inserted into an HTML body context, unless the caller explicitly configures unsafe directives.
- **Policy confinement:** Only elements, attributes, URI schemes, CSS properties, and `<iframe>` origins explicitly allowed by the active policy may survive sanitization.
- **Availability:** Untrusted, deeply nested, malformed, or huge HTML/CSS/URI inputs must not panic, exhaust stack space, trigger quadratic backtracking, or allocate unbounded memory.
- **Application confidentiality:** Configuration secrets or local filesystem paths (such as cache directories) must never be exposed through sanitized markup or error diagnostics.

## 2. Trust boundaries and entry points

1. **Untrusted HTML fragments** passed to `laravel-rust-purifier-core` or `Purifier::clean` (single strings, nested arrays/collections, model casts `CleanHtml` / `CleanHtmlInput` / `CleanHtmlOutput`). Inputs may contain arbitrary UTF-8, invalid byte sequences (on bytes-oriented APIs), NUL bytes, control characters, malformed tags, HTML comments, CDATA/SVG/MathML foreign content, inline `style` attributes, and obfuscated URIs.
2. **Trusted application policy configuration** supplied via `config/purifier` profiles (`default`, named profiles, or programmatic policy builders). Policy strings, `URI.SafeIframeRegexp`, and custom element definitions are developer-controlled and must never be populated directly from untrusted user input.
3. **Pass-through boundary:** When `ignoreNonStrings` is enabled, non-string array leaves are returned unchanged and are explicitly not sanitized HTML. Similarly, `CleanHtmlInput` passes stored values through on read and `CleanHtmlOutput` passes raw values through on write; callers must know which branch enforces sanitization.

## 3. Threats and mitigations

### T1. Cross-site scripting (XSS) via active markup and event handlers

- **Risk:** `<script>`, `<style>`, `<object>`, `<embed>`, `<applet>`, `<base>`, `<meta>`, `<link>`, `<form>`, `<svg>`, `<math>`, `<template>`, `<noscript>`, and `on*` event handler attributes (`onerror`, `onload`, `onclick`, etc.) execute JavaScript or hijack page navigation.
- **Mitigation:**
  - Enforce strict default-deny allowlisting for elements and attributes (never blocklisting).
  - Strip disallowed elements; for raw-text and dangerous containers (`script`, `style`, `iframe` when disabled, `object`, `embed`, `svg`, `math`), discard both the element and its inner text/subtree so script payloads do not leak into body text or survive re-parsing.
  - Reject every `on*` attribute and any attribute outside the element's explicit allowlist, matching names case-insensitively on ASCII.

### T2. Mutation XSS (mXSS) and HTML5 parser-differential attacks

- **Risk:** Browsers parse HTML5 using complex foster-parenting, adoption-agency, and foreign-content (`<svg>`, `<math>`, `<noscript>`, `<template>`, `<style>`, `<xmp>`, `<textarea>`, `<title>`) rules. A sanitizer that uses regexes or a non-HTML5 parser can emit output that looks benign as tokens but reparses into executable markup in the browser (e.g., crafted text inside `<noscript>`/`<style>`/`<math>`/`<svg>` or unescaped `<`/`>`/`&`/`"` in attribute values or raw-text nodes).
- **Mitigation:**
  - Parse untrusted fragments with a spec-compliant HTML5 tree builder (e.g. `html5ever` / `ammonia`) rather than regexes or XML parsers.
  - Serialize from the sanitized DOM tree with canonical HTML5 escaping for text nodes and quoted attribute values (`&`, `<`, `>`, `"`, `'`, and U+00A0 where required).
  - Strip HTML comments and processing instructions by default so conditional comments or comment-splitting tricks cannot survive.
  - Verify idempotence (`clean(clean(x)) == clean(x)`) across conformance tests and fuzz targets: non-idempotent re-parsing is treated as a security bug.

### T3. URI scheme smuggling and unsafe `<iframe>` origins

- **Risk:** `javascript:`, `vbscript:`, `data:text/html`, `blob:`, and `file:` URIs in `href`, `src`, `action`, `formaction`, `cite`, `poster`, or `xlink:href` execute code or exfiltrate data. Attackers routinely obfuscate schemes with leading/embedded ASCII control characters (`\t`, `\n`, `\r`, `\0`), whitespace, mixed case (`JaVaScRiPt:`), or HTML character references (`&#106;avascript:`). Overly broad `URI.SafeIframeRegexp` patterns (missing anchors or unescaped dots) allow attacker origins inside `<iframe>`.
- **Mitigation:**
  - Decode HTML entities during HTML5 parsing before URI validation, strip leading/trailing whitespace and disallowed control characters before inspecting the scheme, and compare schemes case-insensitively against an explicit allowlist (`http`, `https`, `mailto`, `ftp`, `nntp`, `news`, `tel` by default; `data:` disallowed unless explicitly opted in and restricted to safe non-SVG raster MIME types).
  - Reject relative/protocol-relative or malformed URIs when a policy disallows them, and validate `<iframe>` `src` against both allowed schemes (`https`/`http`) and the configured `URI.SafeIframeRegexp` anchor semantics.
  - Apply `rel="noopener noreferrer"` (and `nofollow` when `HTML.Nofollow` is set) whenever `target="_blank"` is permitted, preventing reverse tabnabbing.

### T4. CSS injection via inline `style` attributes

- **Risk:** Inline `style` declarations can exfiltrate data (`background: url(...)`, `@import`), trigger legacy script execution (`expression(...)`, `-moz-binding`, `behavior:`), or spoof UI (`position: fixed`, huge `z-index`, negative margins).
- **Mitigation:**
  - Parse inline `style` values with a real CSS syntax tokenizer/parser (CSS Syntax Level 3), resolving CSS escapes before inspecting property names and values.
  - Allow only properties listed in `CSS.AllowedProperties` and validate their values against strict grammars (colours, lengths, keyword enums).
  - Reject `url(...)`, `image-set(...)`, `expression(...)`, `@import`, `var(...)`, and unknown functions unconditionally unless explicitly permitted by a future typed option.

### T5. DOM clobbering via `id` and `name` attributes

- **Risk:** User-controlled `id` or `name` attributes can shadow global `window` or `document` properties used by application scripts.
- **Mitigation:**
  - Keep `Attr.EnableID` disabled by default, stripping `id` and `name` unless the caller explicitly enables them.
  - When `Attr.EnableID` is enabled, enforce unique IDs within each cleaned fragment and apply `Attr.IDPrefix` when configured.

### T6. Denial of service (stack overflow, algorithmic complexity, ReDoS, memory exhaustion)

- **Risk:** Adversarially crafted HTML with thousands of nested tags (`<div><div>...`), huge attribute lists, pathological adoption-agency triggers, or complex regexes can crash the process or peg CPU.
- **Mitigation:**
  - `#![forbid(unsafe_code)]`, `clippy::unwrap_used = "deny"`, `clippy::expect_used = "deny"` across all library crates.
  - Use Rust's `regex` crate (guaranteed linear-time NFA/DFA, immune to catastrophic backtracking) for `URI.SafeIframeRegexp` and any pattern matching, rejecting uncompilable patterns at policy construction time.
  - Enforce configurable nesting-depth and input-size safeguards (or iterative tree traversal without unbounded recursion) so deeply nested DOM trees cannot overflow the thread stack.
  - Maintain `cargo-fuzz` targets (added alongside implementation) with committed corpora covering:
    1. Default-policy HTML fragment purification (checking panic-freedom, no surviving `<script>`/`on*`/`javascript:`, and idempotence `clean(clean(x)) == clean(x)`).
    2. Permissive/custom policy purification (including `style`, `iframe` host regex, `Attr.EnableID`, and `AutoFormat` options).
    3. Inline CSS declaration parser and URI scheme validator in isolation.

### T7. Supply-chain and memory safety

- **Mitigation:**
  - `cargo-deny` (advisories, licences, bans, sources) runs in `scripts/kit ci` and the kit's daily fleet run.
  - Pure-Rust dependencies only (no C HTML/XML parsers); no network calls or filesystem access during purification in the core crate.

## 4. Residual risks and non-goals

- HTML purification protects against script execution in an HTML body context only. Callers interpolating strings into JavaScript literals, CSS `<style>` blocks, unquoted HTML attributes, or URLs must use context-appropriate escaping instead.
- The sanitizer refuses active-script elements (`<script>`, `<style>`, `<svg>`, `<math>`), unsafe URI schemes (`javascript:`, `vbscript:`, `data:`), and unanchored `URI.SafeIframeRegexp` patterns even if requested in configuration; however, overly permissive custom element/attribute allowlists or broad allowed iframe hosts still widen an application's attack surface, so safe defaults remain the caller's baseline.
- `laravel-rust-purifier` does not replace Content-Security-Policy (CSP) headers; applications should deploy both as defense in depth.
