section: Added

- IPC gains filesystem, git, terminal, browser-tab, settings, telemetry, updater, notification, diagnostics, window, automation, bot and badge methods; workspace paths are confined, prompts and notes are capped, token lists omit hashes and expired tokens, the master digest is cached, and endpoint metadata carries channel/commit.
- MCP speaks protocol revision 2025-11-25, accepts 64 MiB lines, advertises empty resources/prompts lists, ignores cancellations, and stays alive as a no-tools server when the app is down while reusing one headless state.
- Updater classifies macOS `.app.zip` as an installable macOS payload, checks other windows before installing, wakes delayed releases on time, hides the Windows helper and forwards relaunch arguments, and the release workflow packs `.app.tar.gz` and signs through `release_checksums.sh`.
- Telemetry flushes queued events on a background thread at most once a minute and adds platform/arch to the upload; crashes store five reports, redact URL credentials and Windows/WSL user paths, persist breadcrumbs, carry notes and diagnostics, and show upload failures.
- Notifications pass the chosen system sound to the banner, probe the Linux notification service with a timeout, hide the Windows PowerShell helper, dedupe repeated banners and cap bursts with a `cooldown` reason.
- Deep links accept share pages and bare ids, keep per-kind pending share/connector/access tokens, and dedupe repeated links with a burst guard.
