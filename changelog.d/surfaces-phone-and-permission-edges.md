section: Fixed

- A worker's permission request is shown and allowed whole. One too long to show (16 KiB) is refused and the run says so, and a long run no longer denies every request after the 256th.
- A request whose app or command was killed leaves the list and can no longer be "allowed", and waiting requests are no longer re-read from every run log while nothing changed.
- A phone sign-in ends after 30 days on the computer too. A full device list signs out the longest unused phone and says which.
- The pairing code also expires while the computer sleeps.
- A phone tap that fails is not applied, and a tap on a request that is gone says so instead of looking done.
- The certificate fetched with `tailscale cert` is renewed while Lumen serves it, with its intermediate certificate.
- A damaged notification key is replaced and phones subscribe again, and a line cut short by a crash no longer takes the next record with it.
