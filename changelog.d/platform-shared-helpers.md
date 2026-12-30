section: Changed
- Sign-in verifiers, pairing codes and device tokens now all come from the same cryptographic random generator, including on systems without `/dev/urandom`.
- Saved browser cookies and policy, source preferences, companion data, computer-use settings, SSH key files and workspace trust are written through one crash-safe writer.
