use std::collections::{HashMap, HashSet};

use glyphon::{Cache, SwashCache, TextAtlas, TextRenderer, Viewport};

use crate::error::Result;
use crate::renderer::Renderer;
use crate::renderer::icon_stage::{INITIAL_ICON_BUFFER, IconStage};
use crate::renderer::rect_stage::RectStage;
use wgpu::{BufferDescriptor, BufferUsages, Device, MultisampleState, Queue, TextureFormat};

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

        let (swash_cache, atlas, text_renderers, viewport) =
            create_text_stack(device, queue, format);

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
            text_cache: HashMap::new(),
            text_generation: 0,
            text_keys: Vec::new(),
            text_misses: Vec::new(),
            text_areas: [Vec::new(), Vec::new()],
            bg_instances: Vec::new(),
            main_instances: Vec::new(),
            bg_buffer,
            bg_capacity: initial_capacity,
            main_buffer,
            main_capacity: initial_capacity,
            format,
            swash_cache,
            atlas,
            text_renderers,
            viewport,
            icon_pipeline: icons.pipeline,
            icon_globals_bind_group: icons.globals_bind_group,
            icon_texture_layout: icons.texture_layout,
            icon_cache: HashMap::new(),
            bad_icons: HashSet::new(),
            icon_generation: 0,
            icon_vertices: Vec::new(),
            icon_draws: Vec::new(),
            texture_uploads: 0,
            texture_evictions: 0,
            icon_buffer: icons.buffer,
            icon_capacity: INITIAL_ICON_BUFFER,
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

/// glyphon text stack: swash cache, glyph atlas, one renderer per layer, viewport.
fn create_text_stack(
    device: &Device,
    queue: &Queue,
    format: TextureFormat,
) -> (SwashCache, TextAtlas, [TextRenderer; 2], Viewport) {
    let swash_cache = SwashCache::new();
    let cache = Cache::new(device);
    let viewport = Viewport::new(device, &cache);
    let mut atlas =
        TextAtlas::with_color_mode(device, queue, &cache, format, text_color_mode(format));
    let text_renderer0 = TextRenderer::new(&mut atlas, device, MultisampleState::default(), None);
    let text_renderer1 = TextRenderer::new(&mut atlas, device, MultisampleState::default(), None);
    let text_renderers = [text_renderer0, text_renderer1];

    (swash_cache, atlas, text_renderers, viewport)
}
