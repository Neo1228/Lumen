section: Fixed

- A session store that has grown past 256 MiB loads instead of being set aside as damaged.
- `git.*` calls from scripts no longer freeze the window while git runs.
- Reading and searching other agents' history runs in the background and shows that it is reading.
