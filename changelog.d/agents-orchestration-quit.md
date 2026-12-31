section: Changed
- Quitting Lumen now ends the orchestration agents, reviewers and gate commands it started, also those that work through a provider, instead of leaving them working unseen. **Resume** continues their tasks without using an attempt, and the inbox names the runs that wait for it.
- Ctrl+C, `SIGTERM` and `SIGHUP` do the same for `lumen orchestrate` commands that drive a run, and for `lumen serve`. A terminal that closes is one such request, and so is a stop that reaches the agents in the same moment: neither fails a task or uses an attempt.
