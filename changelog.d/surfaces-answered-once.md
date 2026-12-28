section: Fixed

- An approval is answered exactly once. A late, repeated or second phone's answer is refused with how it was answered, and the phone page shows that instead of looking sent.
- An approval that runs out of time on the computer is written to the evidence ledger as timed out.
- Waiting bots and orchestration workers notify paired phones, without the command or conversation.
- Trimming a full evidence ledger can no longer lose a record another writer is appending.
- Run logs that record a timed-out worker request stay readable by an earlier Lumen.
- Restore copies are removed after 30 days, past 512 MiB, with their deleted chat, bot or bot conversation, and the phone's changed-files view never lists them.
