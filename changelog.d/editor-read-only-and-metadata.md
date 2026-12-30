section: Fixed
- Saving a file without write permission now asks before overwriting it.
- A save that is cut off by a crash leaves nothing in the project: the old text is offered back at the next start.
- Saving on SMB or NFS shares no longer fails when the drive flush is not supported.
- A save keeps a file's hard links, extended attributes and ACLs.
