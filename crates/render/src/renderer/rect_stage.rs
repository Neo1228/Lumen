//! Pipelines and bind groups for the rounded-rect/glass pass, the backdrop blur
//! and the window-shape mask.

use crate::pipeline::{
    PipelineSpec, bind_group_layout, create_pipeline, create_rect_bind_group, create_rect_pipeline,
    pipeline_layout, sampler_entry, shader_module, texture_entry, uniform_entry,
};
use crate::shader::{BLUR_SHADER, MASK_SHADER, SHADER};
use wgpu::{
    AddressMode, BindGroup, BindGroupLayout, BlendComponent, BlendFactor, BlendOperation,
    BlendState, Device, Extent3d, FilterMode, RenderPipeline, Sampler, SamplerDescriptor,
    ShaderStages, Texture, TextureDescriptor, TextureDimension, TextureFormat, TextureUsages,
    TextureViewDescriptor,
};

pub(super) struct RectStage {
    pub(super) rect_layout: BindGroupLayout,
    pub(super) blur_layout: BindGroupLayout,
    pub(super) sampler: Sampler,
    /// Kept alive for `bg_bind_group`.
    pub(super) dummy_texture: Texture,
    pub(super) bg_bind_group: BindGroup,
    pub(super) bg_pipeline: RenderPipeline,
    pub(super) main_pipeline: RenderPipeline,
    pub(super) blur_pipeline: RenderPipeline,
    pub(super) mask_pipeline: RenderPipeline,
}

impl RectStage {
    pub(super) fn new(device: &Device, format: TextureFormat, globals: &wgpu::Buffer) -> Self {
        let rect_layout = bind_group_layout(
            device,
            "lumen rect+glass layout",
            &[
                uniform_entry(0, ShaderStages::VERTEX_FRAGMENT),
                texture_entry(1),
                sampler_entry(2),
            ],
        );
        let blur_layout = bind_group_layout(
            device,
            "lumen blur layout",
            &[texture_entry(0), sampler_entry(1)],
        );
        let sampler = backdrop_sampler(device);
        let dummy_texture = dummy_backdrop(device);
        let dummy_view = dummy_texture.create_view(&TextureViewDescriptor::default());
        let bg_bind_group = create_rect_bind_group(
            device,
            &rect_layout,
            globals,
            &dummy_view,
            &sampler,
            "lumen bg bind group",
        );

        let rect_pipeline_layout =
            pipeline_layout(device, "lumen rect pipeline layout", &[&rect_layout]);
        let blur_pipeline_layout =
            pipeline_layout(device, "lumen blur pipeline layout", &[&blur_layout]);
        let shader = shader_module(device, "lumen rounded-rect + glass shader", SHADER);
        let bg_pipeline = create_rect_pipeline(
            device,
            &rect_pipeline_layout,
            &shader,
            TextureFormat::Rgba8Unorm,
            "lumen backdrop pass pipeline",
        );
        let main_pipeline = create_rect_pipeline(
            device,
            &rect_pipeline_layout,
            &shader,
            format,
            "lumen main pass pipeline",
        );

        let blur_shader = shader_module(device, "lumen backdrop blur shader", BLUR_SHADER);
        let blur_pipeline = create_pipeline(
            device,
            &PipelineSpec {
                label: "lumen blur pipeline",
                layout: &blur_pipeline_layout,
                module: &blur_shader,
                vertex_entry: "vs_blur",
                fragment_entry: "fs_blur",
                vertex_buffers: &[],
                format: TextureFormat::Rgba8Unorm,
                blend: BlendState::REPLACE,
            },
        );

        // dst = dst * coverage on every channel (premultiplied storage).
        let multiply = BlendComponent {
            src_factor: BlendFactor::Zero,
            dst_factor: BlendFactor::SrcAlpha,
            operation: BlendOperation::Add,
        };
        let mask_shader = shader_module(device, "lumen window mask shader", MASK_SHADER);
        let mask_pipeline = create_pipeline(
            device,
            &PipelineSpec {
                label: "lumen window mask pipeline",
                layout: &rect_pipeline_layout,
                module: &mask_shader,
                vertex_entry: "vs_mask",
                fragment_entry: "fs_mask",
                vertex_buffers: &[],
                format,
                blend: BlendState {
                    color: multiply,
                    alpha: multiply,
                },
            },
        );

        Self {
            rect_layout,
            blur_layout,
            sampler,
            dummy_texture,
            bg_bind_group,
            bg_pipeline,
            main_pipeline,
            blur_pipeline,
            mask_pipeline,
        }
    }
}

fn backdrop_sampler(device: &Device) -> Sampler {
    device.create_sampler(&SamplerDescriptor {
        label: Some("lumen backdrop sampler"),
        address_mode_u: AddressMode::ClampToEdge,
        address_mode_v: AddressMode::ClampToEdge,
        address_mode_w: AddressMode::ClampToEdge,
        mag_filter: FilterMode::Linear,
        min_filter: FilterMode::Linear,
        ..SamplerDescriptor::default()
    })
}

/// 1x1 texture bound by the backdrop pass (which never reads it).
fn dummy_backdrop(device: &Device) -> Texture {
    device.create_texture(&TextureDescriptor {
        label: Some("lumen dummy backdrop"),
        size: Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format: TextureFormat::Rgba8Unorm,
        usage: TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
        texture_binding_view_dimension: None,
    })
}
