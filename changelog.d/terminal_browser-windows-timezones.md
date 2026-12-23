section: Fixed

- On Windows, automation schedules with a named time zone such as `TZ=Europe/London` work: Lumen carries its own copy of the time-zone database.
- On Windows, concurrent writes to a shared store, such as two approvals from a phone at once, no longer fail at once with a lock timeout.
