section: Added
- On APFS and Linux reflink file systems, a new worktree of a Cargo project starts with a copy-on-write clone of the build cache, so its first build compiles only the project's own crates.
