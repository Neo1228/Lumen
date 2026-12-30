section: Changed

- `lumen remote` now refuses to start when `authorized_keys` can be written by other users, and says which `chmod` to run.
- One SSH connection to `lumen remote` can hold at most 4 channels, and the SSH library was updated for its security fixes.
- Plain `http://` requests are now forwarded by an HTTP(S) proxy instead of tunnelled with `CONNECT`; HTTPS is still tunnelled.
