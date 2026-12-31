section: Changed

- `allow_unsigned` in `updates.json` no longer has any effect in a build with an embedded release key.
- Releases carry a build provenance attestation and a CycloneDX SBOM per platform, and a manually dispatched release of a tag needs the same signing secrets as a tag push.
