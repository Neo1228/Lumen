# Telemetry and crash reports

Both are opt-in, local-first and visible. Lumen ships no collection endpoint: nothing leaves your computer unless you configure one yourself.

## Telemetry

* The first start asks once. **No thanks** is the default answer (Enter and Escape choose it); **Turn on** needs a click. **See what is recorded** opens the log viewer first.
* Settings > Privacy > Keep a usage log on this computer turns it on or off at any time. `DO_NOT_TRACK=1`, `LUMEN_TELEMETRY_DISABLED=1` and CI environments override your choice.
* Recorded events are a closed list of counts of feature use (see the [telemetry reference](../reference/telemetry.md)): never file names, prompts, terminal output, paths or anything free-form. They are kept in `<data dir>/telemetry/events.jsonl`.
* **View log** shows each event and, when an endpoint is configured, the exact body of the next upload. **Delete data** removes the log and the outbox. Opting out also deletes the random install id.
* To send events somewhere, enter an `https://` URL in **Settings → Privacy → Telemetry endpoint** and press Apply (or run `lumen telemetry endpoint https://collector.invalid/in`, then restart Lumen). Clear the field to stop uploads and drop queued events. Plain `http://` is accepted only for `localhost`.
* While the app runs with consent and an endpoint, queued events are flushed on a background thread at most once a minute; the UI thread is never blocked by an upload. The payload carries `schema`, `install_id`, `app_version`, `platform`, `arch` and `events`.

CLI: `lumen telemetry [status|log|preview|delete|endpoint <url>]`.

## Crash reports

A panic writes a redacted report to `<data dir>/crashes/reports.json` (at most 5; repeats within 5 s are merged) containing the message, location, thread, Lumen version, OS, a backtrace and the last 64 breadcrumbs (short labels such as "update check: failed"). Breadcrumbs are also written to `<data dir>/crashes/breadcrumbs.json` so they survive process death. Secret-looking text (bearer tokens, API keys, `password=` pairs, URL `user:pass@host` credentials) is masked, Windows/WSL user directories and your home directory are written as `~`.

On the next start the crash dialog shows the report exactly as it would be copied or sent:

| Button | Does |
| --- | --- |
| Delete | Removes the report |
| Copy report | Puts the text on the clipboard |
| Copy diagnostics | Copies the report plus the diagnostics bundle (version, OS, arch, pid) |
| Report on GitHub | Opens a prefilled issue in the browser (you review it before submitting) |
| Send report | Only shown when an endpoint is configured in **Settings → Privacy → Crash report upload endpoint** or with `lumen crash endpoint <url>`; uploads the shown text, the optional note (up to 8000 characters) and the diagnostics bundle once |
| Dismiss / Open folder | Close the dialog (the report stays listed by `lumen crash`) / open the data folder |

CLI: `lumen crash [list|show <id>|delete [id]|endpoint <url>]`.
