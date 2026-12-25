section: Fixed

- Attaching an image no longer deletes images that belong to idle chats, another window or saved chats on disk.
- Two windows no longer overwrite each other's file checkpoints, and a large checkpoint index stays readable after a restart.
- Removing agent hooks works after a reinstall, keeps a symlinked config as a link and brings back your Codex notifier.
- Retrying a reply sends the images of the original prompt and leaves the composer's attachments alone.
- Copying files on Windows treats file names as text, and agent hooks work when the data folder has spaces.
- Secret redaction leaves code that reads a secret intact, and presigned share links show when they expire.
- `lumen skills` commands find installed skills, and `plugin enable --approve` rejects an empty or very short fingerprint.
- Bot worktree cleanup keeps new or busy worktrees, Discord backs off when it cannot connect, and pull request watching no longer reports open requests as closed.
