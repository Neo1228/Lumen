section: Fixed

- Bot connectors, bot schedules and automations run in one Lumen process per data folder. Commands, SSH hosts and extra windows no longer take a bot's messages or run a schedule twice, and another window takes over when the running one quits.
- A second window no longer turns Tailscale Serve off for the window that serves phones.
- Files on a remote host that differ only in letter case no longer share one local copy.
- An approval answer given while the SSH link drops reaches the host, a card answered elsewhere closes, and a turn that could not be reached is tried again without clearing its partial reply.
- Times and quiet hours follow daylight saving and a changed time zone while Lumen runs, on Windows too.
- A desktop notice says when a phone was signed out to make room, or its certificate could not be renewed.
- The hooks review lists events that Lumen does not know.
