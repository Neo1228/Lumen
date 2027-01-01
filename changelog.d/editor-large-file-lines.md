section: Fixed

- A file of very many short lines no longer takes gigabytes of memory: text is held as one buffer, and past 4,000,000 lines only the first are shown, read-only.
- Open tabs hold at most 256 MiB of text together; older ones read their file again when you return to them.
- An SVG file over 2 MB is drawn as a picture again.
