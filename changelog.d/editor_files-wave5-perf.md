section: Changed
- **Find stepping** — the find bar reuses its compiled matcher across next/previous and replace actions instead of recompiling the query on every step.
- **Terminal snapshots** — the debounced terminal snapshot is serialized and written on a worker thread, and inactive terminal tabs are polled once a second.
- **File tree scans** — directory pages are served by one persistent worker that caches each folder's sorted listing per epoch instead of re-reading and sorting the folder for every page or spawning a thread per page; the polling watcher checks 128 directories and 800 files per tick.
- **Workspace search** — the built-in fallback search splits the tracked file list across up to four worker threads and merges matches in tracked-file order.
- **Search results** — result-list heights are cached per layout revision instead of re-walking every row and replacement preview each frame.
- **Outline cache** — editing a file rescans only the changed line range when the edit stays outside container symbols, splicing symbols into the cached outline instead of parsing the whole file.
- **Screenshot scripts** — `scripts/screenshots.sh` and `scripts/capture.sh` render from a fixed tracked-files workspace at a stable path, so output no longer depends on the live working tree.
