//! Small constructors that keep wgpu descriptor boilerplate out of the stage builders.

use crate::instances::{ICON_VERTEX_FLOATS, INSTANCE_FLOATS};
use wgpu::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindGroupLayoutDescriptor,
    BindGroupLayoutEntry, BindingResource, BindingType, BlendComponent, BlendFactor,
    BlendOperation, BlendState, BufferBinding, BufferBindingType, ColorTargetState, ColorWrites,
    Device, FragmentState, MultisampleState, PipelineCompilationOptions, PipelineLayout,
    PipelineLayoutDescriptor, PrimitiveState, RenderPipeline, RenderPipelineDescriptor, Sampler,
    SamplerBindingType, ShaderModule, ShaderModuleDescriptor, ShaderSource, ShaderStages,
    TextureFormat, TextureSampleType, TextureView, TextureViewDimension, VertexAttribute,
    VertexBufferLayout, VertexState, VertexStepMode, vertex_attr_array,
};

/// One rect instance: eight `vec4` attributes (see [`INSTANCE_FLOATS`]).
const RECT_ATTRIBUTES: [VertexAttribute; 8] = vertex_attr_array![
    0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x4,
    4 => Float32x4, 5 => Float32x4, 6 => Float32x4, 7 => Float32x4,
];

/// One icon vertex: position, uv, rounded-clip rect, rounded-clip radii.
const ICON_ATTRIBUTES: [VertexAttribute; 4] =
    vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32x4, 3 => Float32x4];

pub(crate) fn shader_module(device: &Device, label: &str, wgsl: &str) -> ShaderModule {
    device.create_shader_module(ShaderModuleDescriptor {
        label: Some(label),
        source: ShaderSource::Wgsl(wgsl.into()),
    })
}

pub(crate) fn uniform_entry(binding: u32, visibility: ShaderStages) -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding,
        visibility,
        ty: BindingType::Buffer {
            ty: BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

/// Filterable 2D float texture read in the fragment stage.
pub(crate) fn texture_entry(binding: u32) -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::FRAGMENT,
        ty: BindingType::Texture {
            sample_type: TextureSampleType::Float { filterable: true },
            view_dimension: TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

pub(crate) fn sampler_entry(binding: u32) -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::FRAGMENT,
        ty: BindingType::Sampler(SamplerBindingType::Filtering),
        count: None,
    }
}

pub(crate) fn bind_group_layout(
    device: &Device,
    label: &str,
    entries: &[BindGroupLayoutEntry],
) -> BindGroupLayout {
    device.create_bind_group_layout(&BindGroupLayoutDescriptor {
        label: Some(label),
        entries,
    })
}

pub(crate) fn pipeline_layout(
    device: &Device,
    label: &str,
    layouts: &[&BindGroupLayout],
) -> PipelineLayout {
    let layouts: Vec<Option<&BindGroupLayout>> = layouts.iter().copied().map(Some).collect();
    device.create_pipeline_layout(&PipelineLayoutDescriptor {
        label: Some(label),
        bind_group_layouts: &layouts,
        immediate_size: 0,
    })
}

/// Everything that differs between the renderer's pipelines; the rest is shared
/// (triangle list, no culling, no depth, no multisampling, one colour target).
pub(crate) struct PipelineSpec<'a> {
    pub(crate) label: &'a str,
    pub(crate) layout: &'a PipelineLayout,
    pub(crate) module: &'a ShaderModule,
    pub(crate) vertex_entry: &'a str,
    pub(crate) fragment_entry: &'a str,
    pub(crate) vertex_buffers: &'a [Option<VertexBufferLayout<'a>>],
    pub(crate) format: TextureFormat,
    pub(crate) blend: BlendState,
}

pub(crate) fn create_pipeline(device: &Device, spec: &PipelineSpec<'_>) -> RenderPipeline {
    device.create_render_pipeline(&RenderPipelineDescriptor {
        label: Some(spec.label),
        layout: Some(spec.layout),
        vertex: VertexState {
            module: spec.module,
            entry_point: Some(spec.vertex_entry),
            compilation_options: PipelineCompilationOptions::default(),
            buffers: spec.vertex_buffers,
        },
        primitive: PrimitiveState {
            cull_mode: None,
            ..PrimitiveState::default()
        },
        depth_stencil: None,
        multisample: MultisampleState::default(),
        fragment: Some(FragmentState {
            module: spec.module,
            entry_point: Some(spec.fragment_entry),
            compilation_options: PipelineCompilationOptions::default(),
            targets: &[Some(ColorTargetState {
                format: spec.format,
                blend: Some(spec.blend),
                write_mask: ColorWrites::ALL,
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

/// The instanced rounded-rect pipeline (`vs_main`/`fs_main`, alpha blending).
pub(crate) fn create_rect_pipeline(
    device: &Device,
    layout: &PipelineLayout,
    module: &ShaderModule,
    format: TextureFormat,
    label: &str,
) -> RenderPipeline {
    create_pipeline(
        device,
        &PipelineSpec {
            label,
            layout,
            module,
            vertex_entry: "vs_main",
            fragment_entry: "fs_main",
            vertex_buffers: &[Some(VertexBufferLayout {
                array_stride: (INSTANCE_FLOATS * 4) as u64,
                step_mode: VertexStepMode::Instance,
                attributes: &RECT_ATTRIBUTES,
            })],
            format,
            blend: BlendState::ALPHA_BLENDING,
        },
    )
}

/// The textured icon quad pipeline (premultiplied-alpha blending).
pub(crate) fn create_icon_pipeline(
    device: &Device,
    layout: &PipelineLayout,
    module: &ShaderModule,
    format: TextureFormat,
) -> RenderPipeline {
    let premultiplied = BlendComponent {
        src_factor: BlendFactor::One,
        dst_factor: BlendFactor::OneMinusSrcAlpha,
        operation: BlendOperation::Add,
    };
    create_pipeline(
        device,
        &PipelineSpec {
            label: "lumen icon pipeline",
            layout,
            module,
            vertex_entry: "vs_main",
            fragment_entry: "fs_main",
            vertex_buffers: &[Some(VertexBufferLayout {
                array_stride: (ICON_VERTEX_FLOATS * 4) as u64,
                step_mode: VertexStepMode::Vertex,
                attributes: &ICON_ATTRIBUTES,
            })],
            format,
            blend: BlendState {
                color: premultiplied,
                alpha: premultiplied,
            },
        },
    )
}

pub(crate) fn create_rect_bind_group(
    device: &Device,
    layout: &BindGroupLayout,
    globals: &wgpu::Buffer,
    texture_view: &TextureView,
    sampler: &Sampler,
    label: &str,
) -> BindGroup {
    device.create_bind_group(&BindGroupDescriptor {
        label: Some(label),
        layout,
        entries: &[
            BindGroupEntry {
                binding: 0,
                resource: BindingResource::Buffer(BufferBinding {
                    buffer: globals,
                    offset: 0,
                    size: None,
                }),
            },
            texture_sampler_entry(1, texture_view),
            BindGroupEntry {
                binding: 2,
                resource: BindingResource::Sampler(sampler),
            },
        ],
    })
}

/// Texture + sampler bind group at bindings 0 and 1 (blur input, icon texture).
pub(crate) fn texture_bind_group(
    device: &Device,
    layout: &BindGroupLayout,
    view: &TextureView,
    sampler: &Sampler,
    label: &str,
) -> BindGroup {
    device.create_bind_group(&BindGroupDescriptor {
        label: Some(label),
        layout,
        entries: &[
            texture_sampler_entry(0, view),
            BindGroupEntry {
                binding: 1,
                resource: BindingResource::Sampler(sampler),
            },
        ],
    })
}

fn texture_sampler_entry(binding: u32, view: &TextureView) -> BindGroupEntry<'_> {
    BindGroupEntry {
        binding,
        resource: BindingResource::TextureView(view),
    }
}
