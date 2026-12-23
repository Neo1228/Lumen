//! Encoding of the render passes (backdrop + blur, layers, window shape).

use crate::error::Result;
use crate::renderer::Renderer;
use crate::renderer::targets::Targets;
use wgpu::{
    BindGroup, CommandEncoder, LoadOp, Operations, RenderPass, RenderPassColorAttachment,
    RenderPassDescriptor, StoreOp, TextureView,
};

/// Instance ranges and backdrop state computed while preparing a frame.
pub(super) struct FrameLayout {
    pub(super) backdrop_changed: bool,
    pub(super) backdrop_hash: u64,
    pub(super) bg_count: u32,
    /// Instance index of the window outline ring, when shaped.
    pub(super) outline: Option<u32>,
    /// The frame has a backdrop or glass rect, so the offscreen blur targets are needed.
    pub(super) uses_targets: bool,
}

/// Begin a single-colour-attachment pass with the given load op.
fn begin_pass<'encoder>(
    encoder: &'encoder mut CommandEncoder,
    label: &str,
    view: &TextureView,
    load: LoadOp<wgpu::Color>,
) -> RenderPass<'encoder> {
    encoder.begin_render_pass(&RenderPassDescriptor {
        label: Some(label),
        color_attachments: &[Some(RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: Operations {
                load,
                store: StoreOp::Store,
            },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    })
}

impl Renderer {
    /// Draw backdrop rects into the offscreen target, then blur it.
    pub(super) fn encode_backdrop_passes(
        &self,
        encoder: &mut CommandEncoder,
        targets: &Targets,
        bg_count: u32,
    ) {
        {
            let mut pass = begin_pass(
                encoder,
                "lumen backdrop pass",
                &targets.bg_view,
                LoadOp::Clear(wgpu::Color::TRANSPARENT),
            );
            if bg_count > 0 {
                pass.set_pipeline(&self.bg_pipeline);
                pass.set_bind_group(0, &self.bg_bind_group, &[]);
                pass.set_vertex_buffer(0, self.bg_buffer.slice(..));
                pass.draw(0..6, 0..bg_count);
            }
        }
        let mut pass = begin_pass(
            encoder,
            "lumen blur pass",
            &targets.blur_view,
            LoadOp::Clear(wgpu::Color::TRANSPARENT),
        );
        pass.set_pipeline(&self.blur_pipeline);
        pass.set_bind_group(0, &targets.blur_bind_group, &[]);
        pass.draw(0..3, 0..1);
    }

    /// Draw the icon quads of one layer.
    fn draw_icons(&self, pass: &mut RenderPass<'_>, layer: u8) {
        let mut bound = false;
        for (_, key, start, end) in self.icon_draws.iter().filter(|draw| draw.0 == layer) {
            if !bound {
                pass.set_pipeline(&self.icon_pipeline);
                pass.set_bind_group(0, &self.icon_globals_bind_group, &[]);
                pass.set_vertex_buffer(0, self.icon_buffer.slice(..));
                bound = true;
            }
            if let Some(texture) = self.icon_cache.get(key) {
                pass.set_bind_group(1, &texture.bind_group, &[]);
                pass.draw(*start..*end, 0..1);
            }
        }
    }

    /// Every layer in ascending order: its rects, icons, then text.
    pub(super) fn encode_layer_pass(
        &self,
        encoder: &mut CommandEncoder,
        main_bind_group: &BindGroup,
        view: &TextureView,
    ) -> Result<()> {
        let mut pass = begin_pass(
            encoder,
            "lumen layer pass",
            view,
            LoadOp::Clear(if self.translucent {
                wgpu::Color::TRANSPARENT
            } else {
                wgpu::Color::BLACK
            }),
        );
        for (draw, text_renderer) in self.frame_layers.iter().zip(&self.text_renderers) {
            if !draw.rects.is_empty() {
                pass.set_pipeline(&self.main_pipeline);
                pass.set_bind_group(0, main_bind_group, &[]);
                pass.set_vertex_buffer(0, self.main_buffer.slice(..));
                pass.draw(0..6, draw.rects.clone());
            }
            self.draw_icons(&mut pass, draw.layer);
            if draw.has_text {
                text_renderer.render(&self.atlas, &self.viewport, &mut pass)?;
            }
        }
        Ok(())
    }

    /// Cut the corners (multiply by the rounded-rect coverage) and draw the
    /// outline ring. Skipped without a window shape.
    pub(super) fn encode_shape_pass(
        &self,
        encoder: &mut CommandEncoder,
        main_bind_group: &BindGroup,
        view: &TextureView,
        layout: &FrameLayout,
    ) {
        if self.window_shape.is_none() {
            return;
        }
        let mut pass = begin_pass(encoder, "lumen window shape pass", view, LoadOp::Load);
        pass.set_pipeline(&self.mask_pipeline);
        pass.set_bind_group(0, main_bind_group, &[]);
        pass.draw(0..3, 0..1);
        if let Some(index) = layout.outline {
            pass.set_pipeline(&self.main_pipeline);
            pass.set_bind_group(0, main_bind_group, &[]);
            pass.set_vertex_buffer(0, self.main_buffer.slice(..));
            pass.draw(0..6, index..index + 1);
        }
    }
}
