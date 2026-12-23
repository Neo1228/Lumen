section: Changed

- Command line: every listed command now does its work or exits non-zero. `pair`, `account`, `workspace cleanup`, `linear`, `jira`, the browser verbs and `computer` act on the real stores and tools; commands that only printed success (`auth`, `environment`, `vm`, `profile`, Google and Slack verbs and others) and ignored flags are gone.
- `lumen serve` prints a QR code for the pair page and accepts `--tailscale`; `lumen pair new` issues a pairing code to a running server, and `lumen pair revoke` takes effect without a restart.
