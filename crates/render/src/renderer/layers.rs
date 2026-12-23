//! The paint layers of one frame. Each distinct layer is composited whole (rects, icons,
//! text) in ascending order, so a fill on a higher layer covers everything below it.

use std::ops::Range;

use glyphon::TextRenderer;
use lumen_ui::Scene;
use wgpu::{Device, MultisampleState};

use crate::renderer::Renderer;

/// What one layer of the current frame draws.
pub(super) struct LayerDraw {
    pub(super) layer: u8,
    /// Its range in the main instance buffer.
    pub(super) rects: Range<u32>,
    /// Its text renderer (same index in `text_renderers`) holds glyphs of this frame.
    pub(super) has_text: bool,
}

impl Renderer {
    /// List the distinct layers of `scene`, ascending; the base layer is always present.
    pub(super) fn collect_layers(&mut self, scene: &Scene) {
        let mut used = [false; 256];
        used[0] = true;
        for layer in scene
            .rects
            .iter()
            .filter(|rect| !rect.backdrop)
            .map(|rect| rect.layer)
            .chain(scene.texts.iter().map(|text| text.layer))
            .chain(scene.icons.iter().map(|icon| icon.layer))
            .chain(scene.images.iter().map(|image| image.layer))
        {
            used[usize::from(layer)] = true;
        }
        self.frame_layers.clear();
        self.frame_layers.extend((0..=u8::MAX).filter_map(|layer| {
            used[usize::from(layer)].then_some(LayerDraw {
                layer,
                rects: 0..0,
                has_text: false,
            })
        }));
    }

    /// One glyph renderer per layer of the frame, created when first needed.
    pub(super) fn grow_text_renderers(&mut self, device: &Device) {
        while self.text_renderers.len() < self.frame_layers.len() {
            self.text_renderers.push(TextRenderer::new(
                &mut self.atlas,
                device,
                MultisampleState::default(),
                None,
            ));
        }
    }
}
