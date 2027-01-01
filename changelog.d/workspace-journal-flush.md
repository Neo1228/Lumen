section: Fixed
- The session journal is flushed the way the other store files are: where the drive refuses a full flush, as network shares do on macOS, a plain one is used and the save no longer fails.
