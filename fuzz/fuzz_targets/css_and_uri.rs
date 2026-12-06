#![no_main]

use laravel_rust_purifier_core::{DirectiveMap, Policy};
use libfuzzer_sys::fuzz_target;
use serde_json::{Value, json};
use std::sync::LazyLock;

const ALLOWED_CSS_PROPS: &[&str] = &[
    "font",
    "font-size",
    "font-weight",
    "font-style",
    "font-family",
    "text-decoration",
    "padding-left",
    "color",
    "background-color",
    "text-align",
];
const DEFAULT_SCHEMES: &[&str] = &["http", "https", "mailto", "ftp", "nntp", "news", "tel"];
const ALLOWED_IFRAME_PREFIXES: &[&str] = &[
    "https://www.youtube.com/embed/",
    "http://www.youtube.com/embed/",
    "//www.youtube.com/embed/",
    "https://player.vimeo.com/video/",
    "http://player.vimeo.com/video/",
    "//player.vimeo.com/video/",
];

fn directives(value: Value) -> DirectiveMap {
    match value {
        Value::Object(map) => map,
        _ => panic!("expected JSON object for directives"),
    }
}

static CSS_URI_POLICY: LazyLock<Policy> = LazyLock::new(|| {
    Policy::from_directives(&directives(json!({
        "HTML.Doctype": "HTML5",
        "HTML.SafeIframe": true,
        "URI.SafeIframeRegexp": r"^(?:https?:)?//(?:www\.youtube\.com/embed/|player\.vimeo\.com/video/)",
        "CSS.AllowedProperties": ALLOWED_CSS_PROPS,
        "AutoFormat.AutoParagraph": false,
        "AutoFormat.RemoveEmpty": false
    })))
    .unwrap_or_else(|err| panic!("css/uri policy must compile: {err}"))
});

static HTTPS_ONLY_POLICY: LazyLock<Policy> = LazyLock::new(|| {
    Policy::from_directives(&directives(json!({
        "HTML.Doctype": "HTML5",
        "URI.AllowedSchemes": ["https"],
        "AutoFormat.AutoParagraph": false,
        "AutoFormat.RemoveEmpty": false
    })))
    .unwrap_or_else(|err| panic!("https-only policy must compile: {err}"))
});

fn escape_attr_literal(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(ch),
        }
    }
    out
}

fn unescape_html_attr(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        rest = &rest[amp..];
        if let Some(after) = rest.strip_prefix("&quot;") {
            out.push('"');
            rest = after;
        } else if let Some(after) = rest.strip_prefix("&lt;") {
            out.push('<');
            rest = after;
        } else if let Some(after) = rest.strip_prefix("&gt;") {
            out.push('>');
            rest = after;
        } else if let Some(after) = rest.strip_prefix("&amp;") {
            out.push('&');
            rest = after;
        } else {
            out.push('&');
            rest = &rest[1..];
        }
    }
    out.push_str(rest);
    out
}

fn strip_quoted_css_strings(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let mut chars = css.chars();
    while let Some(ch) = chars.next() {
        if ch == '"' {
            while let Some(inner) = chars.next() {
                if inner == '\\' {
                    let _ = chars.next();
                } else if inner == '"' {
                    break;
                }
            }
            out.push_str("\"\"");
        } else {
            out.push(ch);
        }
    }
    out
}

fn uri_scheme(uri: &str) -> Option<String> {
    let trimmed = uri.trim_matches(|c: char| c.is_ascii_whitespace());
    let main = trimmed.split(['?', '#']).next().unwrap_or(trimmed);
    let (scheme, _) = main.split_once(':')?;
    if scheme.contains('/') {
        return None;
    }
    Some(scheme.to_ascii_lowercase())
}

fn assert_cleaned_invariants(cleaned: &str, allowed_schemes: &[&str]) {
    assert!(
        !cleaned.to_ascii_lowercase().contains("<script"),
        "surviving <script in output: {cleaned}"
    );

    let mut rest = cleaned;
    while let Some(open) = rest.find('<') {
        rest = &rest[open + 1..];
        let Some(close) = rest.find('>') else {
            panic!("unclosed tag in sanitized output: {cleaned}");
        };
        let inside = &rest[..close];
        rest = &rest[close + 1..];
        if inside.starts_with('/') {
            continue;
        }

        let tag_end = inside
            .find(|c: char| c.is_ascii_whitespace() || c == '/')
            .unwrap_or(inside.len());
        let tag = &inside[..tag_end];
        let mut attrs = &inside[tag_end..];

        loop {
            attrs = attrs.trim_start_matches(|c: char| c.is_ascii_whitespace());
            if attrs.is_empty() || attrs == "/" {
                break;
            }
            let Some(eq) = attrs.find("=\"") else {
                panic!("malformed serialized attribute in <{inside}>");
            };
            let name = &attrs[..eq];
            attrs = &attrs[eq + 2..];
            let Some(val_end) = attrs.find('"') else {
                panic!("unterminated serialized attribute in <{inside}>");
            };
            let raw_value = &attrs[..val_end];
            attrs = &attrs[val_end + 1..];

            assert!(
                !name.to_ascii_lowercase().starts_with("on"),
                "event handler {name} survived: {cleaned}"
            );

            let value = unescape_html_attr(raw_value);
            match (tag, name) {
                (_, "style") => {
                    let unquoted = strip_quoted_css_strings(&value);
                    let unquoted_lower = unquoted.to_ascii_lowercase();
                    for forbidden in ["url(", "expression(", "@import", "var(", "javascript:"] {
                        assert!(
                            !unquoted_lower.contains(forbidden),
                            "forbidden CSS token {forbidden} survived: {cleaned}"
                        );
                    }
                    for decl in unquoted.split(';').filter(|d| !d.is_empty()) {
                        let Some((prop, _)) = decl.split_once(':') else {
                            panic!("malformed CSS declaration {decl:?} in {cleaned}");
                        };
                        assert!(
                            ALLOWED_CSS_PROPS.contains(&prop),
                            "disallowed CSS property {prop:?} survived: {cleaned}"
                        );
                    }
                }
                ("iframe", "src") => {
                    assert!(
                        ALLOWED_IFRAME_PREFIXES
                            .iter()
                            .any(|prefix| value.starts_with(prefix)),
                        "untrusted iframe src survived: {value:?} in {cleaned}"
                    );
                }
                (_, "href" | "src" | "cite" | "poster") => {
                    assert!(
                        !value.chars().any(|c| c.is_control()),
                        "control char survived in {name}: {value:?}"
                    );
                    if let Some(scheme) = uri_scheme(&value) {
                        assert!(
                            allowed_schemes.contains(&scheme.as_str()),
                            "disallowed URI scheme {scheme:?} survived in {name}: {cleaned}"
                        );
                    }
                }
                _ => {}
            }
        }
    }
}

fn exercise(policy: &Policy, fragment: &str, allowed_schemes: &[&str]) {
    if let Ok(cleaned) = policy.clean(fragment) {
        assert_cleaned_invariants(&cleaned, allowed_schemes);
        assert_eq!(
            policy.clean(&cleaned),
            Ok(cleaned),
            "css/uri fragment cleaning must be idempotent"
        );
    }
}

fuzz_target!(|data: &[u8]| {
    let raw = String::from_utf8_lossy(data);
    let literal = escape_attr_literal(&raw);
    let entities = raw.replace('"', "&quot;");

    // Inline CSS declarations: verbatim value, entity-bearing value, and raw attribute breakout.
    exercise(
        &CSS_URI_POLICY,
        &format!(r#"<p style="{literal}">x</p>"#),
        DEFAULT_SCHEMES,
    );
    exercise(
        &CSS_URI_POLICY,
        &format!(r#"<span style="{entities}">x</span>"#),
        DEFAULT_SCHEMES,
    );
    exercise(
        &CSS_URI_POLICY,
        &format!(r#"<p style="{raw}">x</p>"#),
        DEFAULT_SCHEMES,
    );

    // URI attributes across href, src, and iframe src with literal, entity, and raw values.
    exercise(
        &CSS_URI_POLICY,
        &format!(r#"<a href="{literal}">x</a>"#),
        DEFAULT_SCHEMES,
    );
    exercise(
        &CSS_URI_POLICY,
        &format!(r#"<a href="{entities}">x</a>"#),
        DEFAULT_SCHEMES,
    );
    exercise(
        &CSS_URI_POLICY,
        &format!(r#"<img src="{literal}" alt="x">"#),
        DEFAULT_SCHEMES,
    );
    exercise(
        &CSS_URI_POLICY,
        &format!(r#"<img src="{raw}" alt="x">"#),
        DEFAULT_SCHEMES,
    );
    exercise(
        &CSS_URI_POLICY,
        &format!(r#"<iframe src="{literal}"></iframe>"#),
        DEFAULT_SCHEMES,
    );
    exercise(
        &CSS_URI_POLICY,
        &format!(r#"<iframe src="{entities}"></iframe>"#),
        DEFAULT_SCHEMES,
    );

    // Strict scheme allowlist (https only).
    exercise(
        &HTTPS_ONLY_POLICY,
        &format!(r#"<a href="{literal}">x</a>"#),
        &["https"],
    );
    exercise(
        &HTTPS_ONLY_POLICY,
        &format!(r#"<a href="{entities}">x</a>"#),
        &["https"],
    );
});
