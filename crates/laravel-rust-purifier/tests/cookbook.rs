//! Verified recipes from `docs/cookbook.md`.

use laravel::Application;
use laravel_rust_purifier::{
    CleanHtml, CleanHtmlInput, CleanHtmlOutput, DirectiveMap, PolicySelector, Purifier, PurifierConfig,
    PurifierError, PurifierServiceProvider, ResourceLimits,
};
use serde_json::{Value, json};

#[test]
fn checks_exact_profile_names_after_settings_replace_packaged_profiles() -> Result<(), PurifierError> {
    let config = PurifierConfig::from_settings(Some(&json!({
        "settings": {"wiki": {"HTML.Allowed": "p,strong"}}
    })))?;
    let purifier = Purifier::new(Some(config))?;

    assert!(purifier.has_profile("wiki"));
    assert!(!purifier.has_profile("default"));
    assert!(!purifier.has_profile("youtube"));
    assert!(!purifier.has_profile("unknown"));
    assert!(!purifier.has_profile(""));
    Ok(())
}

#[test]
fn recipe_wiki_profile_https_and_prefixed_ids() -> Result<(), PurifierError> {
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

    // Duplicate IDs are dropped per fragment, http:// is removed under HTTPS-only,
    // external links receive target="_blank" and safe rel tokens, and <script> is stripped.
    assert!(cleaned.contains(r#"<h2 id="doc-intro">Guide</h2>"#));
    assert!(cleaned.contains("<p>Read "));
    assert!(cleaned.contains(r#"href="https://example.test/docs""#));
    assert!(cleaned.contains(r#"target="_blank""#));
    assert!(cleaned.contains("noopener"));
    assert!(cleaned.contains("nofollow"));
    assert!(!cleaned.contains("http://insecure.test/"));
    assert!(!cleaned.contains("<script"));

    // Re-cleaning an already-cleaned fragment is idempotent (prefix is not doubled).
    assert_eq!(purifier.clean(&cleaned, Some(&selector))?, cleaned);
    Ok(())
}

#[test]
fn recipe_youtube_and_anchored_iframes() -> Result<(), PurifierError> {
    let purifier = Purifier::new(Some(PurifierConfig::default()))?;
    let youtube = PolicySelector::Profile("youtube".into());

    let valid = r#"<iframe src="https://www.youtube.com/embed/demo123"></iframe>"#;
    assert_eq!(purifier.clean(valid, Some(&youtube))?, valid);

    // Non-embed paths and lookalike hostnames have their src stripped.
    let spoofed = r#"<iframe src="https://www.youtube.com.evil.example/embed/demo123"></iframe>"#;
    assert_eq!(purifier.clean(spoofed, Some(&youtube))?, "<iframe></iframe>");

    // Unanchored custom iframe patterns are rejected explicitly.
    let mut bad = DirectiveMap::new();
    bad.insert("HTML.SafeIframe".into(), json!(true));
    bad.insert("URI.SafeIframeRegexp".into(), json!("player\\.example\\.test"));
    assert_eq!(
        purifier.clean("<iframe></iframe>", Some(&PolicySelector::Inline(bad))),
        Err(PurifierError::InvalidIframePattern)
    );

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

#[test]
fn recipe_nested_json_and_ignore_non_strings() -> Result<(), PurifierError> {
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

#[test]
fn recipe_per_call_policy_hook() -> Result<(), PurifierError> {
    // Finalized configs (the default) reject directive mutations in hooks.
    let finalized = Purifier::new(Some(PurifierConfig::default()))?;
    assert_eq!(
        finalized.clean_with_hook(&json!("<b>Note</b>"), Some(&PolicySelector::Default), |ed| {
            ed.set("HTML.Allowed", json!("b"))
        }),
        Err(PurifierError::FinalizedPolicy)
    );

    // Disable finalize to allow per-call edits for explicit scalar selectors.
    let editable = Purifier::new(Some(PurifierConfig::default().with_finalize(false)))?;
    let out = editable.clean_with_hook(
        &json!("<b>Bold</b> <i>Italic</i>"),
        Some(&PolicySelector::Default),
        |editor| {
            assert!(!editor.is_finalized());
            editor.set("HTML.Allowed", json!("b"))?;
            editor.set("AutoFormat.AutoParagraph", json!(false))
        },
    )?;
    assert_eq!(out, Value::String("<b>Bold</b> Italic".into()));
    Ok(())
}

#[test]
fn recipe_custom_elements_and_attributes() -> Result<(), PurifierError> {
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

#[tokio::test]
async fn recipe_laravel_provider_casts_and_legacy_bytes() -> Result<(), PurifierError> {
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

    // Explicit legacy encoding round-trips via clean_bytes.
    let sjis = Purifier::new(Some(PurifierConfig::default().with_encoding("Shift_JIS")))?;
    let encoded = sjis.clean_bytes(b"<p>Note &#165; 100</p>", None)?;
    assert_eq!(encoded, b"<p>Note &#165; 100</p>");
    Ok(())
}

#[test]
fn recipe_custom_resource_limits_through_adapter() -> Result<(), PurifierError> {
    let limits = ResourceLimits::default()
        .with_max_bytes(2 * 1024 * 1024)
        .with_max_nodes(32_768)
        .with_max_markup(32_768)
        .with_max_total_attrs(32_768);
    let config = PurifierConfig::default().with_resource_limits(limits);
    let purifier = Purifier::new(Some(config))?;

    assert_eq!(purifier.resource_limits(), limits);
    let big = format!("<p>{}</p>", "a".repeat(1024 * 1024 + 64));
    let cleaned = purifier.clean(&big, None)?;
    assert_eq!(cleaned, big);
    Ok(())
}
