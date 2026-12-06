# laravel-rust-purifier

Rust port of [mews/purifier](https://github.com/mewebstudio/Purifier) for cleaning
rich-text HTML. Use the Laravel for Rust adapter for application services and
casts, or the standalone core when you do not need a framework.

- [Getting started](getting-started.md)
- [Migrating from PHP](migrating-from-php.md)

The output is for an HTML body. It is not safe to interpolate into scripts,
style blocks, URL fields, or attribute values without the appropriate escaping.

Community package, not affiliated with Laravel.
