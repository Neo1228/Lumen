use std::collections::{HashMap, HashSet};

use glyphon::{SwashCache, TextAtlas, TextRenderer, Viewport};

use crate::renderer::icons::{IconKey, IconTexture};
use crate::renderer::targets::Targets;
use crate::text::{CachedText, TextAreaSpec, TextKey};
use wgpu::{BindGroup, BindGroupLayout, RenderPipeline, Sampler, TextureFormat};

mod frame;
mod icon_stage;
pub(crate) mod icons;
pub use icons::TextureStats;
mod new;
mod passes;
mod rect_stage;
mod targets;

#[cfg(test)]
pub(crate) use new::text_color_mode;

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
    text_cache: HashMap<TextKey, CachedText>,
    text_generation: u64,
    text_keys: Vec<TextKey>,
    /// Indices into the scene's texts that missed `text_cache` this frame.
    text_misses: Vec<usize>,
    /// Text areas of each layer, reused across frames (no `Vec<TextArea>` per frame).
    text_areas: [Vec<TextAreaSpec>; 2],
    bg_instances: Vec<f32>,
    main_instances: Vec<f32>,
    bg_buffer: wgpu::Buffer,
    bg_capacity: u64,
    main_buffer: wgpu::Buffer,
    main_capacity: u64,
    format: TextureFormat,
    swash_cache: SwashCache,
    atlas: TextAtlas,
    text_renderers: [TextRenderer; 2],
    viewport: Viewport,
    icon_pipeline: RenderPipeline,
    icon_globals_bind_group: BindGroup,
    icon_texture_layout: BindGroupLayout,
    icon_cache: HashMap<IconKey, IconTexture>,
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

    /// The texture format this renderer draws into.
    #[must_use]
    pub const fn format(&self) -> TextureFormat {
        self.format
    }
}

#[cfg(test)]
impl Renderer {
    /// Cached icon textures (bounded-cache tests).
    pub(crate) fn icon_cache_len(&self) -> usize {
        self.icon_cache.len()
    }

    /// Remembered invalid icon sources.
    pub(crate) fn bad_icon_len(&self) -> usize {
        self.bad_icons.len()
    }

    /// Cached shaped text buffers (bounded-cache tests).
    pub(crate) fn text_cache_len(&self) -> usize {
        self.text_cache.len()
    }

    /// Size of the offscreen backdrop/blur targets, when one exists (lazy-target tests).
    pub(crate) fn target_size(&self) -> Option<(u32, u32)> {
        self.targets.as_ref().map(|targets| targets.size)
    }
}
