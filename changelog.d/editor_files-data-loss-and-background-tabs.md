section: Fixed
- **CSV/TSV row loss** — a table with more than 5000 rows can no longer be edited as a table, so saving never drops the rows past the cap.
- **Background tabs** — dirty tabs that are not in front are now auto-saved after the delay, follow external disk changes (clean tabs reload, dirty tabs are marked as conflicting and never overwritten).
- **External-change banner** — choosing Keep My Edits no longer brings the banner back every second, and Reload keeps the discarded edits one Undo away.
- **Explorer** — symbolic links are listed as leaves with a link icon (never followed), and a folder that cannot be read shows a Retry row.
section: Added
- **Audio playback** — the audio card plays, pauses and stops inside the app on macOS.
