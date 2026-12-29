section: Changed

- A start from the Dock, Finder or a Linux launcher opens the window without waiting for the login shell (usually 0.2–0.4 s, up to 10 s for a slow shell). Agents, terminals and other programs Lumen starts wait for the shell's answer, and the provider list and CLI logins are read again when it arrives.
- A login shell that does not answer within 10 seconds is reported in the status bar instead of silently leaving tools and keys missing.
