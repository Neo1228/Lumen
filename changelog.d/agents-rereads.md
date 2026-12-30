section: Changed

- The built-in agent no longer sends an unchanged file twice in one turn, and sends only the changed lines of a file it has read before.
- A turn that only re-reads the same content is stopped with the reason, instead of running to the turn limit.
