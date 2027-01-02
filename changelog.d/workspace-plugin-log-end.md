section: Fixed
- A plugin that is stopped has written the last of its log by the time the stop returns, and no longer writes it into a folder removed afterwards. Quitting stops all plugins side by side and waits once for each.
