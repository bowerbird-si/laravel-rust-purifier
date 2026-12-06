# Getting started

Install `laravel-rust-purifier`, register its service provider in Laravel for Rust, and clean untrusted HTML fragments with typed profiles.

Add the crate from crates.io:

```sh
cargo add laravel-rust-purifier
```

Or add it to `Cargo.toml`:

```toml
[dependencies]
laravel-rust-purifier = "0.1"
```

Register the provider in your Laravel for Rust application:

```rust
use laravel::Application;
use laravel_rust_purifier::PurifierServiceProvider;

let app = Application::configure().with_providers(|providers| {
    providers.add(PurifierServiceProvider);
});
```

Call the helper in a request or other application scope. It uses the same
singleton as a handler that receives `Inject<Purifier>`.

```rust
let html = laravel_rust_purifier::clean("<strong>Field notes</strong>", None).await?;
assert_eq!(html, "<p><strong>Field notes</strong></p>");
```

Without Laravel, depend on `laravel-rust-purifier-core` instead. Construct a
purifier with `Purifier::new(Some(PurifierConfig::default()))?` and call its
synchronous `clean` method.

## Configure a wiki profile

Use `PurifierConfig::with_profile` to add or replace an individual profile.
Install that typed configuration with the application builder's `with_config`.
Keep profile names, directives, regexes, and custom definitions under
application control.

```rust
use laravel_rust_purifier::{DirectiveMap, PolicySelector, PurifierConfig};
use serde_json::json;

let mut wiki = DirectiveMap::new();
wiki.insert("HTML.Allowed".into(), json!("h2,p,pre,code,table,tr,td,a[href]"));
let config = PurifierConfig::default().with_profile("wiki", wiki);
let app = app.with_config(move |sections, _| {
    sections.set(config);
});
let wiki = PolicySelector::Profile("wiki".into());
```

Pass `Some(&wiki)` to `clean`. Use `PolicySelector::Inline` to replace the
directives for one call. A missing selector or an empty inline map selects
the default. An unknown profile uses engine defaults, which differ from
the curated default. Validate profile choices at your application boundary.

Use `clean_bytes` for explicitly configured legacy encodings. The ordinary
string API always takes and returns UTF-8. Purification can reject a fragment
that exceeds its limits. Handle that error without displaying the original
unsanitized input as HTML.
