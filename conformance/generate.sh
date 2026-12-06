#!/usr/bin/env sh
# Run with scripts/kit parity regenerate, which selects the image pinned in parity.toml.
set -eu
cd "$(dirname "$0")/php"
umask 022
case_cache=$(mktemp -d)
trap 'rm -rf "$case_cache"' EXIT
composer install --no-interaction --no-progress --no-plugins --no-scripts
php generate.php "$case_cache"
