use crate::instances::{ICON_VERTEX_FLOATS, round_clip_params, upload_instances};
use crate::pipeline::texture_bind_group;
use crate::renderer::Renderer;
use lumen_ui::{Color, Rect, Scene};
use std::borrow::Cow;
use std::hash::{Hash, Hasher};
use wgpu::{
    BindGroup, Device, Extent3d, Origin3d, Queue, TexelCopyBufferLayout, TexelCopyTextureInfo,
    TextureAspect, TextureDescriptor, TextureDimension, TextureFormat, TextureUsages,
    TextureViewDescriptor,
};

/// Icon textures are rasterised at the icon's pixel size, at most this per side.
pub(crate) const MAX_ICON_SIDE: u32 = 256;
/// Above this many cached textures, those not used by the current frame are dropped.
pub(crate) const ICON_CACHE_LIMIT: usize = 512;
/// Lower size bound (px) of an icon quad; below it the icon is degenerate.
const MIN_ICON_SIDE_PX: f32 = 0.5;
/// Most invalid icon sources remembered; past it the set restarts (a bad icon
/// is then parsed once more, never unboundedly).
const BAD_ICON_LIMIT: usize = 256;

/// Where an icon quad lands after clipping, and which part of the texture it shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct IconQuad {
    pub(crate) rect: Rect,
    /// `[u0, v0, u1, v1]`.
    pub(crate) uv: [f32; 4],
}

/// Clip an icon rect to `clip`; `None` when the icon is degenerate, not finite,
/// smaller than half a pixel, or fully clipped away.
pub(crate) fn clip_icon_quad(rect: Rect, clip: Option<Rect>) -> Option<IconQuad> {
    if ![rect.x, rect.y, rect.w, rect.h]
        .iter()
        .all(|v| v.is_finite())
        || rect.w <= MIN_ICON_SIDE_PX
        || rect.h <= MIN_ICON_SIDE_PX
    {
        return None;
    }
    let Some(clip) = clip else {
        return Some(IconQuad {
            rect,
            uv: [0.0, 0.0, 1.0, 1.0],
        });
    };
    if ![clip.x, clip.y, clip.w, clip.h]
        .iter()
        .all(|v| v.is_finite())
    {
        return None;
    }
    let left = rect.x.max(clip.x);
    let top = rect.y.max(clip.y);
    let right = (rect.x + rect.w).min(clip.x + clip.w);
    let bottom = (rect.y + rect.h).min(clip.y + clip.h);
    if right <= left || bottom <= top {
        return None;
    }
    Some(IconQuad {
        rect: Rect::new(left, top, right - left, bottom - top),
        uv: [
            (left - rect.x) / rect.w,
            (top - rect.y) / rect.h,
            (right - rect.x) / rect.w,
            (bottom - rect.y) / rect.h,
        ],
    })
}

/// Corners of `rect` (two triangles: tl, tr, bl, bl, tr, br) with their uv, turned `rotation`
/// radians clockwise about the centre of `rect` (y grows downwards, so clockwise is positive).
pub(crate) fn rotated_corners(
    rect: Rect,
    uv: [f32; 4],
    rotation: f32,
) -> [(f32, f32, f32, f32); 6] {
    let Rect { x, y, w, h } = rect;
    let [u0, v0, u1, v1] = uv;
    let corners = [
        (x, y, u0, v0),
        (x + w, y, u1, v0),
        (x, y + h, u0, v1),
        (x, y + h, u0, v1),
        (x + w, y, u1, v0),
        (x + w, y + h, u1, v1),
    ];
    if rotation == 0.0 || !rotation.is_finite() {
        return corners;
    }
    let (sin, cos) = rotation.sin_cos();
    let (cx, cy) = (x + w * 0.5, y + h * 0.5);
    corners.map(|(px, py, u, v)| {
        let (dx, dy) = (px - cx, py - cy);
        (cx + dx * cos - dy * sin, cy + dx * sin + dy * cos, u, v)
    })
}

/// A turned icon's quad: the whole rect (its corners leave the box, so no uv crop), clipped
/// instead by the rounded-clip outline, which here is the scissor rect (or the rounded clip the
/// icon already has). `None` when degenerate or fully clipped away.
pub(crate) fn turned_icon_quad(
    rect: Rect,
    rotation: f32,
    clip: Option<Rect>,
    clip_round: Option<lumen_ui::RoundedClip>,
) -> (Option<IconQuad>, Option<lumen_ui::RoundedClip>) {
    let Some(quad) = clip_icon_quad(rect, None) else {
        return (None, None);
    };
    if !rotation.is_finite() {
        return (None, None);
    }
    let Some(clip) = clip else {
        return (Some(quad), clip_round);
    };
    // The turned square lies within the circle that circumscribes the rect.
    let reach = (rect.w.hypot(rect.h)) * 0.5;
    let (cx, cy) = (rect.x + rect.w * 0.5, rect.y + rect.h * 0.5);
    let bounds = Rect::new(cx - reach, cy - reach, reach * 2.0, reach * 2.0);
    if clip_icon_quad(bounds, Some(clip)).is_none() {
        return (None, None);
    }
    let inside = clip.x <= bounds.x
        && clip.y <= bounds.y
        && clip.x + clip.w >= bounds.x + bounds.w
        && clip.y + clip.h >= bounds.y + bounds.h;
    if inside || clip_round.is_some() {
        return (Some(quad), clip_round);
    }
    // A hair of radius turns the SDF clip on without rounding the corners visibly.
    let rect_clip = lumen_ui::RoundedClip {
        rect: clip,
        radii: [CLIP_EDGE_RADIUS; 4],
    };
    (Some(quad), Some(rect_clip))
}

/// Radius (px) of the rounded-clip outline standing in for a rect scissor.
const CLIP_EDGE_RADIUS: f32 = 0.001;

/// What an icon-pipeline texture shows: a tinted SVG or a decoded image.
#[derive(Clone, Copy)]
pub(crate) enum TextureSource {
    /// An SVG document, identified by its address: hashing and comparing the text would read
    /// the whole document for every icon on every frame. Equal documents at two addresses only
    /// cost a second texture.
    Svg(&'static str),
    /// Content id of a [`lumen_ui::Image`].
    Image(u64),
}

impl PartialEq for TextureSource {
    fn eq(&self, other: &Self) -> bool {
        match (*self, *other) {
            (Self::Svg(a), Self::Svg(b)) => std::ptr::eq(a, b),
            (Self::Image(a), Self::Image(b)) => a == b,
            _ => false,
        }
    }
}

impl Eq for TextureSource {}

impl Hash for TextureSource {
    fn hash<H: Hasher>(&self, state: &mut H) {
        match *self {
            Self::Svg(source) => (false, source.as_ptr().addr(), source.len()).hash(state),
            Self::Image(id) => (true, id).hash(state),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct IconKey {
    pub(super) source: TextureSource,
    pub(super) r: u8,
    pub(super) g: u8,
    pub(super) b: u8,
    pub(super) a: u8,
    pub(super) width: u32,
    pub(super) height: u32,
    /// A spinner turns about the middle of its viewBox, so its ink is not moved.
    pub(super) spins: bool,
}

pub(crate) struct IconTexture {
    pub(super) _texture: wgpu::Texture,
    pub(super) bind_group: BindGroup,
    pub(super) generation: u64,
    /// GPU memory of the texture, for the byte budget.
    pub(super) bytes: u64,
    /// Dropped with the first frame that does not show it, see [`lumen_ui::Image::shared`].
    pub(super) passing: bool,
}

/// Texture memory the icon/image cache may hold before textures the current
/// frame does not use are dropped.
pub(crate) const TEXTURE_BYTE_BUDGET: u64 = 192 * 1024 * 1024;

/// The pixels of `image` as a texture has them, copied only when they have to be changed.
fn premultiplied(image: &lumen_ui::Image) -> Cow<'_, [u8]> {
    if image.is_passing() {
        return Cow::Borrowed(image.rgba());
    }
    let mut data = image.rgba().to_vec();
    for pixel in data.as_chunks_mut::<4>().0 {
        let alpha = u32::from(pixel[3]);
        for channel in &mut pixel[..3] {
            *channel = ((u32::from(*channel) * alpha + 127) / 255) as u8;
        }
    }
    Cow::Owned(data)
}

/// Counters of the texture cache (see [`Renderer::stats`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TextureStats {
    /// Textures alive (icons at their size and colour, decoded images).
    pub textures: usize,
    /// Their GPU memory.
    pub bytes: u64,
    /// Textures created since the renderer started.
    pub uploads: u64,
    /// Textures dropped: of a document that left the screen, or because the cache was over its
    /// count or byte budget.
    pub evictions: u64,
}

impl Renderer {
    pub(super) fn ensure_icon(
        &mut self,
        device: &Device,
        queue: &Queue,
        key: IconKey,
        generation: u64,
    ) -> bool {
        if let Some(texture) = self.icon_cache.get_mut(&key) {
            texture.generation = generation;
            return true;
        }
        let TextureSource::Svg(source) = key.source else {
            return false;
        };
        if self.bad_icons.contains(source) {
            return false;
        }
        let color = Color::rgba(key.r, key.g, key.b, key.a);
        // The ink is measured once per document, whatever sizes and colours it is painted in.
        let ink = *self
            .icon_inks
            .entry((source.as_ptr().addr(), source.len()))
            .or_insert_with(|| crate::svg_icon::icon_ink(source));
        let placement = ink
            .filter(|_| !key.spins)
            .map_or(crate::svg_icon::Placement::AUTHORED, |ink| {
                ink.placement(key.width as f32, key.height as f32)
            });
        let Some(data) =
            crate::svg_icon::rasterize_icon(source, key.width, key.height, color, placement)
        else {
            // Rasterising fails on the document (the clamped sizes are always valid), so
            // every size and colour of this source fails the same way.
            if self.bad_icons.len() >= BAD_ICON_LIMIT {
                self.bad_icons.clear();
            }
            self.bad_icons.insert(source);
            return false;
        };
        self.upload_texture(device, queue, key, &data, generation);
        true
    }

    /// Upload premultiplied RGBA8 `data` as the texture for `key`.
    fn upload_texture(
        &mut self,
        device: &Device,
        queue: &Queue,
        key: IconKey,
        data: &[u8],
        generation: u64,
    ) {
        let size = Extent3d {
            width: key.width,
            height: key.height,
            depth_or_array_layers: 1,
        };
        let texture = device.create_texture(&TextureDescriptor {
            label: Some("lumen icon texture"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba8Unorm,
            usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        queue.write_texture(
            TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: Origin3d::ZERO,
                aspect: TextureAspect::All,
            },
            data,
            TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(key.width * 4),
                rows_per_image: Some(key.height),
            },
            size,
        );
        let view = texture.create_view(&TextureViewDescriptor::default());
        let bind_group = texture_bind_group(
            device,
            &self.icon_texture_layout,
            &view,
            &self.sampler,
            "lumen icon bind group",
        );
        self.texture_uploads += 1;
        self.icon_cache.insert(
            key,
            IconTexture {
                _texture: texture,
                bind_group,
                generation,
                passing: false,
                bytes: u64::from(key.width) * u64::from(key.height) * 4,
            },
        );
    }

    /// The texture of a decoded image, uploaded (premultiplied) on first use.
    fn ensure_image(
        &mut self,
        device: &Device,
        queue: &Queue,
        image: &lumen_ui::Image,
        generation: u64,
    ) -> IconKey {
        let key = IconKey {
            source: TextureSource::Image(image.id()),
            r: 0,
            g: 0,
            b: 0,
            a: 0,
            width: image.width(),
            height: image.height(),
            spins: false,
        };
        if let Some(texture) = self.icon_cache.get_mut(&key) {
            texture.generation = generation;
            return key;
        }
        let data = premultiplied(image);
        self.upload_texture(device, queue, key, &data, generation);
        if image.is_passing()
            && let Some(texture) = self.icon_cache.get_mut(&key)
        {
            texture.passing = true;
        }
        key
    }

    /// Cache counters: textures alive, their memory, uploads and evictions.
    #[must_use]
    pub fn stats(&self) -> TextureStats {
        TextureStats {
            textures: self.icon_cache.len(),
            bytes: self.icon_cache.values().map(|texture| texture.bytes).sum(),
            uploads: self.texture_uploads,
            evictions: self.texture_evictions,
        }
    }

    fn evict_unused_textures(&mut self, generation: u64) {
        let before = self.icon_cache.len();
        self.icon_cache
            .retain(|_, texture| !texture.passing || texture.generation == generation);
        self.texture_evictions += (before - self.icon_cache.len()) as u64;
        let over_count = self.icon_cache.len() > ICON_CACHE_LIMIT;
        let bytes: u64 = self.icon_cache.values().map(|texture| texture.bytes).sum();
        if !over_count && bytes <= TEXTURE_BYTE_BUDGET {
            return;
        }
        let before = self.icon_cache.len();
        self.icon_cache
            .retain(|_, texture| texture.generation == generation);
        self.texture_evictions += (before - self.icon_cache.len()) as u64;
    }

    /// Append the two triangles of `quad` drawn with the texture `key`, turned `rotation`
    /// radians clockwise about the centre of the quad's rect.
    fn push_quad(
        &mut self,
        layer: u8,
        key: IconKey,
        quad: IconQuad,
        clip_round: Option<lumen_ui::RoundedClip>,
        rotation: f32,
    ) {
        let start = (self.icon_vertices.len() / ICON_VERTEX_FLOATS) as u32;
        let (round_rect, round_radii) = round_clip_params(clip_round);
        let corners = rotated_corners(quad.rect, quad.uv, rotation);
        for (px, py, u, v) in corners {
            self.icon_vertices.extend_from_slice(&[px, py, u, v]);
            self.icon_vertices.extend_from_slice(&round_rect);
            self.icon_vertices.extend_from_slice(&round_radii);
        }
        let end = (self.icon_vertices.len() / ICON_VERTEX_FLOATS) as u32;
        self.icon_draws.push((layer, key, start, end));
    }

    /// Rasterise (or reuse) icon textures and build the per-layer quad list.
    pub(super) fn prepare_icons(&mut self, device: &Device, queue: &Queue, scene: &Scene) {
        self.icon_generation = self.icon_generation.wrapping_add(1);
        let icon_generation = self.icon_generation;
        self.icon_vertices.clear();
        self.icon_draws.clear();
        for index in 0..self.frame_layers.len() {
            let layer = self.frame_layers[index].layer;
            for (index, icon) in scene.icons.iter().enumerate() {
                if icon.layer != layer {
                    continue;
                }
                let (quad, icon_clip_round) = if icon.rotation == 0.0 {
                    (clip_icon_quad(icon.rect, icon.clip), icon.clip_round)
                } else {
                    turned_icon_quad(icon.rect, icon.rotation, icon.clip, icon.clip_round)
                };
                let Some(quad) = quad else {
                    continue;
                };
                let key = IconKey {
                    source: TextureSource::Svg(icon.source),
                    r: icon.color.r,
                    g: icon.color.g,
                    b: icon.color.b,
                    a: icon.color.a,
                    width: (icon.rect.w.ceil() as u32).clamp(1, MAX_ICON_SIDE),
                    height: (icon.rect.h.ceil() as u32).clamp(1, MAX_ICON_SIDE),
                    spins: scene
                        .spinners
                        .iter()
                        .any(|&(turning, _)| turning as usize == index),
                };
                if !self.ensure_icon(device, queue, key, icon_generation) {
                    continue;
                }
                self.push_quad(layer, key, quad, icon_clip_round, icon.rotation);
            }
            for image in &scene.images {
                if image.layer != layer {
                    continue;
                }
                let Some(quad) = clip_icon_quad(image.rect, image.clip) else {
                    continue;
                };
                let key = self.ensure_image(device, queue, &image.image, icon_generation);
                self.push_quad(layer, key, quad, image.clip_round, 0.0);
            }
        }
        // Prune only textures that were not touched this frame instead of
        // clearing the whole cache and rebuilding every one.
        self.evict_unused_textures(icon_generation);
        upload_instances(
            device,
            queue,
            &mut self.icon_buffer,
            &mut self.icon_capacity,
            &self.icon_vertices,
            "lumen icon vertices",
        );
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    /// A page can have 64 MB.
    #[test]
    fn the_pixels_of_a_document_are_handed_over_without_a_copy() {
        let pixels = Arc::new([0x80, 0, 0, 0x80].repeat(4));
        let image = lumen_ui::Image::shared(2, 2, Arc::<Vec<u8>>::clone(&pixels));
        let image = image.expect("image");
        assert!(std::ptr::eq(
            &*super::premultiplied(&image),
            pixels.as_slice()
        ));
    }
}
