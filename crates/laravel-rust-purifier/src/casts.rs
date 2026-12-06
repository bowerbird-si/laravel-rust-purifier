use crate::{PolicySelector, Purifier, PurifierError};
use serde_json::Value;

/// PHP's CleanHtml cast, which cleans both reads and writes.
///
/// ```
/// use laravel_rust_purifier::{CleanHtml, Purifier, PurifierConfig};
/// let service = Purifier::new(Some(PurifierConfig::default()))?;
/// let cast = CleanHtml::new(None);
/// let html = cast.set(&service, &serde_json::json!("<b>Oak</b>"))?;
/// assert_eq!(html, "<p><b>Oak</b></p>");
/// # Ok::<(), laravel_rust_purifier::PurifierError>(())
/// ```
#[derive(Clone, Debug, Default)]
pub struct CleanHtml(Option<PolicySelector>);

impl CleanHtml {
    /// Select the optional policy passed to PHP's CleanHtml constructor.
    pub fn new(policy: Option<PolicySelector>) -> Self {
        Self(policy)
    }

    /// Purify a model value on read, like PHP's CleanHtml::get.
    pub fn get(&self, purifier: &Purifier, value: &Value) -> Result<Value, PurifierError> {
        purifier.clean_value(value, self.0.as_ref())
    }

    /// Purify a model value before storage, like PHP's CleanHtml::set.
    pub fn set(&self, purifier: &Purifier, value: &Value) -> Result<Value, PurifierError> {
        purifier.clean_value(value, self.0.as_ref())
    }
}

/// PHP's CleanHtmlInput cast. Only writes are purified.
#[derive(Clone, Debug, Default)]
pub struct CleanHtmlInput(CleanHtml);

impl CleanHtmlInput {
    /// Select the optional policy passed to PHP's CleanHtmlInput constructor.
    pub fn new(policy: Option<PolicySelector>) -> Self {
        Self(CleanHtml::new(policy))
    }

    /// Return the original stored value, like PHP's CleanHtmlInput::get.
    pub fn get<'a>(&self, value: &'a Value) -> &'a Value {
        value
    }

    /// Purify a model value before storage, like PHP's CleanHtmlInput::set.
    pub fn set(&self, purifier: &Purifier, value: &Value) -> Result<Value, PurifierError> {
        self.0.set(purifier, value)
    }
}

/// PHP's CleanHtmlOutput cast. Only reads are purified.
#[derive(Clone, Debug, Default)]
pub struct CleanHtmlOutput(CleanHtml);

impl CleanHtmlOutput {
    /// Select the optional policy passed to PHP's CleanHtmlOutput constructor.
    pub fn new(policy: Option<PolicySelector>) -> Self {
        Self(CleanHtml::new(policy))
    }

    /// Purify a stored model value, like PHP's CleanHtmlOutput::get.
    pub fn get(&self, purifier: &Purifier, value: &Value) -> Result<Value, PurifierError> {
        self.0.get(purifier, value)
    }

    /// Return the original submitted value, like PHP's CleanHtmlOutput::set.
    pub fn set<'a>(&self, value: &'a Value) -> &'a Value {
        value
    }
}
