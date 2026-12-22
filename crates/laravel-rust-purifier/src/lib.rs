//! Independent Rust implementation of the behaviour of mews/purifier, with application-scoped HTML purification for Laravel for Rust.
//!
//! ```
//! use laravel::{Application, foundation::ApplicationBuilder};
//! use laravel_rust_purifier::PurifierServiceProvider;
//! let app: ApplicationBuilder = Application::configure()
//!     .with_providers(|providers| { providers.add(PurifierServiceProvider); });
//! ```
#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod casts;
pub use casts::{CleanHtml, CleanHtmlInput, CleanHtmlOutput};

use laravel::{
    config::{Config, Env},
    container::{Container, Registrar},
    foundation::ServiceProvider,
};
use serde_json::Value;

pub use laravel_rust_purifier_core::Purifier as CorePurifier;
pub use laravel_rust_purifier_core::{
    DirectiveMap, Policy, PolicyEditor, PolicySelector, PurifierConfig, PurifierError, ResourceLimits,
};

/// PHP's Purifier service and facade equivalent.
///
/// ```
/// use laravel_rust_purifier::{Purifier, PurifierConfig};
/// let purifier = Purifier::new(Some(PurifierConfig::default()))?;
/// assert_eq!(purifier.clean("Oak", None)?, "<p>Oak</p>");
/// # Ok::<(), laravel_rust_purifier::PurifierError>(())
/// ```
#[derive(Debug)]
pub struct Purifier(CorePurifier);

impl Purifier {
    /// Construct the PHP service equivalent from explicitly loaded application settings.
    pub fn new(config: Option<PurifierConfig>) -> Result<Self, PurifierError> {
        CorePurifier::new(config).map(Self)
    }

    /// The stable underlying sanitizer, like PHP's getInstance.
    pub fn get_instance(&self) -> &CorePurifier {
        &self.0
    }

    /// Inspect the active sanitizer resource limits configured on this instance.
    /// PHP's `mews/purifier` has no equivalent method.
    ///
    /// ```
    /// use laravel_rust_purifier::{Purifier, PurifierConfig, ResourceLimits};
    /// let purifier = Purifier::new(Some(PurifierConfig::default()))?;
    /// assert_eq!(purifier.resource_limits(), ResourceLimits::default());
    /// # Ok::<(), laravel_rust_purifier::PurifierError>(())
    /// ```
    pub const fn resource_limits(&self) -> ResourceLimits {
        self.0.resource_limits()
    }

    /// Check whether a nonempty name is present in PHP's `settings` profile map.
    ///
    /// ```
    /// use laravel_rust_purifier::{Purifier, PurifierConfig};
    /// let purifier = Purifier::new(Some(PurifierConfig::default()))?;
    /// assert!(purifier.has_profile("default"));
    /// assert!(!purifier.has_profile(""));
    /// # Ok::<(), laravel_rust_purifier::PurifierError>(())
    /// ```
    pub fn has_profile(&self, name: &str) -> bool {
        self.0.has_profile(name)
    }

    /// PHP's scalar Purifier::clean entry point.
    pub fn clean(&self, input: &str, policy: Option<&PolicySelector>) -> Result<String, PurifierError> {
        self.0.clean(input, policy)
    }

    /// PHP's array and mixed-input Purifier::clean entry point.
    pub fn clean_value(
        &self,
        input: &Value,
        policy: Option<&PolicySelector>,
    ) -> Result<Value, PurifierError> {
        self.0.clean_value(input, policy)
    }

    /// PHP's legacy encoding path, with an explicit bytes boundary in Rust.
    pub fn clean_bytes(
        &self,
        input: &[u8],
        policy: Option<&PolicySelector>,
    ) -> Result<Vec<u8>, PurifierError> {
        self.0.clean_bytes(input, policy)
    }

    /// PHP's trusted third argument to Purifier::clean.
    pub fn clean_with_hook(
        &self,
        input: &Value,
        policy: Option<&PolicySelector>,
        hook: impl FnOnce(&mut PolicyEditor) -> Result<(), PurifierError>,
    ) -> Result<Value, PurifierError> {
        self.0.clean_with_hook(input, policy, hook)
    }
}

/// Typed alias for PHP's string-keyed purifier singleton.
/// Resolve either this trait or the concrete Purifier from the container.
pub trait PurifierService: Send + Sync {
    /// Borrow the same instance registered under the concrete PHP class equivalent.
    fn purifier(&self) -> &Purifier;
}

impl PurifierService for Purifier {
    fn purifier(&self) -> &Purifier {
        self
    }
}

/// The Laravel equivalent of PHP's PurifierServiceProvider.
/// Supply a typed PurifierConfig with the application's with_config.
pub struct PurifierServiceProvider;

impl PurifierServiceProvider {
    /// The service name advertised by PHP's provides().
    pub fn provides(&self) -> [&'static str; 1] {
        ["purifier"]
    }
}

impl ServiceProvider for PurifierServiceProvider {
    fn config(&self, config: &mut Config, _: &Env) {
        if config.get::<PurifierConfig>().is_none() {
            config.set(PurifierConfig::default());
        }
    }

    fn register(&self, app: &mut Registrar) {
        app.singleton(|app| async move {
            Purifier::new(app.config().get::<PurifierConfig>().cloned()).map_err(service_error)
        });
        app.singleton_as::<dyn PurifierService, _, _>(|app| async move {
            let concrete = app.resolve::<Purifier>().await?;
            Ok(concrete as std::sync::Arc<dyn PurifierService>)
        });
    }

    async fn boot(&self, app: &Container) -> laravel::Result<()> {
        app.resolve::<Purifier>().await?;
        Ok(())
    }
}

fn service_error(error: PurifierError) -> laravel::Error {
    let code = if matches!(
        error,
        PurifierError::ResourceLimit | PurifierError::UnstableFragment
    ) {
        422
    } else {
        500
    };
    laravel::abort_with(code, error.to_string())
}

/// Equivalent to PHP's global clean() helper. Resolves the current application's
/// service. Use Purifier::clean outside an application.
///
/// ```no_run
/// # async fn example() -> laravel::Result<()> {
/// let html = laravel_rust_purifier::clean("<b>Oak</b>", None).await?;
/// # Ok(())
/// # }
/// ```
pub async fn clean(input: &str, policy: Option<&PolicySelector>) -> laravel::Result<String> {
    let service = resolve().await?;
    service.clean(input, policy).map_err(service_error)
}

/// Mixed-value form of PHP's clean() helper.
pub async fn clean_value(input: &Value, policy: Option<&PolicySelector>) -> laravel::Result<Value> {
    let service = resolve().await?;
    service.clean_value(input, policy).map_err(service_error)
}

async fn resolve() -> laravel::Result<laravel::container::Inject<Purifier>> {
    if laravel::context::Context::current().is_none() {
        return Err(service_error(PurifierError::MissingConfig));
    }
    laravel::container::resolve::<Purifier>().await
}

/// The installed package version.
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}
