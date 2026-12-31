section: Changed

- Lumen reads only the files, folders and variables it writes itself: `.lumen` in a workspace, its own data directory and `LUMEN_HOME`. Fallbacks and conversions for older layouts are gone.
- A phone is recognised only by the SHA-256 of its sign-in token. A pairing stored with any other hash is dropped, and the phone pairs again.
- `engines` in a plugin manifest takes `lumen` and `hostApi`, and the author goes in `author`: the undocumented other spellings are refused.
