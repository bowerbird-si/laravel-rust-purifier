# Conformance

PHP is the oracle. The pinned PHP project in `php/` runs every case in `cases/` through
mews/purifier and writes the results to `fixtures/`. The Rust tests compare the package's
output with those fixtures.

```text
conformance/
├── cases/       inputs, one case per call or scenario, each with a stable id
├── php/         Composer project and lock file for the wrapper, engine and Laravel
├── fixtures/    PHP's output, generated and committed, with provenance
└── generate.sh  the regeneration command named in parity.toml
```

Each fixture case contains only its stable ID and observed output. Join with the same group
in `cases/` for the policy and input. The fixture count is the total number of entries in the
generated files’ `cases` lists. See [the spec](../design/SPEC.md#6-conformance-files-and-result-contract)
for the complete fixture contract.

Regenerate in the pinned image (`[environment] image` in `parity.toml`), then compare:

```sh
scripts/kit parity regenerate
scripts/kit parity check     # fails if the committed fixtures differ from what PHP generates
```

Never edit a fixture by hand. The php-parity skill describes cases, diffs and differences from PHP.
