section: Fixed

- Agents can now read UTF-16 text files that start with a byte order mark, and approval cards show their changes as a text diff instead of treating them as binary.
- Edits by agents keep a file's UTF-16 or UTF-8 byte order mark and encoding.
- Connected coding agents keep that encoding too when they read, write or undo declined parts of a change.
- Searches now find matches in UTF-16 files, also without ripgrep installed.
- Turn diffs, line authorship and change counts now work for UTF-16 files.
