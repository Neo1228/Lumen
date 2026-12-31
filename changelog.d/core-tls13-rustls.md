section: Changed
- **HTTPS now trusts the certificate authorities of your computer, not the Mozilla list that shipped inside Lumen.** A company proxy or an internal model server works once the computer trusts it. It also means that an authority installed there, by an administrator, antivirus software or a debugging proxy, can read what Lumen sends, provider keys included.
- HTTPS and browser connections now offer TLS 1.3 on every system, with a post-quantum key exchange first. macOS was limited to TLS 1.2. If an old firewall drops the larger first message, `tls_disable_post_quantum` in `pane_prefs.json` leaves that key exchange out.
- A refused certificate is shown at once, without retries, with the server it came from.
- On Linux and BSD, `SSL_CERT_FILE` and `SSL_CERT_DIR` replace the system's certificate store. Settings, the new `lumen doctor` command and the start-up log say when they do.
- Websockets (browser control, chat connectors) now go through the configured proxy. A desktop start reads proxy and certificate variables from your login shell, as a terminal start does.
- A proxy URL that cannot be used now stops requests instead of being ignored.
- An update check that cannot fetch a signature reports why, and errors no longer repeat websocket addresses with their tickets.
- Linux packages no longer depend on OpenSSL and now depend on ca-certificates.
