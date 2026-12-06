//! Framework-free HTML fragment purification. The equivalent PHP entry point is
//! `Purifier::clean`. Output is for insertion into an HTML body, not an attribute or script.
//!
//! ```
//! use laravel_rust_purifier_core::{Purifier, PurifierConfig};
//! let purifier = Purifier::new(Some(PurifierConfig::default()))?;
//! assert_eq!(purifier.clean("<b>Oak</b>", None)?, "<p><b>Oak</b></p>");
//! # Ok::<(), laravel_rust_purifier_core::PurifierError>(())
//! ```
#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod config;
mod css;
mod html;
mod tree;
mod uri;

pub use config::{DirectiveMap, Policy, PolicyEditor, PolicySelector, PurifierConfig};
use encoding_rs::{Encoding, UTF_8};
use serde_json::Value;
use std::fmt;

/// A purification or trusted configuration error, rather than a PHP engine exception.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum PurifierError {
    /// The application did not supply the `purifier` configuration.
    MissingConfig,
    /// The named directive or application setting has an unsupported value or type.
    InvalidSetting(String),
    /// The iframe expression is invalid or exceeds the regex budget.
    InvalidIframePattern,
    /// The encoding is unsupported (or is not ASCII-compatible).
    UnsupportedEncoding,
    /// The selected encoding could not represent the sanitized fragment.
    UnrepresentableOutput,
    /// A mutation was attempted on a finalized hook policy.
    FinalizedPolicy,
    /// The input, output, or tree exceeds a resource limit.
    ResourceLimit,
    /// HTML parsing and formatting did not reach a stable output within the pass limit.
    UnstableFragment,
    /// A trusted configuration hook rejected the call.
    HookRejected,
}

impl fmt::Display for PurifierError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingConfig => out.write_str("missing purifier configuration"),
            Self::InvalidSetting(key) => write!(out, "invalid purifier setting: {key}"),
            Self::InvalidIframePattern => out.write_str("invalid iframe pattern"),
            Self::UnsupportedEncoding => out.write_str("unsupported purifier encoding"),
            Self::UnrepresentableOutput => out.write_str("output does not fit configured encoding"),
            Self::FinalizedPolicy => out.write_str("purifier policy is finalized"),
            Self::ResourceLimit => out.write_str("purifier resource limit exceeded"),
            Self::UnstableFragment => out.write_str("purifier fragment did not stabilize"),
            Self::HookRejected => out.write_str("purifier configuration hook rejected the call"),
        }
    }
}

impl std::error::Error for PurifierError {}

pub(crate) const MAX_BYTES: usize = 1024 * 1024;
pub(crate) const MAX_DEPTH: usize = 128;

/// An immutable application-scoped purifier, equivalent to PHP's configured service.
#[derive(Debug)]
pub struct Purifier {
    config: PurifierConfig,
    encoding: &'static Encoding,
    default: Policy,
    profiles: std::collections::BTreeMap<String, Policy>,
    engine: Policy,
}

impl Purifier {
    /// Construct the PHP service equivalent and compile all named policies.
    ///
    /// ```
    /// use laravel_rust_purifier_core::{Purifier, PurifierError};
    /// assert!(matches!(Purifier::new(None), Err(PurifierError::MissingConfig)));
    /// ```
    pub fn new(config: Option<PurifierConfig>) -> Result<Self, PurifierError> {
        let config = config.ok_or(PurifierError::MissingConfig)?;
        let encoding = Encoding::for_label(config.encoding.as_bytes())
            .filter(|encoding| encoding.is_ascii_compatible() && *encoding != encoding_rs::ISO_2022_JP)
            .ok_or(PurifierError::UnsupportedEncoding)?;
        let engine = config.compile(&DirectiveMap::new())?;
        let profiles: std::collections::BTreeMap<_, _> = config
            .profiles
            .iter()
            .map(|(name, map)| Ok((name.clone(), config.compile(map)?)))
            .collect::<Result<_, PurifierError>>()?;
        let default = profiles.get("default").unwrap_or(&engine).clone();
        Ok(Self {
            config,
            encoding,
            default,
            profiles,
            engine,
        })
    }

    /// Access the application's default policy, like PHP's `getInstance`.
    pub fn default_policy(&self) -> &Policy {
        &self.default
    }

    /// Clean a UTF-8 HTML fragment, like PHP's scalar `Purifier::clean`.
    pub fn clean(&self, input: &str, select: Option<&PolicySelector>) -> Result<String, PurifierError> {
        self.with_policy(select, |policy| policy.clean(input))
    }

    /// Clean and re-encode bytes using PHP's application-level `encoding` setting.
    /// Invalid UTF-8 sequences are dropped. Other decoding errors are rejected.
    pub fn clean_bytes(
        &self,
        input: &[u8],
        select: Option<&PolicySelector>,
    ) -> Result<Vec<u8>, PurifierError> {
        if input.len() > MAX_BYTES {
            return Err(PurifierError::ResourceLimit);
        }
        if self.encoding == UTF_8 {
            return Ok(self.clean(&decode_utf8(input), select)?.into_bytes());
        }
        let decoded = self
            .encoding
            .decode_without_bom_handling_and_without_replacement(input)
            .ok_or(PurifierError::UnsupportedEncoding)?;
        let cleaned = self.clean(&decoded, select)?;
        let (encoded, _, failed) = self.encoding.encode(&cleaned);
        if failed {
            return Err(PurifierError::UnrepresentableOutput);
        }
        Ok(encoded.into_owned())
    }

    /// Clean a PHP-style nested collection, preserving object keys and their order.
    /// Non-string leaves are converted only through this explicit mixed-value API.
    pub fn clean_value(
        &self,
        input: &Value,
        select: Option<&PolicySelector>,
    ) -> Result<Value, PurifierError> {
        self.with_policy(select, |policy| {
            let mut budget = MAX_BYTES;
            clean_value(policy, input, self.config.ignore_non_strings, 0, &mut budget)
        })
    }

    /// Run PHP's trusted per-call policy hook only for a scalar with an explicit selector.
    /// The hook cannot change the service or run on collection leaves.
    pub fn clean_with_hook(
        &self,
        input: &Value,
        select: Option<&PolicySelector>,
        hook: impl FnOnce(&mut PolicyEditor) -> Result<(), PurifierError>,
    ) -> Result<Value, PurifierError> {
        let Some(select) = select else {
            return self.clean_value(input, None);
        };
        if input.is_array() || input.is_object() || (self.config.ignore_non_strings && !input.is_string()) {
            return self.clean_value(input, Some(select));
        }
        let mut editor = PolicyEditor::new(self.directives(Some(select)).clone(), self.config.finalize);
        hook(&mut editor)?;
        let policy = self.config.compile(&editor.directives)?;
        let mut budget = MAX_BYTES;
        clean_value(&policy, input, self.config.ignore_non_strings, 0, &mut budget)
    }

    fn directives<'a>(&'a self, select: Option<&'a PolicySelector>) -> &'a DirectiveMap {
        static EMPTY: std::sync::LazyLock<DirectiveMap> = std::sync::LazyLock::new(DirectiveMap::new);
        match select {
            Some(PolicySelector::Inline(map)) if !map.is_empty() => Some(map),
            Some(PolicySelector::Profile(name)) if !name.is_empty() => self.config.profiles.get(name),
            _ => self.config.profiles.get("default"),
        }
        .unwrap_or(&EMPTY)
    }

    fn with_policy<T>(
        &self,
        select: Option<&PolicySelector>,
        f: impl FnOnce(&Policy) -> Result<T, PurifierError>,
    ) -> Result<T, PurifierError> {
        match select {
            Some(PolicySelector::Inline(map)) if !map.is_empty() => f(&self.config.compile(map)?),
            Some(PolicySelector::Profile(name)) if !name.is_empty() => {
                f(self.profiles.get(name).unwrap_or(&self.engine))
            }
            _ => f(&self.default),
        }
    }
}

fn debit(budget: &mut usize, amount: usize) -> Result<(), PurifierError> {
    *budget = budget.checked_sub(amount).ok_or(PurifierError::ResourceLimit)?;
    Ok(())
}

fn clean_value(
    policy: &Policy,
    input: &Value,
    ignore: bool,
    depth: usize,
    budget: &mut usize,
) -> Result<Value, PurifierError> {
    if depth > MAX_DEPTH {
        return Err(PurifierError::ResourceLimit);
    }
    debit(budget, 1)?;
    match input {
        Value::Array(values) => values
            .iter()
            .map(|value| clean_value(policy, value, ignore, depth + 1, budget))
            .collect(),
        Value::Object(entries) => entries
            .iter()
            .map(|(key, value)| {
                debit(budget, key.len())?;
                Ok((
                    key.clone(),
                    clean_value(policy, value, ignore, depth + 1, budget)?,
                ))
            })
            .collect(),
        scalar if ignore && !scalar.is_string() => Ok(scalar.clone()),
        scalar => {
            let number;
            let source = match scalar {
                Value::String(value) => value,
                Value::Number(value) => {
                    number = value.to_string();
                    &number
                }
                Value::Bool(true) => "1",
                _ => "",
            };
            debit(budget, source.len())?;
            let cleaned = policy.clean(source)?;
            debit(budget, cleaned.len())?;
            Ok(Value::String(cleaned))
        }
    }
}

fn decode_utf8(mut bytes: &[u8]) -> String {
    let mut decoded = String::new();
    loop {
        match std::str::from_utf8(bytes) {
            Ok(valid) => {
                decoded.push_str(valid);
                break;
            }
            Err(error) => {
                let (valid, invalid) = bytes.split_at(error.valid_up_to());
                if let Ok(valid) = std::str::from_utf8(valid) {
                    decoded.push_str(valid);
                }
                // Drop an interrupted sequence's nominal width, but never consume a
                // following markup delimiter or ASCII control as part of that sequence.
                let nominal = match invalid.first() {
                    Some(0xc2..=0xdf) => 2,
                    Some(0xe0..=0xef) => 3,
                    Some(0xf0..=0xf4) => 4,
                    _ => 1,
                };
                let discard = invalid
                    .iter()
                    .take(nominal)
                    .enumerate()
                    .take_while(|(i, b)| {
                        *i == 0 || !matches!(**b, b'<' | b'>' | b'&' | b'"' | b'\'' | 0..=32)
                    })
                    .count();
                bytes = &invalid[discard..];
            }
        }
    }
    decoded
}
