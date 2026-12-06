#![no_main]

use laravel_rust_purifier_core::{Purifier, PurifierConfig};
use libfuzzer_sys::fuzz_target;
use std::sync::LazyLock;

const DEFAULT_TAGS: &[&str] = &[
    "div", "b", "strong", "i", "em", "u", "a", "ul", "ol", "li", "p", "br", "span", "img",
];
const DEFAULT_ATTRS: &[&str] = &["href", "title", "style", "src", "alt", "width", "height"];
const DEFAULT_SCHEMES: &[&str] = &["http", "https", "mailto", "ftp", "nntp", "news", "tel"];
const DEFAULT_CSS_PROPS: &[&str] = &[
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

static PURIFIER: LazyLock<Purifier> = LazyLock::new(|| {
    Purifier::new(Some(PurifierConfig::default())).unwrap_or_else(|err| {
        panic!("default purifier configuration must compile: {err}");
    })
});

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

fn assert_default_safe(cleaned: &str) {
    let lower = cleaned.to_ascii_lowercase();
    assert!(
        !lower.contains("<script"),
        "surviving <script in default output: {cleaned}"
    );

    let mut rest = cleaned;
    while let Some(open) = rest.find('<') {
        rest = &rest[open + 1..];
        let Some(close) = rest.find('>') else {
            panic!("unclosed tag in sanitized output: {cleaned}");
        };
        let inside = &rest[..close];
        rest = &rest[close + 1..];

        if let Some(closing) = inside.strip_prefix('/') {
            assert!(
                DEFAULT_TAGS.contains(&closing),
                "disallowed closing tag </{closing}> in default output: {cleaned}"
            );
            continue;
        }

        let tag_end = inside
            .find(|c: char| c.is_ascii_whitespace() || c == '/')
            .unwrap_or(inside.len());
        let tag = &inside[..tag_end];
        assert!(
            DEFAULT_TAGS.contains(&tag),
            "disallowed tag <{tag}> in default output: {cleaned}"
        );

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
                "event handler attribute {name} survived: {cleaned}"
            );
            assert!(
                DEFAULT_ATTRS.contains(&name),
                "disallowed attribute {name} survived on <{tag}>: {cleaned}"
            );

            let value = unescape_html_attr(raw_value);
            if matches!(name, "href" | "src") {
                assert!(
                    !value.to_ascii_lowercase().starts_with("javascript:"),
                    "javascript: URI survived in {name}: {cleaned}"
                );
                if let Some(scheme) = uri_scheme(&value) {
                    assert!(
                        DEFAULT_SCHEMES.contains(&scheme.as_str()),
                        "disallowed URI scheme {scheme:?} survived in {name}: {cleaned}"
                    );
                }
            } else if name == "style" {
                let unquoted = strip_quoted_css_strings(&value);
                let unquoted_lower = unquoted.to_ascii_lowercase();
                for forbidden in ["url(", "expression(", "@import", "var(", "javascript:"] {
                    assert!(
                        !unquoted_lower.contains(forbidden),
                        "forbidden CSS token {forbidden} survived in style: {cleaned}"
                    );
                }
                for decl in unquoted.split(';').filter(|d| !d.is_empty()) {
                    let Some((prop, _)) = decl.split_once(':') else {
                        panic!("malformed CSS declaration {decl:?} in {cleaned}");
                    };
                    assert!(
                        DEFAULT_CSS_PROPS.contains(&prop),
                        "disallowed CSS property {prop:?} survived: {cleaned}"
                    );
                }
            }
        }
    }
}

fuzz_target!(|data: &[u8]| {
    let lossy = String::from_utf8_lossy(data);
    if let Ok(cleaned) = PURIFIER.clean(&lossy, None) {
        assert_default_safe(&cleaned);
        let second = PURIFIER.clean(&cleaned, None);
        assert_eq!(second, Ok(cleaned), "default policy cleaning must be idempotent");
    }

    if let Ok(cleaned_bytes) = PURIFIER.clean_bytes(data, None) {
        let cleaned = match std::str::from_utf8(&cleaned_bytes) {
            Ok(text) => text,
            Err(err) => panic!("default UTF-8 clean_bytes returned non-UTF-8: {err}"),
        };
        assert_default_safe(cleaned);
        let second = PURIFIER.clean_bytes(&cleaned_bytes, None);
        assert_eq!(
            second,
            Ok(cleaned_bytes),
            "default policy clean_bytes must be idempotent"
        );
    }
});
