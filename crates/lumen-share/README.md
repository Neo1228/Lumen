# lumen-share

Local-first sharing for Lumen: redacted `.lumenshare` bundles (deterministic tar + gzip with a signed manifest), share destinations (file export, companion expiring link, GitHub secret gist, S3-compatible SigV4 upload), and trusted skill import with provenance.

See [the architecture guide](../../docs/architecture/crates.md).

## Dependencies

`lumen-common`, `lumen-core`, `serde`, `serde_json`, `rand`, `ureq`, `flate2`, `sha2`, `thiserror`.
