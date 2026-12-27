section: Security

- Skills, commands and project instruction files are pinned by content when first seen. A changed skill or command is switched off and a changed instruction file is sent in its approved version until you read the difference on the Skills page and approve it.
- The Skills page and the skill import preview warn, with line numbers, about hidden characters, code that is downloaded and run, credential file access and long encoded data.
- The Skills page lists the project instruction files and shows for every item whether it is always loaded or on demand and about how many tokens it costs. The Context panel shows the token cost of each instruction file.
- Updating an installed skill no longer turns the new contents on by itself: review the change first.
- Skills installed into `.lumen/skills` are now listed for the model.
- A skill folder too large to check (over 32 MB, 512 files or 12 levels) is held back.
