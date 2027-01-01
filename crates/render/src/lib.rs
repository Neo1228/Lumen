//! Native GPU renderer for Lumen scenes and headless PNG snapshots.
//!
//! Two-pass pipeline: backdrop layers render into an offscreen texture and are blurred; the main target blits the blurred backdrop, draws instanced rounded rectangles, then draws shaped text through glyphon. The renderer is surface-agnostic: the same path renders to a window swapchain or an offscreen texture for headless PNG output.
//!
//! See the [crate layout](../../../docs/architecture/crates.md).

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

mod error;
mod fonts;
mod hash;
mod headless;
mod image;
mod instances;
mod pipeline;
mod renderer;
mod shader;
pub mod svg_icon;
mod text;

#[cfg(test)]
mod tests;

pub use error::{RenderError, Result};
pub use fonts::{document_fonts, prewarm_fonts, set_system_ui_font, set_ui_locale};
pub use headless::{
    Snapshot, prewarm_headless_device, render_headless, render_headless_shaped,
    render_headless_translucent, write_png,
};
pub use image::decode_png;
pub use lumen_input::{TextMeasureCache, invalidate_text_measure};
pub use renderer::{Renderer, TextureStats, WindowShape};
pub use text::{
    MeasureStats, cap_center, ellipsize_to_width, measure_stats, measure_text,
    measure_text_in_family, measure_text_numeric, measure_text_weight, reset_measure_stats,
};
