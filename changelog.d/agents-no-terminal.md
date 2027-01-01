section: Fixed
- Agents and gate commands started from a terminal no longer hang when something asks for a password there: they run without that terminal, and `git` and `ssh` fail at once with the reason.
