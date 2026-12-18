//! Size-dependent offscreen targets: the backdrop texture, its blurred copy and
//! the bind groups that read them.

use crate::error::{RenderError, Result};
use crate::pipeline::{create_rect_bind_group, texture_bind_group};
use crate::renderer::Renderer;
use wgpu::{
    BindGroup, Device, Extent3d, Texture, TextureDescriptor, TextureDimension, TextureFormat,
    TextureUsages, TextureView, TextureViewDescriptor,
};

/// Textures and bind groups for one target size; replaced when the size changes.
pub(super) struct Targets {
    pub(super) size: (u32, u32),
    /// Owned so the views below stay valid.
    _bg_texture: Texture,
    pub(super) bg_view: TextureView,
    _blur_texture: Texture,
    pub(super) blur_view: TextureView,
    pub(super) blur_bind_group: BindGroup,
    pub(super) main_bind_group: BindGroup,
}

impl Renderer {
    /// Take the offscreen targets for `width` x `height`, recreating them (and
    /// invalidating the cached backdrop) when the size changed. The caller puts
    /// them back in `self.targets` when the frame is done, so a frame that
    /// fails midway simply rebuilds them next time.
    pub(super) fn take_targets(
        &mut self,
        device: &Device,
        width: u32,
        height: u32,
    ) -> Result<Targets> {
        if let Some(targets) = self.targets.take()
            && targets.size == (width, height)
        {
            return Ok(targets);
        }
        let max = device.limits().max_texture_dimension_2d;
        if width > max || height > max {
            return Err(RenderError::InvalidSize { width, height, max });
        }
        let size = Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let bg_texture = create_target(
            device,
            "lumen backdrop texture",
            size,
            TextureUsages::RENDER_ATTACHMENT
                | TextureUsages::TEXTURE_BINDING
                | TextureUsages::COPY_DST,
        );
        let bg_view = bg_texture.create_view(&TextureViewDescriptor::default());
        let blur_texture = create_target(
            device,
            "lumen glass blur texture",
            size,
            TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
        );
        let blur_view = blur_texture.create_view(&TextureViewDescriptor::default());
        let blur_bind_group = texture_bind_group(
            device,
            &self.blur_layout,
            &bg_view,
            &self.sampler,
            "lumen blur bind group",
        );
        let main_bind_group = create_rect_bind_group(
            device,
            &self.rect_layout,
            &self.globals,
            &blur_view,
            &self.sampler,
            "lumen main bind group",
        );
        self.backdrop_hash = None;
        Ok(Targets {
            size: (width, height),
            _bg_texture: bg_texture,
            bg_view,
            _blur_texture: blur_texture,
            blur_view,
            blur_bind_group,
            main_bind_group,
        })
    }
}

fn create_target(device: &Device, label: &str, size: Extent3d, usage: TextureUsages) -> Texture {
    device.create_texture(&TextureDescriptor {
        label: Some(label),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format: TextureFormat::Rgba8Unorm,
        usage,
        view_formats: &[],
        texture_binding_view_dimension: None,
    })
}
