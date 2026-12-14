//! Native policy boundaries and stable HTML body serialization.

use laravel_rust_purifier_core::{
    DirectiveMap, Policy, PolicySelector, Purifier, PurifierConfig, PurifierError,
};
use serde_json::{Value, json};

type Test = Result<(), PurifierError>;

fn inline(value: Value) -> Option<PolicySelector> {
    value.as_object().cloned().map(PolicySelector::Inline)
}

#[test]
fn looks_up_configured_profiles_by_exact_nonempty_name() -> Test {
    let config = PurifierConfig::default()
        .with_profile("wiki", DirectiveMap::new())
        .with_profile("youtube", DirectiveMap::new())
        .with_profile("", DirectiveMap::new());
    let purifier = Purifier::new(Some(config))?;

    assert!(purifier.has_profile("default"));
    assert!(purifier.has_profile("test"));
    assert!(purifier.has_profile("youtube"));
    assert!(purifier.has_profile("wiki"));
    assert!(!purifier.has_profile("Wiki"));
    assert!(!purifier.has_profile("unknown"));
    assert!(!purifier.has_profile(""));
    Ok(())
}

#[test]
fn rejects_excessive_nesting() -> Test {
    let sanitizer = Purifier::new(Some(PurifierConfig::default()))?;
    let input = format!("{}Oak{}", "<div>".repeat(512), "</div>".repeat(512));
    assert_eq!(sanitizer.clean(&input, None), Err(PurifierError::ResourceLimit));
    assert_eq!(
        sanitizer.clean(&"x".repeat(1024 * 1024 + 1), None),
        Err(PurifierError::ResourceLimit)
    );
    let mut value = json!("Oak");
    for _ in 0..256 {
        value = json!([value]);
    }
    assert_eq!(
        sanitizer.clean_value(&value, None),
        Err(PurifierError::ResourceLimit)
    );
    Ok(())
}

#[test]
fn rejects_oversized_attribute_lists() -> Test {
    let purifier = Purifier::new(Some(PurifierConfig::default()))?;
    let attributes = (0..128).map(|i| format!(" data-note-{i}")).collect::<String>();
    assert_eq!(
        purifier.clean(&format!("<p{attributes}>Oak</p>"), None)?,
        "<p>Oak</p>"
    );
    assert_eq!(
        purifier.clean(&format!("<p title='>'{attributes}>Oak</p>"), None),
        Err(PurifierError::ResourceLimit)
    );

    // Each tag fits on its own, but the fragment has too many attributes.
    let tag = format!("<p{attributes}>Oak</p>");
    assert_eq!(
        purifier.clean(&tag.repeat(65), None),
        Err(PurifierError::ResourceLimit)
    );
    Ok(())
}

#[test]
fn rejects_excessive_tree_nodes() -> Test {
    let purifier = Purifier::new(Some(PurifierConfig::default()))?;
    // Each opening tag and separated text run requires a node. The input
    // itself fits both the markup and byte budgets and is not deeply nested.
    assert!(purifier.clean(&"<br>Oak".repeat(4093), None).is_ok());
    let input = "<br>Oak".repeat(4094);
    for tail in ["<br>Elm", "<template>Pine</template>"] {
        assert_eq!(
            purifier.clean(&format!("{input}{tail}"), None),
            Err(PurifierError::ResourceLimit)
        );
    }
    Ok(())
}

#[test]
fn legacy_encoding_preserves_quoted_font_family() -> Test {
    let input = r#"<p style="font-family: 'Oak &#165; Pine'">Note</p>"#;
    let utf8 = Purifier::new(Some(PurifierConfig::default()))?;
    let sanitized = utf8.clean(input, None)?;
    assert_eq!(
        sanitized,
        r#"<p style="font-family:&quot;Oak ¥ Pine&quot;;">Note</p>"#
    );

    for encoding in [encoding_rs::SHIFT_JIS, encoding_rs::EUC_JP] {
        let config = PurifierConfig::from_settings(Some(&json!({"encoding": encoding.name()})))?;
        let purifier = Purifier::new(Some(config))?;
        let bytes = purifier.clean_bytes(input.as_bytes(), None)?;
        assert!(!bytes.contains(&b'\\'));
        let decoded = encoding
            .decode_without_bom_handling_and_without_replacement(&bytes)
            .ok_or(PurifierError::UnsupportedEncoding)?;
        assert_eq!(decoded, sanitized.replace('¥', "&#165;"));
        assert_eq!(utf8.clean(&decoded, None)?, sanitized);
        assert_eq!(purifier.clean_bytes(&bytes, None)?, bytes);
    }
    Ok(())
}

#[test]
fn stable_output_and_per_fragment_ids() -> Test {
    let sanitizer = Purifier::new(Some(PurifierConfig::default()))?;
    let policy = inline(
        json!({"HTML.Allowed": "p[id],b,i,pre,table,tr,td,a[href|target|rel]",
        "Attr.EnableID": true, "Attr.IDPrefix": "note-", "HTML.TargetBlank": true, "HTML.Nofollow": true}),
    );
    for input in [
        "<p id=oak>A</p><p id=oak>B</p><p id=note-pine>C</p>",
        "<table>Label<tr><td>Oak<td>Pine</table>",
        "<b>Bold<i>Both</b>Pine</i>",
        "<!-- note --><pre>\n\nOak\nPine</pre>",
        "<a href='https://example.test/guide' target='_blank' rel='nofollow'>Oak</a>",
    ] {
        let once = sanitizer.clean(input, policy.as_ref())?;
        assert_eq!(once, sanitizer.clean(&once, policy.as_ref())?, "{input}");
    }
    let input = json!(["<p id=oak>A</p>", {"nested": "<p id=oak>B</p>"}]);
    let output = sanitizer.clean_value(&input, policy.as_ref())?;
    assert_eq!(
        output,
        json!(["<p id=\"note-oak\">A</p>", {"nested": "<p id=\"note-oak\">B</p>"}])
    );
    Ok(())
}

#[test]
fn policy_boundaries_are_independent() -> Test {
    let sanitizer = Purifier::new(Some(PurifierConfig::default()))?;
    let policy = inline(json!({
        "HTML.Allowed": "p[style],a[href|target|rel],img[src|alt]",
        "CSS.AllowedProperties": ["color","font-weight"],
        "URI.AllowedSchemes": ["https"]
    }));
    let input = r#"<p style="\63 olor:R\45 D; font-weight:normal; font-weight:var(--weight);" onclick="note">Oak<a href="http://example.test/">Guide</a></p>"#;
    assert_eq!(
        sanitizer.clean(input, policy.as_ref())?,
        "<p style=\"color:#FF0000;font-weight:normal;\">Oak<a>Guide</a></p>"
    );
    assert_eq!(sanitizer.clean("<p>Oak<object>Object fallback</object><iframe>Frame fallback</iframe><svg><title>Foreign text</title></svg></p>", policy.as_ref())?, "<p>Oak</p>");
    assert_eq!(
        sanitizer.clean(
            "<p><a href='/guide' target='_blank' rel='opener ugc'>Guide</a></p>",
            policy.as_ref()
        )?,
        "<p><a href=\"/guide\" target=\"_blank\" rel=\"ugc noreferrer noopener\">Guide</a></p>"
    );
    Ok(())
}

#[test]
fn iframe_policy_requires_an_anchored_pattern() -> Test {
    let sanitizer = Purifier::new(Some(PurifierConfig::default()))?;
    let policy = inline(json!({"HTML.SafeIframe": true, "URI.SafeIframeRegexp": "video"}));
    assert_eq!(
        sanitizer.clean("<iframe></iframe>", policy.as_ref()),
        Err(PurifierError::InvalidIframePattern)
    );
    let youtube = PolicySelector::Profile("youtube".into());
    let allowed = "<iframe src=\"https://www.youtube.com/embed/demo\"></iframe>";
    assert_eq!(sanitizer.clean(allowed, Some(&youtube))?, allowed);
    for url in [
        "https://www.youtube.com/watch/demo",
        "https://www.youtube.com.evil.example/embed/abc",
    ] {
        let input = format!(r#"<iframe src="{url}"></iframe>"#);
        assert_eq!(sanitizer.clean(&input, Some(&youtube))?, "<iframe></iframe>");
    }
    Ok(())
}

#[test]
fn hook_finalization_and_errors() -> Test {
    let service = Purifier::new(Some(PurifierConfig::default()))?;
    let input = json!("Oak");
    let explicit = Some(&PolicySelector::Default);
    assert_eq!(
        service.clean_with_hook(&input, explicit, |editor| {
            assert!(editor.is_finalized());
            editor.set("HTML.Allowed", json!("b"))
        }),
        Err(PurifierError::FinalizedPolicy)
    );
    assert_eq!(
        service.clean_with_hook(&input, explicit, |_| Err(PurifierError::HookRejected)),
        Err(PurifierError::HookRejected)
    );
    assert_eq!(
        service.clean_with_hook(&input, None, |_| Err(PurifierError::HookRejected))?,
        "<p>Oak</p>"
    );
    assert_eq!(service.clean("Oak", None)?, "<p>Oak</p>");
    Ok(())
}

#[test]
fn hook_runs_before_bypassing_non_string_scalars() -> Test {
    let config = PurifierConfig::from_settings(Some(&json!({"ignoreNonStrings": true})))?;
    let service = Purifier::new(Some(config))?;
    let explicit = Some(&PolicySelector::Default);
    for input in [json!(42), json!(false), Value::Null] {
        let mut calls = 0;
        assert_eq!(
            service.clean_with_hook(&input, explicit, |_| {
                calls += 1;
                Ok(())
            })?,
            input
        );
        assert_eq!(calls, 1);
        assert_eq!(
            service.clean_with_hook(&input, explicit, |_| Err(PurifierError::HookRejected)),
            Err(PurifierError::HookRejected)
        );
    }
    for input in [json!([42]), json!({"value": 42})] {
        assert_eq!(
            service.clean_with_hook(&input, explicit, |_| Err(PurifierError::HookRejected))?,
            input
        );
    }
    Ok(())
}

#[test]
fn settings_replace_packaged_profiles() -> Test {
    let config = PurifierConfig::from_settings(Some(&json!({
        "settings": {"default": {"HTML.Allowed": "b"}}
    })))?;
    let service = Purifier::new(Some(config))?;
    assert_eq!(service.clean("<b>Oak</b><i>Pine</i>", None)?, "<b>Oak</b>Pine");
    assert_eq!(
        service.clean("<p id=oak>Oak</p>", Some(&PolicySelector::Profile("test".into())))?,
        "<p>Oak</p>"
    );
    let settings = json!({"HTML.Doctype": 42});
    let directives = settings.as_object().cloned().unwrap_or_default();
    assert!(matches!(
        Policy::from_directives(&directives),
        Err(PurifierError::InvalidSetting(_))
    ));
    Ok(())
}

#[test]
fn definition_extensions_obey_required_attributes_and_allowlists() -> Test {
    let config = PurifierConfig::from_settings(Some(&json!({
        "settings": {
            "custom_elements": [["garden-note", "Block", "Inline", "Common"]],
            "custom_attributes": [["garden-note", "tone", "Enum#quiet,loud", true], ["*", "data-state", "Enum#draft,final"]]
        }
    })))?;
    let service = Purifier::new(Some(config))?;
    let allow = inline(json!({"HTML.Allowed": "garden-note[tone|data-state],p[data-state]"}));
    let input = "<garden-note tone=quiet data-state=draft>Oak</garden-note><garden-note>Pine</garden-note><p data-state=final>Elm</p>";
    assert_eq!(
        service.clean(input, allow.as_ref())?,
        "<garden-note tone=\"quiet\" data-state=\"draft\">Oak</garden-note><p data-state=\"final\">Elm</p>"
    );
    let omit = inline(json!({"HTML.Allowed": "garden-note,p"}));
    assert_eq!(service.clean(input, omit.as_ref())?, "<p>Elm</p>");
    Ok(())
}

#[test]
fn clean_bytes_rejects_unrepresentable_raw_text_in_allowed_iframe() -> Test {
    let config = PurifierConfig::from_settings(Some(&json!({
        "encoding": "Big5"
    })))?;
    let service = Purifier::new(Some(config))?;
    let youtube = Some(PolicySelector::Profile("youtube".to_owned()));

    // Big5 0x88 0x62 decodes to U+00CA U+0304, which the Big5 encoder cannot emit directly.
    // Inside normal text, numeric HTML references decode back to the same text and stay idempotent.
    let normal = service.clean_bytes(b"<p>\x88\x62</p>", None)?;
    assert_eq!(normal, b"<p>&#202;&#772;</p>");
    assert_eq!(service.clean_bytes(&normal, None)?, normal);

    // Inside an allowed iframe, HTML5 parses children as raw text so numeric references would alter
    // the text and break re-sanitization; reject cleanly on the first call instead.
    let iframe_input = b"<iframe src=\"https://www.youtube.com/embed/abc\">\x88\x62</iframe>";
    assert!(matches!(
        service.clean_bytes(iframe_input, youtube.as_ref()),
        Err(PurifierError::UnrepresentableOutput)
    ));
    Ok(())
}
