section: Fixed

- A diff too long for the approval card can now be approved: page through every file and hunk, keep or skip hunks, and Allow turns on once the last part was shown.
- A long command is no longer cut before the card shows it. Up to 256 KiB is shown whole; a longer one can only be denied, and the card says why.
- The phone page, `lumen approvals` and the SSH prompt allow only what they showed in full. `lumen approvals approve` prints a request you have not listed yet and asks you to run it again.
- A click or Enter aimed at one request never answers the one that takes its place, and a new request no longer replaces the card already shown.
- Time-outs nobody saw stay counted until dismissed, the orchestration history shows the newest answers, and long names or long requests no longer hide what was approved or push the composer out of a small window.
