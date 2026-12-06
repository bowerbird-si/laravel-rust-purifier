# Cookbook

Compiled recipes for wiki profiles, anchored iframe embeds, nested JSON payloads, per-call hooks, custom elements and Laravel for Rust casts.

Every snippet below is compiled and verified in [tests/cookbook.rs](../crates/laravel-rust-purifier/tests/cookbook.rs).

## 1. Configure a wiki profile with HTTPS-only links and prefixed IDs

Add a named `"wiki"` profile with `PurifierConfig::with_profile`, restrict links to `https`, enable prefixed per-fragment IDs, harden external links with `HTML.TargetBlank` and `HTML.Nofollow`, and verify idempotent re-cleaning.

```rust
use laravel_rust_purifier::{DirectiveMap, PolicySelector, Purifier, PurifierConfig, PurifierError};
use serde_json::json;

fn clean_wiki_article() -> Result<(), PurifierError> {
    let mut wiki = DirectiveMap::new();
    wiki.insert(
        "HTML.Allowed".into(),
        json!("h2[id],p[id],strong,code,pre,a[href|target|rel]"),
    );
    wiki.insert("URI.AllowedSchemes".into(), json!(["https"]));
    wiki.insert("Attr.EnableID".into(), json!(true));
    wiki.insert("Attr.IDPrefix".into(), json!("doc-"));
    wiki.insert("HTML.TargetBlank".into(), json!(true));
    wiki.insert("HTML.Nofollow".into(), json!(true));

    let config = PurifierConfig::default().with_profile("wiki", wiki);
    let purifier = Purifier::new(Some(config))?;
    let selector = PolicySelector::Profile("wiki".into());

    let input = concat!(
        r#"<h2 id="intro">Guide</h2>"#,
        r#"<p id="intro">Read <a href="https://example.test/docs">docs</a> "#,
        r#"or <a href="http://insecure.test/">plain</a><script>alert(1)</script></p>"#,
    );
    let cleaned = purifier.clean(input, Some(&selector))?;

    assert!(cleaned.contains(r#"<h2 id="doc-intro">Guide</h2>"#));
    assert!(cleaned.contains("<p>Read "));
    assert!(cleaned.contains(r#"href="https://example.test/docs""#));
    assert!(cleaned.contains(r#"target="_blank""#));
    assert!(cleaned.contains("noopener"));
    assert!(cleaned.contains("nofollow"));
    assert!(!cleaned.contains("http://insecure.test/"));
    assert!(!cleaned.contains("<script"));

    // Re-cleaning is idempotent: the prefix is never doubled.
    assert_eq!(purifier.clean(&cleaned, Some(&selector))?, cleaned);
    Ok(())
}
```

## 2. Allow YouTube embeds safely or use a custom anchored iframe pattern

Use the packaged `"youtube"` profile for YouTube/Vimeo embeds, or supply an anchored Rust regex in `URI.SafeIframeRegexp` for your own video host. Unanchored patterns are rejected with `PurifierError::InvalidIframePattern`.

```rust
use laravel_rust_purifier::{DirectiveMap, PolicySelector, Purifier, PurifierConfig, PurifierError};
use serde_json::json;

fn clean_video_embeds() -> Result<(), PurifierError> {
    let purifier = Purifier::new(Some(PurifierConfig::default()))?;
    let youtube = PolicySelector::Profile("youtube".into());

    let valid = r#"<iframe src="https://www.youtube.com/embed/demo123"></iframe>"#;
    assert_eq!(purifier.clean(valid, Some(&youtube))?, valid);

    // Lookalike hostnames have their src stripped.
    let spoofed = r#"<iframe src="https://www.youtube.com.evil.example/embed/demo123"></iframe>"#;
    assert_eq!(purifier.clean(spoofed, Some(&youtube))?, "<iframe></iframe>");

    // Unanchored patterns fail compilation explicitly.
    let mut bad = DirectiveMap::new();
    bad.insert("HTML.SafeIframe".into(), json!(true));
    bad.insert("URI.SafeIframeRegexp".into(), json!(r"player\.example\.test"));
    assert_eq!(
        purifier.clean("<iframe></iframe>", Some(&PolicySelector::Inline(bad))),
        Err(PurifierError::InvalidIframePattern)
    );

    // Anchored pattern allows only matching embed URLs.
    let mut custom = DirectiveMap::new();
    custom.insert("HTML.SafeIframe".into(), json!(true));
    custom.insert(
        "URI.SafeIframeRegexp".into(),
        json!(r"^https://player\.example\.test/embed/"),
    );
    let ok_frame = r#"<iframe src="https://player.example.test/embed/clip"></iframe>"#;
    assert_eq!(
        purifier.clean(ok_frame, Some(&PolicySelector::Inline(custom)))?,
        ok_frame
    );
    Ok(())
}
```

## 3. Sanitize nested JSON payloads while preserving non-string fields

Enable `with_ignore_non_strings(true)` and call `clean_value` when sanitizing structured payloads containing numbers and booleans alongside rich-text strings.

```rust
use laravel_rust_purifier::{Purifier, PurifierConfig, PurifierError};
use serde_json::json;

fn clean_json_document() -> Result<(), PurifierError> {
    let config = PurifierConfig::default().with_ignore_non_strings(true);
    let purifier = Purifier::new(Some(config))?;

    let payload = json!({
        "title": "<strong>Field notes</strong><script>bad()</script>",
        "revision": 3,
        "published": true,
        "tags": ["<em>Rust</em>", "<b>HTML</b>"]
    });
    let cleaned = purifier.clean_value(&payload, None)?;

    assert_eq!(cleaned["title"], "<p><strong>Field notes</strong></p>");
    assert_eq!(cleaned["revision"], 3);
    assert_eq!(cleaned["published"], true);
    assert_eq!(cleaned["tags"][0], "<p><em>Rust</em></p>");
    assert_eq!(cleaned["tags"][1], "<p><b>HTML</b></p>");
    Ok(())
}
```

## 4. Adjust directives per call with `clean_with_hook`

By default `finalize` is `true`, so hooks cannot edit directives. Build `PurifierConfig::default().with_finalize(false)` and pass an explicit `Some(&selector)` on a scalar `Value` to customize directives for a single call.

```rust
use laravel_rust_purifier::{PolicySelector, Purifier, PurifierConfig, PurifierError};
use serde_json::{Value, json};

fn adjust_policy_per_call() -> Result<(), PurifierError> {
    let finalized = Purifier::new(Some(PurifierConfig::default()))?;
    assert_eq!(
        finalized.clean_with_hook(&json!("<b>Note</b>"), Some(&PolicySelector::Default), |ed| {
            ed.set("HTML.Allowed", json!("b"))
        }),
        Err(PurifierError::FinalizedPolicy)
    );

    let editable = Purifier::new(Some(PurifierConfig::default().with_finalize(false)))?;
    let out = editable.clean_with_hook(
        &json!("<b>Bold</b> <i>Italic</i>"),
        Some(&PolicySelector::Default),
        |editor| {
            editor.set("HTML.Allowed", json!("b"))?;
            editor.set("AutoFormat.AutoParagraph", json!(false))
        },
    )?;
    assert_eq!(out, Value::String("<b>Bold</b> Italic".into()));
    Ok(())
}
```

## 5. Register custom elements and typed attributes

Define hyphenated custom elements and typed attributes (`Enum#...`, `Integer`, `Bool`, `Text`) under `settings`, then include them in `HTML.Allowed`. Elements missing a required attribute are dropped cleanly.

```rust
use laravel_rust_purifier::{Purifier, PurifierConfig, PurifierError};
use serde_json::json;

fn custom_callout_element() -> Result<(), PurifierError> {
    let config = PurifierConfig::from_settings(Some(&json!({
        "settings": {
            "custom_elements": [
                ["note-callout", "Block", "Inline", "Common"]
            ],
            "custom_attributes": [
                ["note-callout", "tone", "Enum#info,warning", true],
                ["*", "data-revision", "Integer"]
            ],
            "default": {
                "HTML.Allowed": "note-callout[tone|data-revision],p[data-revision],strong"
            }
        }
    })))?;
    let purifier = Purifier::new(Some(config))?;

    let input = concat!(
        r#"<note-callout tone="info" data-revision="2"><strong>Ready</strong></note-callout>"#,
        r#"<note-callout>Missing required tone</note-callout>"#,
        r#"<p data-revision="bad">Plain</p>"#,
    );
    let cleaned = purifier.clean(input, None)?;
    assert_eq!(
        cleaned,
        r#"<note-callout tone="info" data-revision="2"><strong>Ready</strong></note-callout><p>Plain</p>"#
    );
    Ok(())
}
```

## 6. Wire `PurifierServiceProvider`, `CleanHtml*` casts and `clean_bytes` in Laravel

Register `PurifierServiceProvider` with a custom `PurifierConfig`, resolve `Purifier`, use `CleanHtml`, `CleanHtmlInput` and `CleanHtmlOutput` wrappers on model values, and use `clean_bytes` when handling a legacy encoding.

```rust
use laravel::Application;
use laravel_rust_purifier::{
    CleanHtml, CleanHtmlInput, CleanHtmlOutput, DirectiveMap, PolicySelector, Purifier,
    PurifierConfig, PurifierError, PurifierServiceProvider,
};
use serde_json::json;

async fn laravel_casts_and_legacy_bytes() -> Result<(), PurifierError> {
    let mut notes = DirectiveMap::new();
    notes.insert("HTML.Allowed".into(), json!("p,strong,em"));
    let config = PurifierConfig::default()
        .with_profile("notes", notes)
        .with_ignore_non_strings(true);

    let app = Application::configure()
        .with_config(move |sections, _| {
            sections.set(config.clone());
        })
        .with_providers(|providers| {
            providers.add(PurifierServiceProvider);
        })
        .create();

    let purifier = app.resolve::<Purifier>().await;
    let profile = Some(PolicySelector::Profile("notes".into()));

    let both = CleanHtml::new(profile.clone());
    let on_write = CleanHtmlInput::new(profile.clone());
    let on_read = CleanHtmlOutput::new(profile);

    let raw = json!("<p><strong>Note</strong><script>x()</script></p>");
    assert_eq!(both.set(&purifier, &raw)?, "<p><strong>Note</strong></p>");
    assert_eq!(on_write.set(&purifier, &raw)?, "<p><strong>Note</strong></p>");
    assert_eq!(on_write.get(&raw), &raw);
    assert_eq!(on_read.set(&raw), &raw);
    assert_eq!(on_read.get(&purifier, &raw)?, "<p><strong>Note</strong></p>");

    // Round-trip legacy Shift_JIS bytes explicitly.
    let sjis = Purifier::new(Some(PurifierConfig::default().with_encoding("Shift_JIS")))?;
    let encoded = sjis.clean_bytes(b"<p>Note &#165; 100</p>", None)?;
    assert_eq!(encoded, b"<p>Note &#165; 100</p>");
    Ok(())
}
```
