section: Fixed
- HTTPS and browser connections now offer TLS 1.3 on every system, with a post-quantum key exchange first. macOS was limited to TLS 1.2.
- Certificates that this computer trusts, such as a company proxy or an internal model server, are now accepted. A refused certificate is reported with the server it came from.
- Linux packages no longer depend on OpenSSL and now depend on ca-certificates.
