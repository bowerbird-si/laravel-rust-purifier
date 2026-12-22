//! Native policy boundaries and stable HTML body serialization.

use laravel_rust_purifier_core::{
    DirectiveMap, Policy, PolicySelector, Purifier, PurifierConfig, PurifierError, ResourceLimits,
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

#[test]
fn resource_limits_defaults_and_validation() -> Test {
    let defaults = ResourceLimits::default();
    assert_eq!(defaults.max_bytes(), 1024 * 1024);
    assert_eq!(defaults.max_nodes(), 8_192);
    assert_eq!(defaults.max_markup(), 8_192);
    assert_eq!(defaults.max_tag_attrs(), 128);
    assert_eq!(defaults.max_total_attrs(), 8_192);
    assert_eq!(defaults.max_depth(), 128);

    let default_purifier = Purifier::new(Some(PurifierConfig::default()))?;
    assert_eq!(default_purifier.resource_limits(), defaults);
    assert_eq!(default_purifier.default_policy().resource_limits(), defaults);

    let ceilings = defaults
        .with_max_bytes(64 * 1024 * 1024)
        .with_max_nodes(1_048_576)
        .with_max_markup(1_048_576)
        .with_max_tag_attrs(4_096)
        .with_max_total_attrs(1_048_576)
        .with_max_depth(512);
    let max_purifier = Purifier::new(Some(PurifierConfig::default().with_resource_limits(ceilings)))?;
    assert_eq!(max_purifier.resource_limits(), ceilings);
    assert_eq!(max_purifier.default_policy().resource_limits(), ceilings);
    let max_policy = Policy::from_directives(&DirectiveMap::new())?.with_resource_limits(ceilings)?;
    assert_eq!(max_policy.resource_limits(), ceilings);

    let invalid_cases = [
        defaults.with_max_bytes(0),
        defaults.with_max_bytes(64 * 1024 * 1024 + 1),
        defaults.with_max_nodes(0),
        defaults.with_max_nodes(1_048_576 + 1),
        defaults.with_max_markup(0),
        defaults.with_max_markup(1_048_576 + 1),
        defaults.with_max_tag_attrs(0),
        defaults.with_max_tag_attrs(4_096 + 1),
        defaults.with_max_total_attrs(0),
        defaults.with_max_total_attrs(1_048_576 + 1),
        defaults.with_max_depth(0),
        defaults.with_max_depth(512 + 1),
    ];
    for limits in invalid_cases {
        let config = PurifierConfig::default().with_resource_limits(limits);
        assert_eq!(
            Purifier::new(Some(config)).err(),
            Some(PurifierError::InvalidSetting("resource_limits".into())),
            "Purifier::new should reject {limits:?}"
        );
        let standalone = Policy::from_directives(&DirectiveMap::new())?;
        assert_eq!(
            standalone.with_resource_limits(limits).err(),
            Some(PurifierError::InvalidSetting("resource_limits".into())),
            "Policy::with_resource_limits should reject {limits:?}"
        );
    }
    Ok(())
}

#[test]
fn raised_resource_limits_handle_large_documents_and_tables() -> Test {
    let default_purifier = Purifier::new(Some(PurifierConfig::default()))?;

    // Large table past the default 8,192 node and markup budgets.
    let mut table = String::from("<table>");
    for row in 0..1_200 {
        table.push_str("<tr>");
        for col in 0..4 {
            table.push_str(&format!("<td title=\"c{col}\" class=\"cell\">R{row}C{col}</td>"));
        }
        table.push_str("</tr>");
    }
    table.push_str("</table><script>alert(1)</script>");
    let wiki_policy = inline(json!({
        "HTML.Allowed": "table,tr,td[class|title],p"
    }));
    assert_eq!(
        default_purifier.clean(&table, wiki_policy.as_ref()),
        Err(PurifierError::ResourceLimit)
    );

    // Payload past the default 1 MiB byte budget.
    let over_one_mib = format!("<p>{}</p><script>bad()</script>", "a".repeat(1024 * 1024 + 512));
    assert_eq!(
        default_purifier.clean(&over_one_mib, wiki_policy.as_ref()),
        Err(PurifierError::ResourceLimit)
    );

    let limits = ResourceLimits::default()
        .with_max_bytes(2 * 1024 * 1024)
        .with_max_nodes(32_768)
        .with_max_markup(32_768)
        .with_max_total_attrs(32_768);
    let large_purifier = Purifier::new(Some(PurifierConfig::default().with_resource_limits(limits)))?;
    assert_eq!(large_purifier.resource_limits(), limits);

    let cleaned_table = large_purifier.clean(&table, wiki_policy.as_ref())?;
    assert!(cleaned_table.starts_with("<table><tr><td "));
    assert!(cleaned_table.contains("R1199C3"));
    assert!(!cleaned_table.contains("<script"));
    assert_eq!(
        large_purifier.clean(&cleaned_table, wiki_policy.as_ref())?,
        cleaned_table
    );

    let cleaned_large = large_purifier.clean(&over_one_mib, wiki_policy.as_ref())?;
    assert_eq!(cleaned_large.len(), 1024 * 1024 + 512 + 7);
    assert!(!cleaned_large.contains("<script"));
    assert_eq!(
        large_purifier.clean(&cleaned_large, wiki_policy.as_ref())?,
        cleaned_large
    );
    assert_eq!(
        large_purifier.clean_bytes(over_one_mib.as_bytes(), wiki_policy.as_ref())?,
        cleaned_large.as_bytes()
    );

    // Raised budget still enforces its new ceiling fail-closed.
    let over_two_mib = format!("<p>{}</p>", "a".repeat(2 * 1024 * 1024));
    assert_eq!(
        large_purifier.clean(&over_two_mib, wiki_policy.as_ref()),
        Err(PurifierError::ResourceLimit)
    );
    Ok(())
}

#[test]
fn tightened_resource_limits_apply_to_all_entry_points_and_minimal_bounds() -> Test {
    // 1. Tightened max_bytes applies to clean, clean_bytes (input and escaped output),
    // clean_value, clean_with_hook, and standalone Policy.
    let byte_limits = ResourceLimits::default().with_max_bytes(32);
    let purifier = Purifier::new(Some(
        PurifierConfig::default()
            .with_finalize(false)
            .with_resource_limits(byte_limits),
    ))?;
    assert_eq!(purifier.clean("<b>Oak</b>", None)?, "<p><b>Oak</b></p>");
    assert_eq!(
        purifier.clean(&"x".repeat(33), None),
        Err(PurifierError::ResourceLimit)
    );
    // Input fits (28 bytes), but AutoParagraph adds "<p>...</p>" (35 bytes > 32).
    assert_eq!(
        purifier.clean(&"x".repeat(28), None),
        Err(PurifierError::ResourceLimit)
    );
    assert_eq!(
        purifier.clean_bytes(&[b'x'; 33], None),
        Err(PurifierError::ResourceLimit)
    );
    assert_eq!(
        purifier.clean_value(&json!(["1234567890", "1234567890"]), None),
        Err(PurifierError::ResourceLimit)
    );
    assert_eq!(
        purifier.clean_with_hook(
            &json!("12345678901234567890"),
            Some(&PolicySelector::Default),
            |ed| ed.set("AutoFormat.AutoParagraph", json!(false)),
        ),
        Err(PurifierError::ResourceLimit)
    );

    // Legacy escaping byte cap uses the configured max_bytes too:
    // Big5 0x88 0x62 decodes to 4 UTF-8 bytes (U+00CA U+0304) and escapes to 12 bytes (&#202;&#772;).
    // Two sequences fit input (11 B) and cleaned UTF-8 (15 B), but escaped output is 31 B.
    let big5_tight = Purifier::new(Some(
        PurifierConfig::default()
            .with_encoding("Big5")
            .with_resource_limits(ResourceLimits::default().with_max_bytes(24)),
    ))?;
    let big5_input = b"<p>\x88\x62\x88\x62</p>";
    assert_eq!(
        big5_tight.clean_bytes(big5_input, None),
        Err(PurifierError::ResourceLimit)
    );
    let big5_fit = Purifier::new(Some(
        PurifierConfig::default()
            .with_encoding("Big5")
            .with_resource_limits(ResourceLimits::default().with_max_bytes(31)),
    ))?;
    assert_eq!(
        big5_fit.clean_bytes(big5_input, None)?,
        b"<p>&#202;&#772;&#202;&#772;</p>"
    );

    // Final encoded byte cap catches encodings like GB18030 that can expand
    // a UTF-8 character (U+0100 is 2 bytes in UTF-8, 4 bytes in GB18030).
    let (gb_input, _, failed) = encoding_rs::GB18030.encode("ĀĀĀĀ");
    assert!(!failed);
    assert_eq!(gb_input.len(), 16);
    // Decoded UTF-8 is 8 B, cleaned "<p>ĀĀĀĀ</p>" is 15 B, but GB18030 encoded output is 23 B.
    let gb_tight = Purifier::new(Some(
        PurifierConfig::default()
            .with_encoding("GB18030")
            .with_resource_limits(ResourceLimits::default().with_max_bytes(20)),
    ))?;
    assert_eq!(
        gb_tight.clean_bytes(&gb_input, None),
        Err(PurifierError::ResourceLimit)
    );
    let gb_fit = Purifier::new(Some(
        PurifierConfig::default()
            .with_encoding("GB18030")
            .with_resource_limits(ResourceLimits::default().with_max_bytes(23)),
    ))?;
    let gb_cleaned = gb_fit.clean_bytes(&gb_input, None)?;
    assert_eq!(gb_cleaned.len(), 23);
    assert_eq!(gb_fit.clean_bytes(&gb_cleaned, None)?, gb_cleaned);

    // 2. Standalone Policy::with_resource_limits enforces tightened limits.
    let policy = Policy::from_directives(&DirectiveMap::new())?
        .with_resource_limits(ResourceLimits::default().with_max_bytes(16))?;
    assert_eq!(policy.clean("<b>Oak</b>")?, "<b>Oak</b>");
    assert_eq!(policy.clean(&"x".repeat(17)), Err(PurifierError::ResourceLimit));

    // 3. Individual limits: max_nodes, max_markup, max_tag_attrs, max_total_attrs, max_depth.
    let node_limited = Purifier::new(Some(
        PurifierConfig::default().with_resource_limits(ResourceLimits::default().with_max_nodes(6)),
    ))?;
    assert_eq!(node_limited.clean("Oak", None)?, "<p>Oak</p>");
    assert_eq!(
        node_limited.clean("<br>a<br>b<br>c", None),
        Err(PurifierError::ResourceLimit)
    );

    let markup_limited = Purifier::new(Some(
        PurifierConfig::default().with_resource_limits(ResourceLimits::default().with_max_markup(4)),
    ))?;
    assert_eq!(markup_limited.clean("<b>Oak</b>", None)?, "<p><b>Oak</b></p>");
    assert_eq!(
        markup_limited.clean("<p><b><i>Oak</i></b></p>", None),
        Err(PurifierError::ResourceLimit)
    );

    let tag_attr_limited = Purifier::new(Some(
        PurifierConfig::default().with_resource_limits(ResourceLimits::default().with_max_tag_attrs(2)),
    ))?;
    assert_eq!(
        tag_attr_limited.clean(r#"<a href="/a" title="A">Oak</a>"#, None)?,
        r#"<p><a href="/a" title="A">Oak</a></p>"#
    );
    assert_eq!(
        tag_attr_limited.clean(r#"<a href="/a" title="A" data-x="1">Oak</a>"#, None),
        Err(PurifierError::ResourceLimit)
    );

    let total_attr_limited = Purifier::new(Some(
        PurifierConfig::default().with_resource_limits(ResourceLimits::default().with_max_total_attrs(2)),
    ))?;
    assert_eq!(
        total_attr_limited.clean(r#"<a href="/a">A</a><a href="/b">B</a>"#, None)?,
        r#"<p><a href="/a">A</a><a href="/b">B</a></p>"#
    );
    assert_eq!(
        total_attr_limited.clean(r#"<a href="/a" title="A">A</a><a href="/b">B</a>"#, None),
        Err(PurifierError::ResourceLimit)
    );

    let depth_limited = Purifier::new(Some(
        PurifierConfig::default().with_resource_limits(ResourceLimits::default().with_max_depth(3)),
    ))?;
    assert_eq!(depth_limited.clean("<p>Oak</p>", None)?, "<p>Oak</p>");
    assert_eq!(
        depth_limited.clean("<div><p>Oak</p></div>", None),
        Err(PurifierError::ResourceLimit)
    );
    assert_eq!(
        depth_limited.clean_value(&json!([[[["Oak"]]]]), None),
        Err(PurifierError::ResourceLimit)
    );
    assert_eq!(
        depth_limited.clean_value(&json!([[["Oak"]]]), None)?,
        json!([[["<p>Oak</p>"]]])
    );

    // 4. Verify the max_depth ceiling (512) safely handles both recursive JSON
    // clean_value and nested HTML without overflowing the stack.
    let max_depth_purifier = Purifier::new(Some(
        PurifierConfig::default().with_resource_limits(ResourceLimits::default().with_max_depth(512)),
    ))?;
    let mut at_ceiling = json!("Oak");
    let mut expected_at_ceiling = json!("<p>Oak</p>");
    for _ in 0..512 {
        at_ceiling = json!([at_ceiling]);
        expected_at_ceiling = json!([expected_at_ceiling]);
    }
    assert_eq!(
        max_depth_purifier.clean_value(&at_ceiling, None)?,
        expected_at_ceiling
    );
    assert_eq!(
        max_depth_purifier.clean_value(&json!([at_ceiling]), None),
        Err(PurifierError::ResourceLimit)
    );
    let html_at_ceiling = format!("{}Oak{}", "<div>".repeat(510), "</div>".repeat(510));
    assert_eq!(max_depth_purifier.clean(&html_at_ceiling, None)?, html_at_ceiling);
    let html_past_ceiling = format!("{}Oak{}", "<div>".repeat(511), "</div>".repeat(511));
    assert_eq!(
        max_depth_purifier.clean(&html_past_ceiling, None),
        Err(PurifierError::ResourceLimit)
    );

    // 5. Minimal limit value of 1 must fail closed cleanly without panicking.
    let minimal = ResourceLimits::default()
        .with_max_bytes(1)
        .with_max_nodes(1)
        .with_max_markup(1)
        .with_max_tag_attrs(1)
        .with_max_total_attrs(1)
        .with_max_depth(1);
    let min_purifier = Purifier::new(Some(PurifierConfig::default().with_resource_limits(minimal)))?;
    assert_eq!(min_purifier.clean("", None), Err(PurifierError::ResourceLimit));
    assert_eq!(min_purifier.clean("a", None), Err(PurifierError::ResourceLimit));
    Ok(())
}
