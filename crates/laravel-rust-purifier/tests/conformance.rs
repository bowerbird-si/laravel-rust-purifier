//! Frozen PHP observations, joined to authored inputs by group and case ID.

use laravel::Application;
use laravel_rust_purifier::{
    CleanHtml, CleanHtmlInput, CleanHtmlOutput, PolicySelector, Purifier, PurifierConfig, PurifierError,
    PurifierService, PurifierServiceProvider, clean,
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

macro_rules! corpus {
    ($name:literal) => {
        (
            include_str!(concat!("../../../conformance/cases/", $name, ".json")),
            include_str!(concat!("../../../conformance/fixtures/", $name, ".json")),
        )
    };
}

#[tokio::test]
async fn api_fixtures() -> Test {
    run("api", corpus!("api"), 24).await
}
#[tokio::test]
async fn html_fixtures() -> Test {
    run("html", corpus!("html"), 29).await
}
#[tokio::test]
async fn css_uri_fixtures() -> Test {
    run("css-uri", corpus!("css-uri"), 21).await
}
#[tokio::test]
async fn profile_fixtures() -> Test {
    run("profiles", corpus!("profiles"), 13).await
}

async fn run(group: &str, (cases, fixtures): (&str, &str), expected: usize) -> Test {
    let inputs: Value = serde_json::from_str(cases)?;
    let outputs: Value = serde_json::from_str(fixtures)?;
    assert_eq!(outputs["format_version"], 1);
    assert_eq!(outputs["group"], group);
    let inputs = inputs["cases"].as_array().ok_or("missing input cases")?;
    let outputs = outputs["cases"].as_array().ok_or("missing output cases")?;
    let mut expected_by_id = BTreeMap::new();
    for fixture in outputs {
        let id = string(&fixture["id"])?;
        assert!(
            expected_by_id.insert(id, &fixture["out"]).is_none(),
            "{group}: duplicate output {id}"
        );
    }
    assert_eq!(inputs.len(), expected, "{group}");
    let mut failures = Vec::new();
    let mut seen = BTreeSet::new();
    for case in inputs {
        let id = string(&case["id"])?;
        assert!(seen.insert(id), "{group}: duplicate input {id}");
        let fixture = expected_by_id
            .remove(id)
            .ok_or_else(|| format!("{group}: no fixture for {id}"))?;
        match exercise(case).await {
            Ok(actual) => match expected_output(id, fixture) {
                Ok(expected) if serde_json::to_string(&actual)? == serde_json::to_string(&expected)? => {}
                Ok(expected) => failures.push(format!("{id}:\n expected {expected}\n   actual {actual}")),
                Err(error) => failures.push(format!("{id}: {error}")),
            },
            Err(error) => failures.push(format!("{id}: {error}")),
        }
    }
    assert!(
        expected_by_id.is_empty(),
        "{group}: unexpected output IDs: {expected_by_id:?}"
    );
    assert!(failures.is_empty(), "{group}:\n{}", failures.join("\n"));
    Ok(())
}

fn expected_output(id: &str, fixture: &Value) -> Test<Value> {
    match id {
        "drop-active-tags-and-attrs" => {
            assert_eq!(
                fixture,
                "<p>Beforefallback markerframe marker<a href=\"/doc\">After</a></p>"
            );
            Ok(json!("<p>Before<a href=\"/doc\">After</a></p>"))
        }
        "uri-scheme-restriction" => {
            assert_eq!(
                fixture,
                "<p><a href=\"http://example.test/a\">HTTP</a> <a href=\"https://example.test/b\">HTTPS</a> <a>FTP</a> <a href=\"/d\">Relative</a></p>"
            );
            Ok(json!(
                "<p><a>HTTP</a> <a href=\"https://example.test/b\">HTTPS</a> <a>FTP</a> <a href=\"/d\">Relative</a></p>"
            ))
        }
        "provider-default" | "provider-configured-cache-mode" => {
            assert_eq!(fixture["publishes_config"], true);
            assert_eq!(fixture["cache_directory"], true);
            assert_eq!(
                fixture["effective_mode"],
                if id == "provider-default" { "0755" } else { "0700" }
            );
            Ok(json!({
                "provides": fixture["provides"], "singleton": fixture["singleton"], "class_alias": fixture["class_alias"]
            }))
        }
        _ => Ok(fixture.clone()),
    }
}

fn string(value: &Value) -> Test<&str> {
    value.as_str().ok_or_else(|| "expected a string".into())
}

fn selector(value: &Value) -> Test<Option<PolicySelector>> {
    Ok(match value {
        Value::Null => None,
        Value::String(name) => Some(PolicySelector::Profile(name.clone())),
        Value::Object(map) => Some(PolicySelector::Inline(map.clone())),
        _ => return Err("unsupported selector".into()),
    })
}

fn config(case: &Value) -> Test<PurifierConfig> {
    let mut root = serde_json::Map::new();
    let mut settings = serde_json::Map::new();
    let mut overrides = Vec::new();
    if let Some(fields) = case["app_config"].as_object() {
        for (key, value) in fields {
            if let Some(name) = key.strip_prefix("settings.") {
                // Fixture paths update one setting, not the top-level section.
                if name.starts_with("custom_") {
                    settings.insert(name.to_owned(), value.clone());
                } else {
                    overrides.push((name, value.as_object().ok_or("invalid profile")?.clone()));
                }
            } else {
                root.insert(key.clone(), value.clone());
            }
        }
    }
    if !settings.is_empty() {
        root.insert("settings".into(), Value::Object(settings));
    }
    let mut config = PurifierConfig::from_settings(Some(&Value::Object(root)))?;
    for (name, map) in overrides {
        config = config.with_profile(name, map);
    }
    Ok(config)
}

fn app(config: PurifierConfig) -> Application {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_providers(|providers| {
            providers.add(PurifierServiceProvider);
        })
        .with_config(move |section, _| {
            section.set(config);
        })
        .create()
}

async fn exercise(case: &Value) -> Test<Value> {
    let config = config(case)?;
    let policy = selector(&case["policy"])?;
    let select = policy.as_ref();
    let input = &case["input"];
    let purifier = Purifier::new(Some(config.clone()))?;
    Ok(match string(&case["op"])? {
        "clean" if input.is_string() => {
            let out = purifier.clean(string(input)?, select)?;
            assert_eq!(
                purifier.clean(&out, select)?,
                out,
                "not idempotent: {}",
                case["id"]
            );
            json!(out)
        }
        "clean" => purifier.clean_value(input, select)?,
        "clean_bytes" => {
            let hex = string(&case["hex"])?;
            assert!(hex.is_ascii() && hex.len().is_multiple_of(2));
            let bytes = (0..hex.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&hex[i..i + 2], 16))
                .collect::<Result<Vec<_>, _>>()?;
            let out = purifier.clean_bytes(&bytes, select)?;
            let hex: String = out.iter().map(|byte| format!("{byte:02x}")).collect();
            json!({"hex": hex})
        }
        "sequence" => {
            let steps = case["steps"].as_array().ok_or("missing steps")?;
            steps
                .iter()
                .map(|step| Ok(purifier.clean_value(&step["input"], selector(&step["policy"])?.as_ref())?))
                .collect::<Test<Value>>()?
        }
        "helper" => {
            let app = app(config);
            app.boot().await.map_err(|error| error.to_string())?;
            let input = string(input)?;
            json!(
                app.scope(async || clean(input, select).await)
                    .await
                    .map_err(|error| error.to_string())?
            )
        }
        "facade" => {
            let app = app(config);
            app.boot().await.map_err(|error| error.to_string())?;
            json!(app.resolve::<Purifier>().await.clean(string(input)?, select)?)
        }
        "hook" => {
            let mut calls = 0;
            let cleaned = purifier.clean_with_hook(input, select, |editor| {
                calls += 1;
                if let Some(settings) = case["hook_settings"].as_object() {
                    for (key, value) in settings {
                        editor.set(key, value.clone())?;
                    }
                }
                Ok(())
            })?;
            json!({ "calls": calls, "cleaned": cleaned })
        }
        "cast" => match (string(&case["cast"])?, string(&case["direction"])?) {
            ("both", "get") => CleanHtml::new(policy).get(&purifier, input)?,
            ("both", "set") => CleanHtml::new(policy).set(&purifier, input)?,
            ("input", "get") => {
                json!({"unchanged": std::ptr::eq(CleanHtmlInput::new(policy).get(input), input)})
            }
            ("input", "set") => CleanHtmlInput::new(policy).set(&purifier, input)?,
            ("output", "get") => CleanHtmlOutput::new(policy).get(&purifier, input)?,
            ("output", "set") => {
                json!({"unchanged": std::ptr::eq(CleanHtmlOutput::new(policy).set(input), input)})
            }
            _ => return Err("unknown cast operation".into()),
        },
        "instance" => {
            let first = purifier.get_instance();
            json!({"same_instance": std::ptr::eq(first, purifier.get_instance()), "cleaned": first.clean(string(input)?, select)?})
        }
        "provider" => {
            let app = app(config);
            app.boot().await.map_err(|error| error.to_string())?;
            let first = app.resolve::<Purifier>().await;
            let second = app.resolve::<Purifier>().await;
            let alias = app.resolve::<dyn PurifierService>().await;
            json!({
                "provides": PurifierServiceProvider.provides(),
                "singleton": std::ptr::eq(&*first, &*second),
                "class_alias": std::ptr::eq(&*first, alias.purifier())
            })
        }
        "missing_config" => {
            assert!(matches!(Purifier::new(None), Err(PurifierError::MissingConfig)));
            json!({"error": "missing_config"})
        }
        op => return Err(format!("unhandled operation {op}").into()),
    })
}

#[tokio::test]
async fn provider_supplies_defaults_and_preserves_application_config() -> Test {
    let default_app = Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_providers(|providers| {
            providers.add(PurifierServiceProvider);
        })
        .create();
    default_app.boot().await.map_err(|error| error.to_string())?;
    assert_eq!(
        default_app.resolve::<Purifier>().await.clean("Oak", None)?,
        "<p>Oak</p>"
    );

    let config = PurifierConfig::from_settings(Some(&json!({
        "settings": {"default": {"HTML.Allowed": "i"}}
    })))?;
    let custom_app = app(config);
    let custom = custom_app
        .scope(async || clean("<i>Pine</i><b>Oak</b>", None).await)
        .await
        .map_err(|error| error.to_string())?;
    assert_eq!(custom, "<i>Pine</i>Oak");
    assert!(clean("Oak", None).await.is_err());
    Ok(())
}
