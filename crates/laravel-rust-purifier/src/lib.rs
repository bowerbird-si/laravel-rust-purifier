//! Rust port of mews/purifier: independent Rust port of mews/purifier: HTML sanitization for Laravel for Rust. Community package, not affiliated with Laravel.
//!
//! Upstream: <https://github.com/mewebstudio/Purifier>
//!
//! ```
//! assert_eq!(laravel_rust_purifier::version(), env!("CARGO_PKG_VERSION"));
//! ```
#![forbid(unsafe_code)]
#![deny(missing_docs)]

/// The version of this crate.
///
/// ```
/// assert!(!laravel_rust_purifier::version().is_empty());
/// ```
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[cfg(test)]
mod tests {
    #[test]
    fn version_is_set() {
        assert_eq!(super::version(), env!("CARGO_PKG_VERSION"));
    }
}
