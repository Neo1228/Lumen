section: Changed

- The agent's `symbol_map` lists the files that other files refer to most first, instead of the first files by name.
- Shell commands run by the agent start and finish sooner in large folders: unchanged files are no longer read again for each restore snapshot.
