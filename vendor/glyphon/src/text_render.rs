use crate::{
    custom_glyph::CustomGlyphCacheKey, ColorMode, ContentType, FontSystem, GlyphDetails,
    GlyphToRender, GpuCacheStatus, PrepareError, RasterizeCustomGlyphRequest,
    RasterizedCustomGlyph, RenderError, State, SwashCache, SwashContent, TextArea, TextAtlas,
    Viewport,
};
use cosmic_text::{Color, SubpixelBin};
use wgpu::{
    Buffer, BufferDescriptor, BufferUsages, DepthStencilState, Device, Extent3d, MultisampleState,
    Origin3d, Queue, RenderPass, RenderPipeline, TexelCopyBufferLayout, TexelCopyTextureInfo,
    TextureAspect, COPY_BUFFER_ALIGNMENT,
};

/// A text renderer that uses cached glyphs to render text into an existing render pass.
pub struct TextRenderer {
    vertex_buffer: Buffer,
    vertex_buffer_size: u64,
    pipeline: RenderPipeline,
    glyph_vertices: Vec<GlyphToRender>,
}

impl TextRenderer {
    /// Creates a new `TextRenderer`.
    pub fn new(
        atlas: &mut TextAtlas,
        device: &Device,
        multisample: MultisampleState,
        depth_stencil: Option<DepthStencilState>,
    ) -> Self {
        let vertex_buffer_size = next_copy_buffer_size(4096);
        let vertex_buffer = device.create_buffer(&BufferDescriptor {
            label: Some("glyphon vertices"),
            size: vertex_buffer_size,
            usage: BufferUsages::VERTEX | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let pipeline = atlas.get_or_create_pipeline(device, multisample, depth_stencil);

        Self {
            vertex_buffer,
            vertex_buffer_size,
            pipeline,
            glyph_vertices: Vec::new(),
        }
    }

    /// Prepares all of the provided text areas for rendering.
    pub fn prepare<'a>(
        &mut self,
        device: &Device,
        queue: &Queue,
        font_system: &mut FontSystem,
        atlas: &mut TextAtlas,
        viewport: &Viewport,
        text_areas: impl IntoIterator<Item = TextArea<'a>>,
        cache: &mut SwashCache,
    ) -> Result<(), PrepareError> {
        self.prepare_with_depth_and_custom(
            device,
            queue,
            font_system,
            atlas,
            viewport,
            text_areas,
            cache,
            zero_depth,
            |_| None,
        )
    }

    /// Prepares all of the provided text areas for rendering.
    pub fn prepare_with_depth<'a>(
        &mut self,
        device: &Device,
        queue: &Queue,
        font_system: &mut FontSystem,
        atlas: &mut TextAtlas,
        viewport: &Viewport,
        text_areas: impl IntoIterator<Item = TextArea<'a>>,
        cache: &mut SwashCache,
        metadata_to_depth: impl FnMut(usize) -> f32,
    ) -> Result<(), PrepareError> {
        self.prepare_with_depth_and_custom(
            device,
            queue,
            font_system,
            atlas,
            viewport,
            text_areas,
            cache,
            metadata_to_depth,
            |_| None,
        )
    }

    /// Prepares all of the provided text areas for rendering.
    pub fn prepare_with_custom<'a>(
        &mut self,
        device: &Device,
        queue: &Queue,
        font_system: &mut FontSystem,
        atlas: &mut TextAtlas,
        viewport: &Viewport,
        text_areas: impl IntoIterator<Item = TextArea<'a>>,
        cache: &mut SwashCache,
        rasterize_custom_glyph: impl FnMut(RasterizeCustomGlyphRequest) -> Option<RasterizedCustomGlyph>,
    ) -> Result<(), PrepareError> {
        self.prepare_with_depth_and_custom(
            device,
            queue,
            font_system,
            atlas,
            viewport,
            text_areas,
            cache,
            zero_depth,
            rasterize_custom_glyph,
        )
    }

    /// Prepares all of the provided text areas for rendering.
    pub fn prepare_with_depth_and_custom<'a>(
        &mut self,
        device: &Device,
        queue: &Queue,
        font_system: &mut FontSystem,
        atlas: &mut TextAtlas,
        viewport: &Viewport,
        text_areas: impl IntoIterator<Item = TextArea<'a>>,
        cache: &mut SwashCache,
        mut metadata_to_depth: impl FnMut(usize) -> f32,
        mut rasterize_custom_glyph: impl FnMut(
            RasterizeCustomGlyphRequest,
        ) -> Option<RasterizedCustomGlyph>,
    ) -> Result<(), PrepareError> {
        self.glyph_vertices.clear();

        let state = State { device, queue };
        let mut system = GlyphSystem {
            atlas,
            cache,
            font_system,
        };
        let resolution = viewport.resolution();

        for text_area in text_areas {
            let x_min = text_area.bounds.left.max(0);
            let y_min = text_area.bounds.top.max(0);

            let bounds = GlyphBounds {
                x: Bounds {
                    min: x_min,
                    max: text_area
                        .bounds
                        .right
                        .min(resolution.width as i32)
                        .max(x_min),
                },
                y: Bounds {
                    min: y_min,
                    max: text_area
                        .bounds
                        .bottom
                        .min(resolution.height as i32)
                        .max(y_min),
                },
            };

            self.prepare_custom(
                &state,
                &mut system,
                &text_area,
                bounds,
                &mut metadata_to_depth,
                &mut rasterize_custom_glyph,
            )?;
            self.prepare_runs(
                &state,
                &mut system,
                &text_area,
                bounds,
                &mut metadata_to_depth,
                &mut rasterize_custom_glyph,
            )?;
        }

        let will_render = !self.glyph_vertices.is_empty();
        if !will_render {
            return Ok(());
        }

        let vertices = self.glyph_vertices.as_slice();
        let vertices_raw: &[u8] = bytemuck::cast_slice(vertices);

        if self.vertex_buffer_size >= vertices_raw.len() as u64 {
            queue.write_buffer(&self.vertex_buffer, 0, vertices_raw);
        } else {
            // Lumen: the old buffer goes only once the new one is filled. On failure nothing
            // is drawn from this renderer until a later `prepare` succeeds.
            let made = create_oversized_buffer(
                device,
                Some("glyphon vertices"),
                vertices_raw,
                BufferUsages::VERTEX | BufferUsages::COPY_DST,
            );
            let (buffer, buffer_size) = match made {
                Ok(made) => made,
                Err(error) => {
                    self.glyph_vertices.clear();
                    return Err(error);
                }
            };

            self.vertex_buffer.destroy();
            self.vertex_buffer = buffer;
            self.vertex_buffer_size = buffer_size;
        }

        Ok(())
    }

    // Lumen: taken out of `prepare_with_depth_and_custom`.
    fn prepare_custom<R>(
        &mut self,
        state: &State,
        system: &mut GlyphSystem,
        text_area: &TextArea<'_>,
        bounds: GlyphBounds,
        mut metadata_to_depth: &mut impl FnMut(usize) -> f32,
        mut rasterize_custom_glyph: &mut R,
    ) -> Result<(), PrepareError>
    where
        R: FnMut(RasterizeCustomGlyphRequest) -> Option<RasterizedCustomGlyph>,
    {
        for glyph in text_area.custom_glyphs.iter() {
            let x = text_area.left + (glyph.left * text_area.scale);
            let y = text_area.top + (glyph.top * text_area.scale);
            let width = (glyph.width * text_area.scale).round() as u16;
            let height = (glyph.height * text_area.scale).round() as u16;

            let (x, y, x_bin, y_bin) = if glyph.snap_to_physical_pixel {
                (
                    x.round() as i32,
                    y.round() as i32,
                    SubpixelBin::Zero,
                    SubpixelBin::Zero,
                )
            } else {
                let (x, x_bin) = SubpixelBin::new(x);
                let (y, y_bin) = SubpixelBin::new(y);
                (x, y, x_bin, y_bin)
            };

            let cache_key = GlyphonCacheKey::Custom(CustomGlyphCacheKey {
                glyph_id: glyph.id,
                width,
                height,
                x_bin,
                y_bin,
            });

            let color = glyph.color.unwrap_or(text_area.default_color);

            if let Some(glyph_to_render) = prepare_glyph(
                state,
                system,
                GlyphMetadata {
                    x,
                    y,
                    line_y: 0.0,
                    scale_factor: text_area.scale,
                    color,
                    metadata: glyph.metadata,
                    cache_key,
                },
                bounds,
                |_system, rasterize_custom_glyph| -> Option<GetGlyphImageResult> {
                    if width == 0 || height == 0 {
                        return None;
                    }

                    let input = RasterizeCustomGlyphRequest {
                        id: glyph.id,
                        width,
                        height,
                        x_bin,
                        y_bin,
                        scale: text_area.scale,
                    };

                    let output = (rasterize_custom_glyph)(input)?;

                    output.validate(&input);

                    Some(GetGlyphImageResult {
                        content_type: output.content_type,
                        top: 0,
                        left: 0,
                        width,
                        height,
                        data: output.data,
                    })
                },
                &mut metadata_to_depth,
                &mut rasterize_custom_glyph,
            )? {
                self.glyph_vertices.push(glyph_to_render);
            }
        }
        Ok(())
    }

    // Lumen: taken out of `prepare_with_depth_and_custom`.
    fn prepare_runs<R>(
        &mut self,
        state: &State,
        system: &mut GlyphSystem,
        text_area: &TextArea<'_>,
        bounds: GlyphBounds,
        mut metadata_to_depth: &mut impl FnMut(usize) -> f32,
        mut rasterize_custom_glyph: &mut R,
    ) -> Result<(), PrepareError>
    where
        R: FnMut(RasterizeCustomGlyphRequest) -> Option<RasterizedCustomGlyph>,
    {
        let is_run_visible = |run: &cosmic_text::LayoutRun| {
            let start_y_physical = (text_area.top + (run.line_top * text_area.scale)) as i32;
            let end_y_physical = start_y_physical + (run.line_height * text_area.scale) as i32;

            start_y_physical <= text_area.bounds.bottom && text_area.bounds.top <= end_y_physical
        };

        let layout_runs = text_area
            .buffer
            .layout_runs()
            .skip_while(|run| !is_run_visible(run))
            .take_while(is_run_visible);

        for run in layout_runs {
            for glyph in run.glyphs.iter() {
                let physical_glyph =
                    glyph.physical((text_area.left, text_area.top), text_area.scale);

                let color = match glyph.color_opt {
                    Some(some) => some,
                    None => text_area.default_color,
                };

                if let Some(glyph_to_render) = prepare_glyph(
                    state,
                    system,
                    GlyphMetadata {
                        x: physical_glyph.x,
                        y: physical_glyph.y,
                        line_y: run.line_y,
                        color,
                        metadata: glyph.metadata,
                        cache_key: GlyphonCacheKey::Text(physical_glyph.cache_key),
                        scale_factor: text_area.scale,
                    },
                    bounds,
                    |system, _rasterize_custom_glyph| -> Option<GetGlyphImageResult> {
                        let image = system
                            .cache
                            .get_image_uncached(system.font_system, physical_glyph.cache_key)?;

                        let content_type = match image.content {
                            SwashContent::Color => ContentType::Color,
                            SwashContent::Mask => ContentType::Mask,
                            SwashContent::SubpixelMask => {
                                // Not implemented yet, but don't panic if this happens.
                                ContentType::Mask
                            }
                        };

                        Some(GetGlyphImageResult {
                            content_type,
                            top: image.placement.top as i16,
                            left: image.placement.left as i16,
                            width: image.placement.width as u16,
                            height: image.placement.height as u16,
                            data: image.data,
                        })
                    },
                    &mut metadata_to_depth,
                    &mut rasterize_custom_glyph,
                )? {
                    self.glyph_vertices.push(glyph_to_render);
                }
            }
        }
        Ok(())
    }

    /// Renders all layouts that were previously provided to `prepare`.
    pub fn render(
        &self,
        atlas: &TextAtlas,
        viewport: &Viewport,
        pass: &mut RenderPass<'_>,
    ) -> Result<(), RenderError> {
        if self.glyph_vertices.is_empty() {
            return Ok(());
        }

        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &atlas.bind_group, &[]);
        pass.set_bind_group(1, &viewport.bind_group, &[]);
        pass.set_vertex_buffer(0, self.vertex_buffer.slice(..));
        pass.draw(0..4, 0..self.glyph_vertices.len() as u32);

        Ok(())
    }
}

#[repr(u16)]
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
enum TextColorConversion {
    None = 0,
    ConvertToLinear = 1,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum GlyphonCacheKey {
    Text(cosmic_text::CacheKey),
    Custom(CustomGlyphCacheKey),
}

fn next_copy_buffer_size(size: u64) -> u64 {
    let align_mask = COPY_BUFFER_ALIGNMENT - 1;
    ((size.next_power_of_two() + align_mask) & !align_mask).max(COPY_BUFFER_ALIGNMENT)
}

/// Lumen: write through a fresh mapping, or say that there is none. Apart from its caller so a
/// test can hand it a failed mapping, which a working device does not produce.
#[doc(hidden)]
pub fn write_mapped<V, E>(mapped: Result<V, E>, write: impl FnOnce(V)) -> Result<(), PrepareError> {
    write(mapped.map_err(|_| PrepareError::BufferMap)?);
    Ok(())
}

fn create_oversized_buffer(
    device: &Device,
    label: Option<&str>,
    contents: &[u8],
    usage: BufferUsages,
) -> Result<(Buffer, u64), PrepareError> {
    let size = next_copy_buffer_size(contents.len() as u64);
    let buffer = device.create_buffer(&BufferDescriptor {
        label,
        size,
        usage,
        mapped_at_creation: true,
    });
    write_mapped(
        buffer.slice(..contents.len() as u64).get_mapped_range_mut(),
        |mut range| range.copy_from_slice(contents),
    )?;
    buffer.unmap();
    Ok((buffer, size))
}

fn zero_depth(_: usize) -> f32 {
    0f32
}

struct GetGlyphImageResult {
    content_type: ContentType,
    top: i16,
    left: i16,
    width: u16,
    height: u16,
    data: Vec<u8>,
}

struct GlyphMetadata {
    x: i32,
    y: i32,
    line_y: f32,
    scale_factor: f32,
    color: Color,
    metadata: usize,
    cache_key: GlyphonCacheKey,
}

#[derive(Clone, Copy)]
struct Bounds {
    min: i32,
    max: i32,
}

#[derive(Clone, Copy)]
struct GlyphBounds {
    x: Bounds,
    y: Bounds,
}

struct GlyphSystem<'a> {
    atlas: &'a mut TextAtlas,
    cache: &'a mut SwashCache,
    font_system: &'a mut FontSystem,
}

fn prepare_glyph<R>(
    state: &State,
    system: &mut GlyphSystem,
    metadata: GlyphMetadata,
    bounds: GlyphBounds,
    get_glyph_image: impl FnOnce(&mut GlyphSystem, &mut R) -> Option<GetGlyphImageResult>,
    mut metadata_to_depth: impl FnMut(usize) -> f32,
    mut rasterize_custom_glyph: R,
) -> Result<Option<GlyphToRender>, PrepareError>
where
    R: FnMut(RasterizeCustomGlyphRequest) -> Option<RasterizedCustomGlyph>,
{
    let mask_generation = system.atlas.mask_atlas.generation;
    let color_generation = system.atlas.color_atlas.generation;

    let details = if let Some(details) = system
        .atlas
        .mask_atlas
        .glyph_cache
        .get_mut(&metadata.cache_key)
    {
        details.last_used = mask_generation;
        details
    } else if let Some(details) = system
        .atlas
        .color_atlas
        .glyph_cache
        .get_mut(&metadata.cache_key)
    {
        details.last_used = color_generation;
        details
    } else {
        let Some(image) = (get_glyph_image)(system, &mut rasterize_custom_glyph) else {
            return Ok(None);
        };

        cache_glyph(state, system, metadata.cache_key, image)?
    };

    let x = metadata.x + details.left as i32;
    let y =
        (metadata.line_y * metadata.scale_factor).round() as i32 + metadata.y - details.top as i32;

    let (atlas_x, atlas_y, content_type) = match details.gpu_cache {
        GpuCacheStatus::InAtlas { x, y, content_type } => (x, y, content_type),
        GpuCacheStatus::SkipRasterization => return Ok(None),
    };

    let size = (details.width as i32, details.height as i32);
    let Some((pos, dim, uv)) = clip((x, y), size, (atlas_x, atlas_y), bounds) else {
        return Ok(None);
    };

    let depth = metadata_to_depth(metadata.metadata);

    Ok(Some(GlyphToRender {
        pos,
        dim,
        uv,
        color: metadata.color.0,
        content_type_with_srgb: [
            content_type as u16,
            match system.atlas.color_mode {
                ColorMode::Accurate => TextColorConversion::ConvertToLinear,
                ColorMode::Web => TextColorConversion::None,
            } as u16,
        ],
        depth,
    }))
}

/// Lumen: taken out of `prepare_glyph`. Puts a freshly rasterized glyph into its atlas.
fn cache_glyph<'s>(
    state: &State,
    system: &'s mut GlyphSystem<'_>,
    cache_key: GlyphonCacheKey,
    image: GetGlyphImageResult,
) -> Result<&'s GlyphDetails, PrepareError> {
    let should_rasterize = image.width > 0 && image.height > 0;

    let (gpu_cache, atlas_id, inner) = if should_rasterize {
        // Find a position in the packer
        let allocation = loop {
            let inner = system.atlas.inner_for_content_mut(image.content_type);
            if let Some(a) = inner.try_allocate(image.width as usize, image.height as usize) {
                break a;
            }
            if !system.atlas.grow(state, image.content_type) {
                return Err(PrepareError::AtlasFull);
            }
        };
        let inner = system.atlas.inner_for_content_mut(image.content_type);
        let atlas_min = allocation.rectangle.min;

        state.queue.write_texture(
            TexelCopyTextureInfo {
                texture: &inner.texture,
                mip_level: 0,
                origin: Origin3d {
                    x: atlas_min.x as u32,
                    y: atlas_min.y as u32,
                    z: 0,
                },
                aspect: TextureAspect::All,
            },
            &image.data,
            TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(image.width as u32 * inner.num_channels() as u32),
                rows_per_image: None,
            },
            Extent3d {
                width: image.width as u32,
                height: image.height as u32,
                depth_or_array_layers: 1,
            },
        );

        (
            GpuCacheStatus::InAtlas {
                x: atlas_min.x as u16,
                y: atlas_min.y as u16,
                content_type: image.content_type,
            },
            Some(allocation.id),
            inner,
        )
    } else {
        let inner = &mut system.atlas.color_atlas;
        (GpuCacheStatus::SkipRasterization, None, inner)
    };

    let generation = inner.generation;
    // Insert the glyph into the cache and return the details reference
    Ok(inner.glyph_cache.get_or_insert(cache_key, || GlyphDetails {
        width: image.width,
        height: image.height,
        gpu_cache,
        atlas_id,
        top: image.top,
        left: image.left,
        last_used: generation,
    }))
}

/// Where a glyph lands and which part of the atlas it shows.
type Placement = ([i32; 2], [u16; 2], [u16; 2]);

/// Lumen: taken out of `prepare_glyph`. The part of the glyph inside `bounds`, if any.
fn clip(
    (mut x, mut y): (i32, i32),
    (mut width, mut height): (i32, i32),
    (mut atlas_x, mut atlas_y): (u16, u16),
    bounds: GlyphBounds,
) -> Option<Placement> {
    // Starts beyond right edge or ends beyond left edge
    let max_x = x + width;
    if x > bounds.x.max || max_x < bounds.x.min {
        return None;
    }

    // Starts beyond bottom edge or ends beyond top edge
    let max_y = y + height;
    if y > bounds.y.max || max_y < bounds.y.min {
        return None;
    }

    // Clip left ege
    if x < bounds.x.min {
        let right_shift = bounds.x.min - x;

        x = bounds.x.min;
        width = max_x - bounds.x.min;
        atlas_x += right_shift as u16;
    }

    // Clip right edge
    if x + width > bounds.x.max {
        width = bounds.x.max - x;
    }

    // Clip top edge
    if y < bounds.y.min {
        let bottom_shift = bounds.y.min - y;

        y = bounds.y.min;
        height = max_y - bounds.y.min;
        atlas_y += bottom_shift as u16;
    }

    // Clip bottom edge
    if y + height > bounds.y.max {
        height = bounds.y.max - y;
    }

    Some(([x, y], [width as u16, height as u16], [atlas_x, atlas_y]))
}
