section: Fixed
- A settings or store file that cannot be read is no longer treated as empty: a copy is kept (the last three), and a file that cannot be copied is not saved over. A newer Lumen's extra fields survive a save by this one. A `.lumen/repo.json` with a typo is not overwritten.
- Quick commands, workspace list settings, skill states and remote state keep what another window saved.
