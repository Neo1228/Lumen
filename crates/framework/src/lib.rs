//! Lumen native GPU-rendered Rust UI framework with a retained element runtime and headless tooling.
//!
//! The public surface is a plain Rust state struct, a `view(&S, &mut Cx<S>) -> El` function, keyed elements, closures that mutate state, springs that advance between commits, and a deterministic headless runtime for PNG snapshots, element trees and scripted input.
//!
//! See the [crate layout](../../../docs/architecture/crates.md) and the [framework guide](../../../docs/architecture/framework.md).

#![warn(unreachable_pub, unused_qualifications, rust_2018_idioms)]
#![warn(clippy::print_stdout)]
#![warn(missing_debug_implementations, redundant_imports)]
#![warn(
    clippy::too_many_lines,
    clippy::map_err_ignore,
    clippy::clone_on_ref_ptr,
    clippy::allow_attributes_without_reason,
    clippy::must_use_candidate,
    clippy::return_self_not_must_use
)]

pub mod accessibility;
mod app;
mod context_key;
mod error;
mod frame_stats;
mod headless;
mod host;
mod input;
mod key_probe;
mod options;
mod pinch;
mod script_query;
mod startup_alert;
mod window;

#[cfg(test)]
mod tests;

pub use app::{Announce, AppSpec, OpenRequest, SceneEntry, SceneList, run, try_run};
pub use context_key::{deliver_queued_key, keyboard_context_menu};
pub use error::{RunError, ScriptError, UsageError};
pub use headless::render_scene;
pub use host::{install_host_services, install_renderer_measure};
pub use key_probe::press_named_key;
pub use lumen_ui::{
    AccessInfo, Align, Anchor, AnchorAlign, Announcement, CaretMotion, Color, Cx, Direction, Edges,
    El, Env, FOCUS_REQUEST_FRAMES, FontWeight, HandlerKind, HitInfo, HitTarget, IconPrimitive,
    IconSpec, Image, ImagePrimitive, InputRegion, InputSpec, Justify, LayoutKind, LayoutNode, Live,
    MAX_IMAGE_SIDE, MAX_TREE_DEPTH, Motion, NodeKind, NumericValue, Overflow, Position, Preedit,
    Rect, RectPrimitive, Runtime, SCROLL_LINE_PX, Scene, ScrollKey, ScrollRegion, ScrollbarStyle,
    Shadow, ShadowLayer, Side, Size, Style, TEXT_LINE_HEIGHT_RATIO, TextField, TextLine, TextLines,
    TextPrimitive, TextSpec, Theme, ViewFn, build_scene, col, contrast_ratio, el, motion,
    resolve_corner_radii, row, scale, text, tok, type_,
};
pub use lumen_ui::{
    DURATION_BASE, DURATION_FAST, DURATION_MEDIUM, DURATION_SLOW, Easing, Enter, EnterRange, Flash,
    FlashStop, SCROLLBAR_IDLE, SHIMMER_LAYERS, SHIMMER_PERIOD, SKELETON_PERIOD, SPIN_SMOOTH,
    SPINNER_PERIOD, SPINNER_STEPS, SWEEP_LAYERS, Shimmer, Transition, loop_phase, transitions,
};
pub use pinch::{PinchHandler, pinch};
pub use window::{GLASS_BACKEND_CODES, GLASS_BLOCKER_CODES, wake};
// `RoundedClip` appears in the public fields of the scene primitives.
pub use input::{
    Chord, ChordKey, ChordMods, CursorKind, FocusRequest, HoldChord, ImeEvent, KeyInput,
    PointerDown, RawChord, WindowCommand,
};
pub use lumen_ui::RoundedClip;
// Host-service traits of the leaf, for apps that install their own clipboard or measure.
pub use lumen_input::{
    Clipboard, TextMeasure, TextMeasureCache, install_clipboard, install_text_measure,
    invalidate_text_measure,
};
// Native menu bar description the app hands to `AppSpec::native_menu`.
pub use lumen_input::{
    GlassPhase, GlassStatus, MenuRole, NativeMenu, NativeMenuBar, NativeMenuItem, NativeMenuKind,
};

/// The renderer, for apps that measure text or drive a GPU target themselves.
pub mod render {
    pub use lumen_render::{
        MeasureStats, RenderError, Renderer, Result, Snapshot, TextMeasureCache, TextureStats,
        WindowShape, cap_center, decode_png, ellipsize_to_width, measure_stats, measure_text,
        measure_text_in_family, measure_text_weight, render_headless, render_headless_shaped,
        reset_measure_stats, set_system_ui_font, set_ui_locale, write_png,
    };
}

/// Copy text to the OS clipboard. Returns false when the clipboard is unavailable.
#[allow(
    clippy::must_use_candidate,
    reason = "a side effect first; callers may ignore whether the clipboard took the text"
)]
pub fn set_clipboard(text: &str) -> bool {
    let Ok(mut clipboard) = arboard::Clipboard::new() else {
        return false;
    };
    clipboard.set_text(text).is_ok()
}
