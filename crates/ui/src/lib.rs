//! Retained element tree, flex layout, analytic springs, input runtime, themes and a renderer-agnostic scene.
//!
//! The same `Runtime` drives a native window or a deterministic headless session. Views are plain Rust functions returning an `El` tree; state lives in a plain Rust struct `S`; handlers are queued closures over `&mut S`.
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

mod access;
mod el;
mod geometry;
mod image;
mod layout;
mod runtime;
pub mod scale;
mod scene;
mod scroll;
mod shadow;
mod style;
mod text_field;
mod theme;

#[cfg(test)]
mod tests;

pub use access::{AccessInfo, AccessTreeSpec, Live, NumericValue, TextLine, TextLines};
pub use el::{El, HandlerKind, IconSpec, InputSpec, MAX_TREE_DEPTH, NodeKind, col, el, row, text};
pub use geometry::{
    Align, Anchor, AnchorAlign, Color, Direction, Edges, Justify, Motion, Position, Rect, Side,
    Size, motion,
};
pub use image::{Image, MAX_IMAGE_SIDE};
pub use lumen_input::{FocusRequest, FocusTarget, TreeId};
pub use runtime::{
    Announcement, Cx, DURATION_BASE, DURATION_FAST, DURATION_MEDIUM, DURATION_SLOW, Easing, Enter,
    Env, FOCUS_REQUEST_FRAMES, Flash, FlashStop, MOTION_STEP_MAX, Runtime, SCROLL_LINE_PX,
    SCROLLBAR_IDLE, SHIMMER_PERIOD, SKELETON_PERIOD, SPIN_SMOOTH, SPINNER_PERIOD, SPINNER_STEPS,
    SWEEP_LAYERS, ScrollKey, Transition, ViewFn, contrast_ratio, loop_phase, transitions,
};
pub use scene::{
    CollapseRange, EnterRange, FlashRange, HitInfo, HitTarget, IconPrimitive, ImagePrimitive,
    InputRegion, LayoutKind, LayoutNode, RectPrimitive, SHIMMER_LAYERS, Scene, Shimmer, Sweep,
    TextPrimitive, build_scene,
};
pub use scroll::{Overflow, RoundedClip, ScrollRegion, ScrollbarStyle, resolve_corner_radii};
pub use shadow::{MAX_SHADOW_LAYERS, Shadow, ShadowLayer, ShadowRect, shadow_rects};
pub use style::{
    FontWeight, MAX_UI_ZOOM, MIN_UI_ZOOM, Style, TEXT_INPUT_PAD_X_PX, TEXT_INPUT_PAD_Y_PX,
    TEXT_LINE_HEIGHT_RATIO, TextSpec,
};
pub use text_field::{Motion as CaretMotion, Preedit, TextField};
pub use theme::{Theme, tok, type_};
