use std::collections::{HashMap, HashSet};

use glyphon::{Cache, SwashCache, TextAtlas, Viewport};

use crate::error::Result;
use crate::renderer::Renderer;
use crate::renderer::icon_stage::{INITIAL_ICON_BUFFER, IconStage};
use crate::renderer::rect_stage::RectStage;
use wgpu::{BufferDescriptor, BufferUsages, Device, Queue, TextureFormat};

/// Initial size of the backdrop and main instance buffers; they grow on demand.
const INITIAL_INSTANCE_BUFFER: u64 = 64 * 1024;

impl Renderer {
    /// Build the pipelines and buffers for drawing into `format` on `device`.
    pub fn new(device: &Device, queue: &Queue, format: TextureFormat) -> Result<Self> {
        let globals = device.create_buffer(&BufferDescriptor {
            label: Some("lumen globals"),
            size: 16,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let rect = RectStage::new(device, format, &globals);
        let icons = IconStage::new(device, format, &globals);

        let initial_capacity = INITIAL_INSTANCE_BUFFER;
        let bg_buffer = device.create_buffer(&BufferDescriptor {
            label: Some("lumen backdrop instances"),
            size: initial_capacity,
            usage: BufferUsages::VERTEX | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let main_buffer = device.create_buffer(&BufferDescriptor {
            label: Some("lumen main instances"),
            size: initial_capacity,
            usage: BufferUsages::VERTEX | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let (swash_cache, atlas, viewport) = create_text_stack(device, queue, format);

        Ok(Self {
            bg_pipeline: rect.bg_pipeline,
            main_pipeline: rect.main_pipeline,
            blur_pipeline: rect.blur_pipeline,
            mask_pipeline: rect.mask_pipeline,
            window_shape: None,
            translucent: false,
            rect_layout: rect.rect_layout,
            blur_layout: rect.blur_layout,
            globals,
            sampler: rect.sampler,
            _dummy_texture: rect.dummy_texture,
            bg_bind_group: rect.bg_bind_group,
            targets: None,
            backdrop_hash: None,
            prepared_areas: Vec::new(),
            next_areas: Vec::new(),
            prepared_size: None,
            text_cache: HashMap::default(),
            text_generation: 0,
            text_keys: Vec::new(),
            text_misses: Vec::new(),
            text_areas: Vec::new(),
            frame_layers: Vec::new(),
            bg_instances: Vec::new(),
            main_instances: Vec::new(),
            bg_buffer,
            bg_capacity: initial_capacity,
            main_buffer,
            main_capacity: initial_capacity,
            format,
            swash_cache,
            atlas,
            text_renderers: Vec::new(),
            viewport,
            icon_pipeline: icons.pipeline,
            icon_globals_bind_group: icons.globals_bind_group,
            icon_texture_layout: icons.texture_layout,
            icon_cache: HashMap::default(),
            icon_inks: HashMap::default(),
            bad_icons: HashSet::new(),
            icon_generation: 0,
            icon_vertices: Vec::new(),
            icon_draws: Vec::new(),
            texture_uploads: 0,
            texture_evictions: 0,
            icon_buffer: icons.buffer,
            icon_capacity: INITIAL_ICON_BUFFER,
            encoded_at: None,
        })
    }
}

/// Glyph colours are sRGB bytes. On a byte-faithful (non-sRGB) target the
/// shader must not convert them to linear (`Web`: the browser strategy, same
/// bytes out as in); only an sRGB target, whose hardware encodes on write,
/// wants the linear conversion (`Accurate`).
pub(crate) fn text_color_mode(format: TextureFormat) -> glyphon::ColorMode {
    if format.has_srgb_suffix() {
        glyphon::ColorMode::Accurate
    } else {
        glyphon::ColorMode::Web
    }
}

/// Contrast boost of grayscale glyph coverage for white text (a quarter of it for black), per
/// platform (`docs/development/text-weight.md`). macOS: 3.0, fitted to CoreText drawing the same
/// paragraphs offscreen at 11 to 14 px, 1x and 2x (`scripts/perf/text_weight.py`). Elsewhere:
/// 0.75 is derived, not measured: DirectWrite's grayscale formula applied to our glyphs covers
/// what 0.83 does for light text and 0.47 for dark text, and 0.75 lies between (coverage within
/// 3.2% of the formula). No Windows or Linux monitor was looked at.
const TEXT_CONTRAST: f64 = if cfg!(target_os = "macos") { 3.0 } else { 0.75 };

/// glyphon text stack: swash cache, glyph atlas, viewport. Text renderers are created
/// per layer as frames need them.
fn create_text_stack(
    device: &Device,
    queue: &Queue,
    format: TextureFormat,
) -> (SwashCache, TextAtlas, Viewport) {
    let swash_cache = SwashCache::new();
    let cache = Cache::with_text_contrast(device, TEXT_CONTRAST);
    let viewport = Viewport::new(device, &cache);
    let atlas = TextAtlas::with_color_mode(device, queue, &cache, format, text_color_mode(format));

    (swash_cache, atlas, viewport)
}
