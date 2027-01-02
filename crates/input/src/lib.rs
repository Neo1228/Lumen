//! Host-independent input and host-service types shared by the windowing crate and the app logic.
//!
//! Normalized key and pointer events, chords, cursor kinds, window commands, and the clipboard and text-measure hooks. No dependency on winit, wgpu or any first-party crate, so logic crates and their tests do not link the GPU stack.
//!
//! `lumen-framework` re-exports every item, so `lumen_framework::KeyInput` keeps working. See the [crate layout](../../../docs/architecture/crates.md).

#![warn(unreachable_pub)]
#![warn(unused_qualifications, rust_2018_idioms)]
#![warn(clippy::print_stdout)]
#![warn(missing_debug_implementations, redundant_imports)]
#![warn(
    clippy::map_err_ignore,
    clippy::clone_on_ref_ptr,
    clippy::allow_attributes_without_reason,
    clippy::must_use_candidate,
    clippy::return_self_not_must_use
)]

pub mod chord;
mod glass;
mod host;
mod key;
mod menu;
pub mod spans;

pub use glass::{GlassPhase, GlassStatus};
pub use host::{
    Clipboard, KeyHasher, MEASURE_GENERATION_CAP, TextMeasure, TextMeasureCache, clipboard_text,
    has_text_measure, install_clipboard, install_text_measure, invalidate_text_measure,
    measure_text, measure_text_cached_with, measure_text_cached_with_family, measure_text_family,
    measure_text_weight, set_clipboard, set_text_measure_context, text_measure_epoch,
};
pub use key::{
    Chord, ChordKey, ChordMods, CursorKind, FocusRequest, FocusTarget, HoldChord, ImeEvent,
    KeyInput, PointerDown, RawChord, TreeId, WindowCommand,
};
pub use menu::{MenuRole, NativeMenu, NativeMenuBar, NativeMenuItem, NativeMenuKind};
