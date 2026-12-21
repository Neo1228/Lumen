section: Changed
- **Find stepping** — the find bar reuses its compiled matcher across next/previous and replace actions instead of recompiling the query on every step.
- **Terminal snapshots** — the debounced terminal snapshot is serialized and written on a worker thread, and inactive terminal tabs are polled once a second.
