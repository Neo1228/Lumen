//! Textured-quad pipeline that draws rasterised SVG icons.

use crate::pipeline::{
    bind_group_layout, create_icon_pipeline, pipeline_layout, sampler_entry, shader_module,
    texture_entry, uniform_entry,
};
use crate::shader::ICON_SHADER;
use wgpu::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BufferDescriptor,
    BufferUsages, Device, RenderPipeline, ShaderStages, TextureFormat,
};

/// Initial size of the icon vertex buffer; it grows on demand.
pub(super) const INITIAL_ICON_BUFFER: u64 = 4096;

pub(super) struct IconStage {
    pub(super) pipeline: RenderPipeline,
    pub(super) globals_bind_group: BindGroup,
    pub(super) texture_layout: BindGroupLayout,
    pub(super) buffer: wgpu::Buffer,
}

impl IconStage {
    pub(super) fn new(device: &Device, format: TextureFormat, globals: &wgpu::Buffer) -> Self {
        let shader = shader_module(device, "lumen icon shader", ICON_SHADER);
        let globals_layout = bind_group_layout(
            device,
            "lumen icon globals layout",
            &[uniform_entry(0, ShaderStages::VERTEX)],
        );
        let texture_layout = bind_group_layout(
            device,
            "lumen icon texture layout",
            &[texture_entry(0), sampler_entry(1)],
        );
        let layout = pipeline_layout(
            device,
            "lumen icon pipeline layout",
            &[&globals_layout, &texture_layout],
        );
        let pipeline = create_icon_pipeline(device, &layout, &shader, format);
        let globals_bind_group = device.create_bind_group(&BindGroupDescriptor {
            label: Some("lumen icon globals bind group"),
            layout: &globals_layout,
            entries: &[BindGroupEntry {
                binding: 0,
                resource: globals.as_entire_binding(),
            }],
        });
        let buffer = device.create_buffer(&BufferDescriptor {
            label: Some("lumen icon vertices"),
            size: INITIAL_ICON_BUFFER,
            usage: BufferUsages::VERTEX | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            pipeline,
            globals_bind_group,
            texture_layout,
            buffer,
        }
    }
}
