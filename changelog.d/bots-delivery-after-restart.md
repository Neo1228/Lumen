section: Fixed

- A webhook run that was cut short by a crash or by quitting Lumen is no longer started a second time. It is listed as interrupted so you can check what the bot already did.
- Discord bots now receive messages sent while Lumen was closed or disconnected (the newest 500 per channel from the last 24 hours), and the home chat says when earlier ones were left out.
