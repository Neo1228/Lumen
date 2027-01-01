section: Changed

- The editor opens and edits files up to 128 MB (it was 2 MB). Above 2 MB the language server, folding, outline and rendered previews are off, above 8 MB also crash-recovery copies, and a line above the text says so.
- A file with one very long line stays usable: it wraps into fixed-width rows without syntax colours.
- Typing in a large file is much faster: a 32 MB file takes about 3 ms a keystroke instead of 20 ms, and the frame 1 ms instead of 23 ms.
