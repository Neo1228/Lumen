section: Fixed
- Language servers now get correct positions in files with `\r\n` or lone `\r` line endings, and a save made while the server is starting is no longer dropped.
- Format on save no longer loses a save when a format is already running or the language server stops; failures show as errors.
