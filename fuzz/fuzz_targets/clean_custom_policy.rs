#![no_main]

use laravel_rust_purifier_core::{DirectiveMap, Policy, Purifier, PurifierConfig};
use libfuzzer_sys::fuzz_target;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::sync::LazyLock;

const ALLOWED_SCHEMES: &[&str] = &["http", "https", "mailto", "ftp", "nntp", "news", "tel"];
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

static RICH_POLICY: LazyLock<Policy> = LazyLock::new(|| {
    Policy::from_directives(&directives(json!({
        "HTML.Doctype": "HTML5",
        "HTML.SafeIframe": true,
        "URI.SafeIframeRegexp": r"^(?:https?:)?//(?:www\.youtube\.com/embed/|player\.vimeo\.com/video/)",
        "CSS.AllowedProperties": [
            "font",
            "font-size",
            "font-weight",
            "font-style",
            "font-family",
            "text-decoration",
            "padding-left",
            "color",
            "background-color",
            "text-align"
        ],
        "Attr.EnableID": true,
        "Attr.IDPrefix": "user_",
        "Attr.AllowedFrameTargets": ["_blank", "_self", "_parent", "_top"],
        "AutoFormat.AutoParagraph": true,
        "AutoFormat.RemoveEmpty": true,
        "HTML.TargetBlank": true,
        "HTML.Nofollow": true
    })))
    .unwrap_or_else(|err| panic!("rich custom policy must compile: {err}"))
});

static SCOPED_POLICY: LazyLock<Policy> = LazyLock::new(|| {
    Policy::from_directives(&directives(json!({
        "HTML.Doctype": "HTML 4.01 Transitional",
        "HTML.Allowed": "div[style|id|class],p[style|id],span[style|class],a[href|title|target|rel|id],img[src|alt|width|height],iframe[src|width|height|allowfullscreen],b,strong,i,em,u,ul,ol,li,br",
        "HTML.SafeIframe": true,
        "URI.SafeIframeRegexp": r"^https://(?:www\.youtube\.com/embed/|player\.vimeo\.com/video/)",
        "CSS.AllowedProperties": [
            "font",
            "font-size",
            "font-weight",
            "font-style",
            "font-family",
            "text-decoration",
            "padding-left",
            "color",
            "background-color",
            "text-align"
        ],
        "Attr.EnableID": true,
        "Attr.IDPrefix": "sec_",
        "Attr.AllowedFrameTargets": ["_blank"],
        "AutoFormat.AutoParagraph": false,
        "AutoFormat.RemoveEmpty": false,
        "HTML.TargetBlank": true,
        "HTML.Nofollow": true
    })))
    .unwrap_or_else(|err| panic!("scoped custom policy must compile: {err}"))
});

static CUSTOM_DEF_PURIFIER: LazyLock<Purifier> = LazyLock::new(|| {
    let settings = json!({
        "settings": {
            "custom_elements": [
                ["x-note", "Block", "Flow", "Common", {"data-level": "Enum#info,warn"}]
            ],
            "custom_attributes": [
                ["*", "aria-label", "Text"]
            ],
            "default": {
                "HTML.Doctype": "XHTML 1.0 Strict",
                "Attr.EnableID": true,
                "Attr.IDPrefix": "doc_",
                "Attr.AllowedFrameTargets": ["_blank"],
                "AutoFormat.AutoParagraph": true,
                "AutoFormat.RemoveEmpty": true,
                "HTML.TargetBlank": true,
                "HTML.Nofollow": true
            }
        }
    });
    let config = PurifierConfig::from_settings(Some(&settings))
        .unwrap_or_else(|err| panic!("custom definition settings must parse: {err}"));
    Purifier::new(Some(config)).unwrap_or_else(|err| panic!("custom definition purifier must compile: {err}"))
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

fn assert_custom_safe(cleaned: &str, id_prefix: &str, allow_iframe: bool) {
    let lower = cleaned.to_ascii_lowercase();
    assert!(
        !lower.contains("<script"),
        "surviving <script in custom output: {cleaned}"
    );

    let mut seen_ids = BTreeSet::new();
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
        if !allow_iframe {
            assert_ne!(tag, "iframe", "iframe survived under strict policy: {cleaned}");
        }

        let mut target_blank = false;
        let mut rel_value = None::<String>;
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

            let value = unescape_html_attr(raw_value);
            match (tag, name) {
                (_, "id") => {
                    assert!(
                        value.starts_with(id_prefix),
                        "id {value:?} missing prefix {id_prefix:?}: {cleaned}"
                    );
                    assert!(
                        seen_ids.insert(value),
                        "duplicate id survived sanitization: {cleaned}"
                    );
                }
                ("iframe", "src") => {
                    assert!(
                        ALLOWED_IFRAME_PREFIXES
                            .iter()
                            .any(|prefix| value.starts_with(prefix)),
                        "untrusted iframe src survived: {value:?} in {cleaned}"
                    );
                    let path_lower = value
                        .split(['?', '#'])
                        .next()
                        .unwrap_or(&value)
                        .to_ascii_lowercase();
                    assert!(
                        !path_lower.split('/').any(|seg| matches!(seg, "." | ".."))
                            && !["%2e", "%2f", "%5c", "%25"]
                                .iter()
                                .any(|needle| path_lower.contains(needle)),
                        "path traversal survived in iframe src: {value:?}"
                    );
                }
                (_, "href" | "src" | "cite" | "poster") => {
                    if let Some(scheme) = uri_scheme(&value) {
                        assert!(
                            ALLOWED_SCHEMES.contains(&scheme.as_str()),
                            "disallowed URI scheme {scheme:?} survived in {name}: {cleaned}"
                        );
                    }
                }
                ("a", "target") if value.eq_ignore_ascii_case("_blank") => {
                    target_blank = true;
                }
                ("a", "rel") => {
                    rel_value = Some(value);
                }
                (_, "style") => {
                    let unquoted = strip_quoted_css_strings(&value).to_ascii_lowercase();
                    for forbidden in ["url(", "expression(", "@import", "var(", "javascript:"] {
                        assert!(
                            !unquoted.contains(forbidden),
                            "forbidden CSS token {forbidden} survived in style: {cleaned}"
                        );
                    }
                }
                _ => {}
            }
        }

        if target_blank {
            let rel = rel_value.unwrap_or_default();
            let tokens: Vec<_> = rel.split_ascii_whitespace().collect();
            assert!(
                tokens.contains(&"noopener") && tokens.contains(&"noreferrer"),
                "target=_blank missing noopener/noreferrer in {cleaned}"
            );
        }
    }
}

fn check_policy(policy: &Policy, input: &str, id_prefix: &str, allow_iframe: bool) {
    if let Ok(cleaned) = policy.clean(input) {
        assert_custom_safe(&cleaned, id_prefix, allow_iframe);
        let second = policy.clean(&cleaned);
        assert_eq!(second, Ok(cleaned), "custom policy cleaning must be idempotent");
    }
}

fuzz_target!(|data: &[u8]| {
    let input = String::from_utf8_lossy(data);
    check_policy(&RICH_POLICY, &input, "user_", true);
    check_policy(&SCOPED_POLICY, &input, "sec_", true);
    check_policy(CUSTOM_DEF_PURIFIER.default_policy(), &input, "doc_", false);
});
