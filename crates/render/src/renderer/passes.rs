//! Encoding of the render passes (backdrop + blur, base, overlay, window shape).

use crate::error::Result;
use crate::renderer::Renderer;
use crate::renderer::targets::Targets;
use lumen_ui::Scene;
use wgpu::{
    BindGroup, CommandEncoder, LoadOp, Operations, RenderPass, RenderPassColorAttachment,
    RenderPassDescriptor, StoreOp, TextureView,
};

/// Instance ranges and backdrop state computed while preparing a frame.
pub(super) struct FrameLayout {
    pub(super) backdrop_changed: bool,
    pub(super) backdrop_hash: u64,
    pub(super) bg_count: u32,
    pub(super) layer0_end: u32,
    pub(super) layer1_start: u32,
    pub(super) layer1_end: u32,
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

    /// Draw the icon quads of one layer (`overlay` selects layer > 0).
    fn draw_icons(&self, pass: &mut RenderPass<'_>, overlay: bool) {
        pass.set_pipeline(&self.icon_pipeline);
        pass.set_bind_group(0, &self.icon_globals_bind_group, &[]);
        pass.set_vertex_buffer(0, self.icon_buffer.slice(..));
        for (layer, key, start, end) in &self.icon_draws {
            if (*layer > 0) != overlay {
                continue;
            }
            if let Some(texture) = self.icon_cache.get(key) {
                pass.set_bind_group(1, &texture.bind_group, &[]);
                pass.draw(*start..*end, 0..1);
            }
        }
    }

    /// Base layer: rects, icons, text.
    pub(super) fn encode_main_pass(
        &self,
        encoder: &mut CommandEncoder,
        main_bind_group: &BindGroup,
        view: &TextureView,
        layer0_end: u32,
    ) -> Result<()> {
        let mut pass = begin_pass(
            encoder,
            "lumen main pass",
            view,
            LoadOp::Clear(if self.translucent {
                wgpu::Color::TRANSPARENT
            } else {
                wgpu::Color::BLACK
            }),
        );
        pass.set_pipeline(&self.main_pipeline);
        pass.set_bind_group(0, main_bind_group, &[]);
        pass.set_vertex_buffer(0, self.main_buffer.slice(..));
        pass.draw(0..6, 0..layer0_end);
        if self.icon_draws.iter().any(|(layer, ..)| *layer == 0) {
            self.draw_icons(&mut pass, false);
        }
        self.text_renderers[0].render(&self.atlas, &self.viewport, &mut pass)?;
        Ok(())
    }

    /// Overlay layer (menus, modals) drawn over the base pass, skipped when empty.
    pub(super) fn encode_overlay_pass(
        &self,
        encoder: &mut CommandEncoder,
        main_bind_group: &BindGroup,
        view: &TextureView,
        scene: &Scene,
        layout: &FrameLayout,
    ) -> Result<()> {
        let (layer1_start, layer1_end) = (layout.layer1_start, layout.layer1_end);
        let has_overlay_text = scene.texts.iter().any(|text| text.layer > 0);
        let has_overlay_icons = scene.icons.iter().any(|icon| icon.layer > 0);
        if layer1_end <= layer1_start && !has_overlay_text && !has_overlay_icons {
            return Ok(());
        }
        let mut pass = begin_pass(encoder, "lumen overlay pass", view, LoadOp::Load);
        if layer1_end > layer1_start {
            pass.set_pipeline(&self.main_pipeline);
            pass.set_bind_group(0, main_bind_group, &[]);
            pass.set_vertex_buffer(0, self.main_buffer.slice(..));
            pass.draw(0..6, layer1_start..layer1_end);
        }
        if has_overlay_icons {
            self.draw_icons(&mut pass, true);
        }
        self.text_renderers[1].render(&self.atlas, &self.viewport, &mut pass)?;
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
