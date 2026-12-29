section: Changed

- Frames that repaint unchanged text, such as a running spinner or a blinking caret, take much less CPU, and large views lay out faster.
- A long line of markdown with many unmatched `*`, `_` or `[a](` no longer stalls the window.
- A terminal with a minimum contrast redraws about three times faster.
- A program that prints faster than the window can follow is now slowed down instead of filling memory, when the terminal keeps running in the background service.
