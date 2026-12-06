//! Quick start with the packaged rich-text policy.

use laravel_rust_purifier::{Purifier, PurifierConfig, PurifierError};

fn main() -> Result<(), PurifierError> {
    let purifier = Purifier::new(Some(PurifierConfig::default()))?;
    let html = purifier.clean("<strong>Field notes</strong>", None)?;
    assert_eq!(html, "<p><strong>Field notes</strong></p>");
    println!("{html}");
    Ok(())
}
