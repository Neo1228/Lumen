//! Dictation: microphone capture, voice activity detection, WAV encoding and the worker.
//!
//! See the [crate layout](../../../docs/architecture/crates.md).

#![warn(unused_qualifications, rust_2018_idioms, unreachable_pub)]
#![warn(missing_debug_implementations, redundant_imports)]

pub mod cleanup;
pub mod detect;
pub mod native;
pub mod vad;
pub mod wav;
pub mod worker;

/// Longest single dictation clip. The recorder receives this bound and the worker stops the
/// recording at the same deadline even if the recorder ignores it.
pub const MAX_RECORD_SECONDS: u32 = 120;
/// Largest WAV uploaded or handed to whisper.
pub const MAX_WAV_BYTES: u64 = 24 * 1024 * 1024;
