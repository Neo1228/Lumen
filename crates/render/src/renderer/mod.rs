use std::collections::{HashMap, HashSet};
use std::time::Instant;

use glyphon::{SwashCache, TextAtlas, TextRenderer, Viewport};

use crate::hash::KeyState;
use crate::renderer::icons::{IconKey, IconTexture};
use crate::renderer::targets::Targets;
use crate::text::{CachedText, PreparedArea, TextAreaSpec, TextKey};
use wgpu::{BindGroup, BindGroupLayout, RenderPipeline, Sampler, TextureFormat};

mod frame;
mod icon_stage;
pub(crate) mod icons;
pub use icons::TextureStats;
mod layers;
mod new;
mod passes;
mod rect_stage;
mod targets;

/// Rounded-window shape for a transparent, borderless window. All sizes are
/// physical px (the host multiplies by the scale factor).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindowShape {
    /// Corner radius of the window outline.
    pub radius: f32,
    /// Optional ring drawn inside the edge after the corners are cut.
    pub outline: Option<lumen_ui::Color>,
    pub outline_width: f32,
}

/// GPU renderer for a [`lumen_ui::Scene`]: rects, glyphs, icons and images,
/// with backdrop blur and an optional rounded window shape. Owns the glyph atlas and the
/// text, icon and instance caches; one per surface format.
pub struct Renderer {
    bg_pipeline: RenderPipeline,
    main_pipeline: RenderPipeline,
    blur_pipeline: RenderPipeline,
    mask_pipeline: RenderPipeline,
    window_shape: Option<WindowShape>,
    /// Clear the frame to transparent instead of black (translucent window).
    translucent: bool,
    rect_layout: BindGroupLayout,
    blur_layout: BindGroupLayout,
    globals: wgpu::Buffer,
    sampler: Sampler,
    // Keep the dummy texture alive for the background pass bind group.
    _dummy_texture: wgpu::Texture,
    bg_bind_group: BindGroup,
    targets: Option<Targets>,
    backdrop_hash: Option<u64>,
    text_cache: HashMap<TextKey, CachedText, KeyState>,
    text_generation: u64,
    text_keys: Vec<TextKey>,
    /// Indices into the scene's texts that missed `text_cache` this frame.
    text_misses: Vec<usize>,
    /// Text areas of one layer, reused across layers and frames (no `Vec<TextArea>` per frame).
    text_areas: Vec<TextAreaSpec>,
    /// The layers of the current frame, ascending.
    frame_layers: Vec<layers::LayerDraw>,
    /// The areas the glyph renderers hold, and the ones of the current frame.
    prepared_areas: Vec<PreparedArea>,
    next_areas: Vec<PreparedArea>,
    /// Target size `prepared_areas` was prepared for; `None` until a preparation succeeds.
    prepared_size: Option<(u32, u32)>,
    bg_instances: Vec<f32>,
    main_instances: Vec<f32>,
    bg_buffer: wgpu::Buffer,
    bg_capacity: u64,
    main_buffer: wgpu::Buffer,
    main_capacity: u64,
    format: TextureFormat,
    swash_cache: SwashCache,
    atlas: TextAtlas,
    /// Indexed like `frame_layers`; grows with the deepest frame seen.
    text_renderers: Vec<TextRenderer>,
    viewport: Viewport,
    icon_pipeline: RenderPipeline,
    icon_globals_bind_group: BindGroup,
    icon_texture_layout: BindGroupLayout,
    icon_cache: HashMap<IconKey, IconTexture, KeyState>,
    /// Ink bounds by document address and length.
    icon_inks: HashMap<(usize, usize), Option<crate::svg_icon::IconInk>, KeyState>,
    /// Sources that failed to rasterise (bounded by `BAD_ICON_LIMIT`): a broken
    /// icon is not parsed again every frame.
    bad_icons: HashSet<&'static str>,
    icon_generation: u64,
    texture_uploads: u64,
    texture_evictions: u64,
    icon_vertices: Vec<f32>,
    icon_draws: Vec<(u8, IconKey, u32, u32)>,
    icon_buffer: wgpu::Buffer,
    icon_capacity: u64,
    /// When the last command buffer was finished; `None` until a host asks for frame timing.
    encoded_at: Option<Instant>,
}

impl std::fmt::Debug for Renderer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Renderer")
            .field("format", &self.format)
            .field("window_shape", &self.window_shape)
            .field("cached_texts", &self.text_cache.len())
            .field("cached_icons", &self.icon_cache.len())
            .finish_non_exhaustive()
    }
}

impl Renderer {
    /// Cut the frame to a rounded window shape (`None`: plain rectangle, the
    /// default and the headless behaviour). The target must be able to hold
    /// transparency (premultiplied alpha) for the cut corners to show through.
    pub fn set_window_shape(&mut self, shape: Option<WindowShape>) {
        self.window_shape = shape.filter(|s| s.radius.is_finite() && s.radius > 0.0);
    }

    /// Clear the frame to transparent (`true`) instead of opaque black, so translucent fills
    /// composite over the window behind (the target must hold premultiplied alpha). Opaque
    /// fills draw identically either way.
    pub fn set_translucent(&mut self, translucent: bool) {
        self.translucent = translucent;
    }

    /// Record, from the next frame on, when its command buffer is finished (frame timing).
    pub fn mark_submits(&mut self) {
        self.encoded_at.get_or_insert_with(Instant::now);
    }

    /// The time the last [`Renderer::render_scene`] finished encoding, when marking is on.
    #[must_use]
    pub const fn encoded_at(&self) -> Option<Instant> {
        self.encoded_at
    }

    /// The texture format this renderer draws into.
    #[must_use]
    pub const fn format(&self) -> TextureFormat {
        self.format
    }
}

#[cfg(test)]
impl Renderer {}
