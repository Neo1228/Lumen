//! The headless host end to end: a script drives focus requests, keys, IME
//! events and pointer clicks into a framework text input.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "tests assert by unwrapping"
)]
