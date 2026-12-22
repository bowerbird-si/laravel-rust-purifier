use crate::{PurifierError, html};
use regex::Regex;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) const DEFAULT_MAX_BYTES: usize = 1024 * 1024;
pub(crate) const DEFAULT_MAX_NODES: usize = 8192;
pub(crate) const DEFAULT_MAX_MARKUP: usize = 8192;
pub(crate) const DEFAULT_MAX_TAG_ATTRS: usize = 128;
pub(crate) const DEFAULT_MAX_TOTAL_ATTRS: usize = 8192;
pub(crate) const DEFAULT_MAX_DEPTH: usize = 128;

const MAX_BYTES_CEILING: usize = 64 * 1024 * 1024;
const MAX_NODES_CEILING: usize = 1_048_576;
const MAX_MARKUP_CEILING: usize = 1_048_576;
const MAX_TAG_ATTRS_CEILING: usize = 4_096;
const MAX_TOTAL_ATTRS_CEILING: usize = 1_048_576;
const MAX_DEPTH_CEILING: usize = 512;

/// Explicit resource budgets for HTML sanitization and nested-value cleaning.
///
/// PHP's `mews/purifier` has no equivalent setting; this native configuration
/// keeps safe defaults (`1 MiB` bytes, `8,192` tree nodes, `8,192` markup
/// openers, `128` attributes per tag, `8,192` total attributes, and `128`
/// nesting depth) while allowing applications to raise or tighten budgets
/// explicitly. Every limit must be at least `1` and no higher than its hard
/// safety ceiling (`64 MiB` bytes, `1,048,576` nodes, markup openers, or total
/// attributes, `4,096` attributes per tag, and `512` nesting depth).
///
/// ```
/// use laravel_rust_purifier_core::{Purifier, PurifierConfig, ResourceLimits};
/// let limits = ResourceLimits::default()
///     .with_max_bytes(2 * 1024 * 1024)
///     .with_max_nodes(32_768)
///     .with_max_markup(32_768)
///     .with_max_total_attrs(32_768);
/// let purifier = Purifier::new(Some(PurifierConfig::default().with_resource_limits(limits)))?;
/// assert_eq!(purifier.resource_limits().max_bytes(), 2 * 1024 * 1024);
/// # Ok::<(), laravel_rust_purifier_core::PurifierError>(())
/// ```
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct ResourceLimits {
    max_bytes: usize,
    max_nodes: usize,
    max_markup: usize,
    max_tag_attrs: usize,
    max_total_attrs: usize,
    max_depth: usize,
}

impl Default for ResourceLimits {
    fn default() -> Self {
        Self {
            max_bytes: DEFAULT_MAX_BYTES,
            max_nodes: DEFAULT_MAX_NODES,
            max_markup: DEFAULT_MAX_MARKUP,
            max_tag_attrs: DEFAULT_MAX_TAG_ATTRS,
            max_total_attrs: DEFAULT_MAX_TOTAL_ATTRS,
            max_depth: DEFAULT_MAX_DEPTH,
        }
    }
}

impl ResourceLimits {
    /// Set the maximum byte budget for fragment input, output, legacy escaping,
    /// and `clean_value` traversal. Must be between `1` and `64 MiB`.
    #[must_use]
    pub fn with_max_bytes(mut self, bytes: usize) -> Self {
        self.max_bytes = bytes;
        self
    }

    /// Set the maximum number of HTML5 parse-tree nodes. Must be between `1`
    /// and `1,048,576`.
    #[must_use]
    pub fn with_max_nodes(mut self, nodes: usize) -> Self {
        self.max_nodes = nodes;
        self
    }

    /// Set the maximum number of potential HTML markup openers (`<`) scanned
    /// per pass. Must be between `1` and `1,048,576`.
    #[must_use]
    pub fn with_max_markup(mut self, markup: usize) -> Self {
        self.max_markup = markup;
        self
    }

    /// Set the maximum number of attributes permitted on a single HTML tag.
    /// Must be between `1` and `4,096`.
    #[must_use]
    pub fn with_max_tag_attrs(mut self, attrs: usize) -> Self {
        self.max_tag_attrs = attrs;
        self
    }

    /// Set the maximum total number of attributes permitted across a fragment.
    /// Must be between `1` and `1,048,576`.
    #[must_use]
    pub fn with_max_total_attrs(mut self, attrs: usize) -> Self {
        self.max_total_attrs = attrs;
        self
    }

    /// Set the maximum element nesting depth and `clean_value` recursion depth.
    /// Must be between `1` and `512`.
    #[must_use]
    pub fn with_max_depth(mut self, depth: usize) -> Self {
        self.max_depth = depth;
        self
    }

    /// Maximum byte budget for input, output, and `clean_value` traversal.
    pub const fn max_bytes(&self) -> usize {
        self.max_bytes
    }

    /// Maximum number of HTML5 parse-tree nodes.
    pub const fn max_nodes(&self) -> usize {
        self.max_nodes
    }

    /// Maximum number of potential HTML markup openers (`<`) scanned per pass.
    pub const fn max_markup(&self) -> usize {
        self.max_markup
    }

    /// Maximum number of attributes on a single HTML tag.
    pub const fn max_tag_attrs(&self) -> usize {
        self.max_tag_attrs
    }

    /// Maximum total number of attributes across a fragment.
    pub const fn max_total_attrs(&self) -> usize {
        self.max_total_attrs
    }

    /// Maximum element nesting depth and `clean_value` recursion depth.
    pub const fn max_depth(&self) -> usize {
        self.max_depth
    }

    pub(crate) fn validate(&self) -> Result<(), PurifierError> {
        let valid = (1..=MAX_BYTES_CEILING).contains(&self.max_bytes)
            && (1..=MAX_NODES_CEILING).contains(&self.max_nodes)
            && (1..=MAX_MARKUP_CEILING).contains(&self.max_markup)
            && (1..=MAX_TAG_ATTRS_CEILING).contains(&self.max_tag_attrs)
            && (1..=MAX_TOTAL_ATTRS_CEILING).contains(&self.max_total_attrs)
            && (1..=MAX_DEPTH_CEILING).contains(&self.max_depth);
        if valid {
            Ok(())
        } else {
            Err(invalid("resource_limits"))
        }
    }
}

/// A map of trusted dotted PHP directive names to typed JSON values.
pub type DirectiveMap = Map<String, Value>;

/// A typed equivalent of PHP's second `Purifier::clean` argument.
///
/// ```
/// use laravel_rust_purifier_core::PolicySelector;
/// let profile = PolicySelector::Profile("youtube".into());
/// assert!(matches!(profile, PolicySelector::Profile(_)));
/// ```
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum PolicySelector {
    /// Explicitly select PHP's application default profile.
    Default,
    /// Select a named profile. An unknown name uses engine defaults.
    Profile(String),
    /// Replace the selected profile for this call. An empty map selects the default.
    Inline(DirectiveMap),
}

/// The PHP `purifier` application section, with native in-memory definitions.
///
/// ```
/// use laravel_rust_purifier_core::PurifierConfig;
/// let config = PurifierConfig::default().with_ignore_non_strings(true);
/// ```
#[derive(Clone, Debug)]
pub struct PurifierConfig {
    pub(crate) encoding: String,
    pub(crate) finalize: bool,
    pub(crate) ignore_non_strings: bool,
    pub(crate) resource_limits: ResourceLimits,
    pub(crate) profiles: BTreeMap<String, DirectiveMap>,
    definitions: Definitions,
}

impl Default for PurifierConfig {
    fn default() -> Self {
        let default = object(json!({
            "HTML.Doctype": "HTML 4.01 Transitional",
            "HTML.Allowed": "div,b,strong,i,em,u,a[href|title],ul,ol,li,p[style],br,span[style],img[src|alt|width|height]",
            "CSS.AllowedProperties": ["font", "font-size", "font-weight", "font-style", "font-family", "text-decoration", "padding-left", "color", "background-color", "text-align"],
            "AutoFormat.AutoParagraph": true,
            "AutoFormat.RemoveEmpty": true
        }));
        let test = object(json!({"Attr.EnableID": true}));
        let youtube = object(json!({
            "HTML.SafeIframe": true,
            "URI.SafeIframeRegexp": r"^(?:https?:)?//(?:www\.youtube\.com/embed/|player\.vimeo\.com/video/)"
        }));
        Self {
            encoding: "UTF-8".into(),
            finalize: true,
            ignore_non_strings: false,
            resource_limits: ResourceLimits::default(),
            profiles: [
                ("default".into(), default),
                ("test".into(), test),
                ("youtube".into(), youtube),
            ]
            .into(),
            definitions: Definitions::packaged(),
        }
    }
}

fn object(value: Value) -> DirectiveMap {
    if let Value::Object(map) = value {
        map
    } else {
        DirectiveMap::new()
    }
}

impl PurifierConfig {
    /// Set PHP's `encoding` label for the explicit bytes API.
    #[must_use]
    pub fn with_encoding(mut self, encoding: impl Into<String>) -> Self {
        self.encoding = encoding.into();
        self
    }

    /// Set PHP's `finalize` option. Only disabling it permits hook mutations.
    #[must_use]
    pub fn with_finalize(mut self, finalize: bool) -> Self {
        self.finalize = finalize;
        self
    }

    /// Set PHP's `ignoreNonStrings` option for the mixed-value API.
    #[must_use]
    pub fn with_ignore_non_strings(mut self, ignore: bool) -> Self {
        self.ignore_non_strings = ignore;
        self
    }

    /// Insert or replace a named directive map under PHP's `settings`.
    #[must_use]
    pub fn with_profile(mut self, name: impl Into<String>, directives: DirectiveMap) -> Self {
        self.profiles.insert(name.into(), directives);
        self
    }

    /// Set explicit sanitizer resource limits. Validated when `Purifier::new`
    /// compiles policies. PHP's `mews/purifier` has no equivalent option.
    ///
    /// ```
    /// use laravel_rust_purifier_core::{PurifierConfig, ResourceLimits};
    /// let config = PurifierConfig::default()
    ///     .with_resource_limits(ResourceLimits::default().with_max_bytes(2 * 1024 * 1024));
    /// assert_eq!(config.resource_limits().max_bytes(), 2 * 1024 * 1024);
    /// ```
    #[must_use]
    pub fn with_resource_limits(mut self, limits: ResourceLimits) -> Self {
        self.resource_limits = limits;
        self
    }

    /// Inspect the configured sanitizer resource limits.
    pub const fn resource_limits(&self) -> ResourceLimits {
        self.resource_limits
    }

    /// Load the PHP `purifier` section with a top-level default merge.
    /// A supplied `settings` object replaces packaged profiles and custom definitions.
    /// Legacy disk cache options are accepted but not used.
    ///
    /// ```
    /// use laravel_rust_purifier_core::PurifierConfig;
    /// let config = PurifierConfig::from_settings(Some(&serde_json::json!({
    ///     "settings": {"default": {"HTML.Allowed": "p,strong"}}
    /// })))?;
    /// # Ok::<(), laravel_rust_purifier_core::PurifierError>(())
    /// ```
    pub fn from_settings(input: Option<&Value>) -> Result<Self, PurifierError> {
        let input = input.ok_or(PurifierError::MissingConfig)?;
        let mut config = Self::default();
        for (key, value) in input.as_object().ok_or_else(|| invalid("purifier"))? {
            match key.as_str() {
                "encoding" => config.encoding = string(key, value)?.into(),
                "finalize" => config.finalize = boolean(key, value)?,
                "ignoreNonStrings" => config.ignore_non_strings = boolean(key, value)?,
                "cachePath" => {
                    string(key, value)?;
                }
                "cacheFileMode" if value.as_u64().is_some_and(|mode| mode <= 0o7777) => {}
                "settings" => {
                    let settings = value.as_object().ok_or_else(|| invalid("settings"))?;
                    config.definitions = Definitions::from_settings(settings)?;
                    config.profiles = settings
                        .iter()
                        .filter(|(k, _)| {
                            !matches!(
                                k.as_str(),
                                "custom_elements" | "custom_attributes" | "custom_definition"
                            )
                        })
                        .map(|(name, map)| {
                            Ok((
                                name.clone(),
                                map.as_object().ok_or_else(|| invalid("settings"))?.clone(),
                            ))
                        })
                        .collect::<Result<_, PurifierError>>()?;
                }
                _ => return Err(invalid("purifier")),
            }
        }
        Ok(config)
    }

    pub(crate) fn compile(&self, directives: &DirectiveMap) -> Result<Policy, PurifierError> {
        Policy::compile(directives, self.definitions.clone(), self.resource_limits)
    }
}

/// A mutable view of the per-call configuration supplied to PHP's third argument.
#[derive(Debug)]
pub struct PolicyEditor {
    pub(crate) directives: DirectiveMap,
    finalized: bool,
}

impl PolicyEditor {
    pub(crate) fn new(directives: DirectiveMap, finalized: bool) -> Self {
        Self {
            directives,
            finalized,
        }
    }

    /// Inspect the hook's effective PHP directives before compilation.
    pub fn directives(&self) -> &DirectiveMap {
        &self.directives
    }

    /// Whether PHP's `finalize` option prohibits mutation.
    pub fn is_finalized(&self) -> bool {
        self.finalized
    }

    /// Set one PHP directive for this call only. Invalid values fail on compilation.
    pub fn set(&mut self, key: impl Into<String>, value: Value) -> Result<(), PurifierError> {
        if self.finalized {
            return Err(PurifierError::FinalizedPolicy);
        }
        self.directives.insert(key.into(), value);
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub(crate) enum Constraint {
    Text,
    Integer,
    Bool,
    Enum(BTreeSet<String>),
}

#[derive(Clone, Debug)]
pub(crate) struct AttributeRule {
    pub constraint: Constraint,
    pub required: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct ElementRule {
    pub block: bool,
    pub inline_children: bool,
    pub common: bool,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Definitions {
    pub elements: BTreeMap<String, ElementRule>,
    pub attributes: BTreeMap<(String, String), AttributeRule>,
}

impl Definitions {
    fn packaged() -> Self {
        let mut definitions = Self::default();
        definitions.attributes.insert(
            ("a".into(), "target".into()),
            AttributeRule {
                constraint: Constraint::Enum(["_blank", "_self", "_parent", "_top"].map(String::from).into()),
                required: false,
            },
        );
        definitions
    }

    fn from_settings(settings: &DirectiveMap) -> Result<Self, PurifierError> {
        let mut definitions = Self::default();
        if let Some(definition) = settings.get("custom_definition") {
            let key = "settings.custom_definition";
            let definition = definition.as_object().ok_or_else(|| invalid(key))?;
            if !definition
                .get("id")
                .and_then(Value::as_str)
                .is_some_and(|id| !id.is_empty())
                || definition.get("rev").and_then(Value::as_u64).is_none()
            {
                return Err(invalid(key));
            }
            if let Some(debug) = definition.get("debug") {
                boolean(key, debug)?;
            }
            definitions.add_elements(definition.get("elements"), key)?;
            definitions.add_attributes(definition.get("attributes"), key)?;
        }
        definitions.add_elements(settings.get("custom_elements"), "settings.custom_elements")?;
        definitions.add_attributes(settings.get("custom_attributes"), "settings.custom_attributes")?;
        Ok(definitions)
    }

    fn add_elements(&mut self, input: Option<&Value>, key: &str) -> Result<(), PurifierError> {
        let Some(input) = input else {
            return Ok(());
        };
        for item in input.as_array().ok_or_else(|| invalid(key))? {
            let parts = item.as_array().ok_or_else(|| invalid(key))?;
            let [name, category, children, common, attrs @ ..] = parts.as_slice() else {
                return Err(invalid(key));
            };
            let name = string(key, name)?;
            if !name.contains('-') || !valid_name(name) {
                return Err(invalid(key));
            }
            let block = match string(key, category)? {
                "Block" => true,
                "Inline" => false,
                _ => return Err(invalid(key)),
            };
            let inline_children = match string(key, children)? {
                "Inline" => true,
                "Flow" => false,
                _ => return Err(invalid(key)),
            };
            let common = match string(key, common)? {
                "Common" => true,
                "" => false,
                _ => return Err(invalid(key)),
            };
            self.elements.insert(
                name.into(),
                ElementRule {
                    block,
                    inline_children,
                    common,
                },
            );
            match attrs {
                [] => {}
                [attrs] => {
                    for (attr, value) in attrs.as_object().ok_or_else(|| invalid(key))? {
                        self.add_attribute(name, attr, string(key, value)?, false, key)?;
                    }
                }
                _ => return Err(invalid(key)),
            }
        }
        Ok(())
    }

    fn add_attributes(&mut self, input: Option<&Value>, key: &str) -> Result<(), PurifierError> {
        let Some(input) = input else {
            return Ok(());
        };
        for item in input.as_array().ok_or_else(|| invalid(key))? {
            let parts = item.as_array().ok_or_else(|| invalid(key))?;
            let [scope, attr, constraint, required @ ..] = parts.as_slice() else {
                return Err(invalid(key));
            };
            let required = match required {
                [] => false,
                [value] => boolean(key, value)?,
                _ => return Err(invalid(key)),
            };
            self.add_attribute(
                string(key, scope)?,
                string(key, attr)?,
                string(key, constraint)?,
                required,
                key,
            )?;
        }
        Ok(())
    }

    fn add_attribute(
        &mut self,
        scope: &str,
        attr: &str,
        ty: &str,
        required: bool,
        key: &str,
    ) -> Result<(), PurifierError> {
        // Only allow extensions in inert attribute namespaces, on custom
        // elements for application-defined attributes, or for the known target enum.
        let safe_extension = attr.starts_with("data-")
            || attr.starts_with("aria-")
            || (self.elements.contains_key(scope)
                && !matches!(
                    attr,
                    "is" | "slot"
                        | "part"
                        | "exportparts"
                        | "autofocus"
                        | "contenteditable"
                        | "accesskey"
                        | "id"
                        | "name"
                        | "style"
                        | "href"
                        | "src"
                        | "srcdoc"
                        | "rel"
                        | "target"
                        | "class"
                ));
        if (scope != "*" && !valid_name(scope))
            || !valid_name(attr)
            || attr.starts_with("on")
            || !(safe_extension || (scope == "a" && attr == "target" && ty.starts_with("Enum#")))
        {
            return Err(invalid(key));
        }
        let constraint = match ty {
            "Text" | "CDATA" => Constraint::Text,
            "Integer" => Constraint::Integer,
            "Bool" => Constraint::Bool,
            ty if ty.starts_with("Enum#") => {
                let values = ty[5..]
                    .split(',')
                    .map(str::trim)
                    .map(String::from)
                    .collect::<BTreeSet<_>>();
                if values.contains("") {
                    return Err(invalid(key));
                }
                Constraint::Enum(values)
            }
            _ => return Err(invalid(key)),
        };
        self.attributes.insert(
            (scope.into(), attr.into()),
            AttributeRule { constraint, required },
        );
        Ok(())
    }
}

/// A compiled, reusable equivalent of a PHP purifier directive set.
#[derive(Clone, Debug)]
pub struct Policy {
    pub(crate) elements: Option<BTreeSet<String>>,
    pub(crate) attributes: Option<BTreeSet<String>>,
    pub(crate) definitions: Definitions,
    pub(crate) limits: ResourceLimits,
    pub(crate) strict: bool,
    pub(crate) bare_void: bool,
    pub(crate) paragraph: bool,
    pub(crate) remove_empty: bool,
    pub(crate) safe_iframe: bool,
    pub(crate) iframe_pattern: Option<Regex>,
    pub(crate) schemes: BTreeSet<String>,
    pub(crate) css: Option<BTreeSet<String>>,
    pub(crate) targets: BTreeSet<String>,
    pub(crate) enable_id: bool,
    pub(crate) id_prefix: String,
    pub(crate) target_blank: bool,
    pub(crate) nofollow: bool,
}

impl Policy {
    /// Compile PHP-style directives against engine defaults, without the curated profile.
    ///
    /// ```
    /// use laravel_rust_purifier_core::{DirectiveMap, Policy};
    /// let policy = Policy::from_directives(&DirectiveMap::new())?;
    /// assert_eq!(policy.clean("<h2>Notes</h2>")?, "<h2>Notes</h2>");
    /// # Ok::<(), laravel_rust_purifier_core::PurifierError>(())
    /// ```
    pub fn from_directives(directives: &DirectiveMap) -> Result<Self, PurifierError> {
        PurifierConfig::default().compile(directives)
    }

    /// Clean a UTF-8 fragment with the compiled PHP policy equivalent.
    pub fn clean(&self, input: &str) -> Result<String, PurifierError> {
        html::clean(self, input)
    }

    /// Inspect the active resource limits enforced by this policy.
    pub const fn resource_limits(&self) -> ResourceLimits {
        self.limits
    }

    /// Replace this policy's resource limits after validating them.
    /// PHP's `mews/purifier` has no equivalent option.
    ///
    /// ```
    /// use laravel_rust_purifier_core::{DirectiveMap, Policy, ResourceLimits};
    /// let policy = Policy::from_directives(&DirectiveMap::new())?
    ///     .with_resource_limits(ResourceLimits::default().with_max_bytes(2048))?;
    /// assert_eq!(policy.resource_limits().max_bytes(), 2048);
    /// # Ok::<(), laravel_rust_purifier_core::PurifierError>(())
    /// ```
    pub fn with_resource_limits(mut self, limits: ResourceLimits) -> Result<Self, PurifierError> {
        limits.validate()?;
        self.limits = limits;
        Ok(self)
    }

    fn compile(
        directives: &DirectiveMap,
        definitions: Definitions,
        limits: ResourceLimits,
    ) -> Result<Self, PurifierError> {
        limits.validate()?;
        let mut policy = Self {
            elements: None,
            attributes: None,
            definitions,
            limits,
            strict: false,
            bare_void: false,
            paragraph: false,
            remove_empty: false,
            safe_iframe: false,
            iframe_pattern: None,
            schemes: ["http", "https", "mailto", "ftp", "nntp", "news", "tel"]
                .map(String::from)
                .into(),
            css: None,
            targets: BTreeSet::new(),
            enable_id: false,
            id_prefix: String::new(),
            target_blank: false,
            nofollow: false,
        };
        if let Some(allowed) = directives.get("HTML.Allowed") {
            let (elements, attributes) = allowed_markup(string("HTML.Allowed", allowed)?)?;
            policy.elements = Some(elements);
            policy.attributes = Some(attributes);
        }
        for (key, val) in directives {
            match key.as_str() {
                "HTML.Allowed" => {}
                "HTML.AllowedElements" => {
                    let names = names(key, val)?;
                    if names.iter().any(|name| !valid_name(name)) {
                        return Err(invalid(key));
                    }
                    policy.elements = Some(names);
                }
                "HTML.AllowedAttributes" => {
                    policy.attributes = Some(
                        names(key, val)?
                            .into_iter()
                            .map(|name| scoped_attr(key, &name))
                            .collect::<Result<_, _>>()?,
                    )
                }
                "HTML.Doctype" => {
                    let doctype = string(key, val)?;
                    (policy.strict, policy.bare_void) = match doctype {
                        "HTML 4.01 Strict" => (true, true),
                        "HTML 4.01 Transitional" => (false, false),
                        "XHTML 1.0 Strict" | "XHTML 1.1" => (true, false),
                        "XHTML 1.0 Transitional" => (false, false),
                        "HTML5" => (false, true),
                        _ => return Err(invalid(key)),
                    };
                }
                "HTML.SafeIframe" => policy.safe_iframe = boolean(key, val)?,
                "URI.SafeIframeRegexp" if val.is_null() => {}
                "URI.SafeIframeRegexp" => policy.iframe_pattern = Some(iframe_pattern(string(key, val)?)?),
                "URI.AllowedSchemes" => {
                    policy.schemes = names(key, val)?;
                    if policy.schemes.iter().any(|name| {
                        !["http", "https", "mailto", "ftp", "nntp", "news", "tel"].contains(&name.as_str())
                    }) {
                        return Err(invalid(key));
                    }
                }
                "CSS.AllowedProperties" => policy.css = Some(names(key, val)?),
                "AutoFormat.AutoParagraph" => policy.paragraph = boolean(key, val)?,
                "AutoFormat.RemoveEmpty" => policy.remove_empty = boolean(key, val)?,
                "Attr.AllowedFrameTargets" => policy.targets = list(key, val)?,
                "Attr.EnableID" => policy.enable_id = boolean(key, val)?,
                "Attr.IDPrefix" => {
                    let prefix = string(key, val)?;
                    if !prefix.is_empty() && !valid_id(prefix) {
                        return Err(invalid(key));
                    }
                    policy.id_prefix = prefix.into();
                }
                "HTML.TargetBlank" => policy.target_blank = boolean(key, val)?,
                "HTML.Nofollow" => policy.nofollow = boolean(key, val)?,
                "Core.Encoding" | "Cache.SerializerPath" | "Cache.SerializerPermissions" => {}
                _ => return Err(invalid("directive")),
            }
        }
        Ok(policy)
    }

    pub(crate) fn permits_element(&self, tag: &str) -> bool {
        self.elements.as_ref().is_none_or(|names| names.contains(tag))
    }

    pub(crate) fn permits_attr(&self, tag: &str, attr: &str) -> bool {
        self.attributes.as_ref().is_none_or(|names| {
            names.contains(&format!("{tag}.{attr}")) || names.contains(&format!("*.{attr}"))
        })
    }
}

fn iframe_pattern(input: &str) -> Result<Regex, PurifierError> {
    let bad = PurifierError::InvalidIframePattern;
    let pattern = if let Some(delimited) = input.strip_prefix('%') {
        delimited.strip_suffix('%').ok_or(bad.clone())?
    } else {
        input
    };
    if pattern.len() > 4096 || !(pattern.starts_with('^') || pattern.starts_with(r"\A")) {
        return Err(bad);
    }
    regex::RegexBuilder::new(pattern)
        .size_limit(256 * 1024)
        .dfa_size_limit(128 * 1024)
        .build()
        .map_err(|_| bad)
}

fn allowed_markup(input: &str) -> Result<(BTreeSet<String>, BTreeSet<String>), PurifierError> {
    let key = "HTML.Allowed";
    let (mut elements, mut attributes) = (BTreeSet::new(), BTreeSet::new());
    for name in input.split(',').map(str::trim).filter(|name| !name.is_empty()) {
        let name = name.to_ascii_lowercase();
        if let Some((tag, attrs)) = name.split_once('[') {
            let attrs = attrs.strip_suffix(']').ok_or_else(|| invalid(key))?;
            if !valid_name(tag) {
                return Err(invalid(key));
            }
            elements.insert(tag.into());
            for attr in attrs.split('|').map(str::trim) {
                attributes.insert(scoped_attr(key, &format!("{tag}.{attr}"))?);
            }
        } else {
            if !valid_name(&name) {
                return Err(invalid(key));
            }
            elements.insert(name);
        }
    }
    Ok((elements, attributes))
}

fn scoped_attr(key: &str, value: &str) -> Result<String, PurifierError> {
    let (tag, attr) = value.split_once('.').unwrap_or(("*", value));
    if (tag != "*" && !valid_name(tag)) || !valid_name(attr) {
        return Err(invalid(key));
    }
    Ok(format!("{tag}.{attr}"))
}

fn names(key: &str, val: &Value) -> Result<BTreeSet<String>, PurifierError> {
    Ok(list(key, val)?
        .into_iter()
        .map(|name| name.to_ascii_lowercase())
        .collect())
}

fn list(key: &str, val: &Value) -> Result<BTreeSet<String>, PurifierError> {
    match val {
        Value::Array(values) => values
            .iter()
            .map(|value| Ok(string(key, value)?.into()))
            .collect(),
        Value::Object(values) => {
            let mut list = BTreeSet::new();
            for (name, value) in values {
                if boolean(key, value)? {
                    list.insert(name.clone());
                }
            }
            Ok(list)
        }
        Value::String(values) => Ok(values
            .split(',')
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(String::from)
            .collect()),
        _ => Err(invalid(key)),
    }
}

fn invalid(key: &str) -> PurifierError {
    PurifierError::InvalidSetting(key.into())
}
fn string<'a>(key: &str, value: &'a Value) -> Result<&'a str, PurifierError> {
    value.as_str().ok_or_else(|| invalid(key))
}
fn boolean(key: &str, value: &Value) -> Result<bool, PurifierError> {
    value.as_bool().ok_or_else(|| invalid(key))
}

fn valid_name(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_lowercase())
        && name
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
}

pub(crate) fn valid_id(id: &str) -> bool {
    id.starts_with(|c: char| c.is_ascii_alphabetic())
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b':' | b'.'))
}
