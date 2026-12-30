use std::sync::atomic::AtomicU32;
use std::sync::mpsc;
use std::sync::{LazyLock, Once};

use crate::error::{RenderError, Result};
use crate::renderer::{Renderer, WindowShape};
use lumen_ui::Scene;
use wgpu::{
    Buffer, BufferDescriptor, BufferUsages, COPY_BYTES_PER_ROW_ALIGNMENT, CommandEncoderDescriptor,
    Device, DeviceDescriptor, Extent3d, Instance, InstanceDescriptor, MapMode, Origin3d, PollType,
    PowerPreference, Queue, RequestAdapterOptions, TexelCopyBufferInfo, TexelCopyBufferLayout,
    TexelCopyTextureInfo, Texture, TextureAspect, TextureDescriptor, TextureDimension,
    TextureFormat, TextureUsages, TextureViewDescriptor,
};

const BYTES_PER_PIXEL: u32 = 4;
pub(crate) const SNAPSHOT_FORMAT: TextureFormat = TextureFormat::Rgba8Unorm;

/// A rendered frame: `width * height` RGBA8 pixels, row by row.
#[derive(Clone, Debug)]
pub struct Snapshot {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// Render `scene` offscreen at `width` x `height` device pixels with a square window
/// (no GPU window needed). See [`render_headless_shaped`] for the failure cases.
pub fn render_headless(scene: &Scene, width: u32, height: u32) -> Result<Snapshot> {
    render_headless_shaped(scene, width, height, None)
}

/// [`render_headless`] with a rounded window shape (test/evidence for the
/// transparent borderless window; the PNG keeps the cut corners' alpha).
///
/// Fails with [`RenderError::InvalidSize`] for a zero side or a side larger
/// than the adapter's `max_texture_dimension_2d` (wgpu would otherwise abort
/// on a validation error).
pub fn render_headless_shaped(
    scene: &Scene,
    width: u32,
    height: u32,
    shape: Option<WindowShape>,
) -> Result<Snapshot> {
    render_headless_with(scene, width, height, shape, false)
}

/// [`render_headless_shaped`] for a translucent window: the frame clears to transparent, so
/// translucent fills keep their alpha, and the pixels come back as straight (not premultiplied)
/// RGBA so the PNG composites correctly over any backdrop.
pub fn render_headless_translucent(
    scene: &Scene,
    width: u32,
    height: u32,
    shape: Option<WindowShape>,
) -> Result<Snapshot> {
    let mut snapshot = render_headless_with(scene, width, height, shape, true)?;
    unpremultiply(&mut snapshot.pixels);
    Ok(snapshot)
}

/// Premultiplied RGBA8 to straight RGBA8, in place.
fn unpremultiply(pixels: &mut [u8]) {
    let (pixels, _) = pixels.as_chunks_mut::<{ BYTES_PER_PIXEL as usize }>();
    for pixel in pixels {
        let alpha = u32::from(pixel[3]);
        if alpha == 0 || alpha == 255 {
            continue;
        }
        for channel in &mut pixel[..3] {
            *channel = ((u32::from(*channel) * 255 + alpha / 2) / alpha).min(255) as u8;
        }
    }
}

fn render_headless_with(
    scene: &Scene,
    width: u32,
    height: u32,
    shape: Option<WindowShape>,
    translucent: bool,
) -> Result<Snapshot> {
    if width == 0 || height == 0 {
        // Reject before touching the GPU; 8192 is wgpu's default per-side limit.
        return Err(RenderError::InvalidSize {
            width,
            height,
            max: wgpu::Limits::default().max_texture_dimension_2d,
        });
    }
    let (device, queue) = shared_device()?;
    let max = device.limits().max_texture_dimension_2d;
    if width > max || height > max {
        return Err(RenderError::InvalidSize { width, height, max });
    }

    let mut renderer = Renderer::new(&device, &queue, SNAPSHOT_FORMAT)?;
    renderer.set_window_shape(shape);
    renderer.set_translucent(translucent);
    capture(&mut renderer, &device, &queue, scene, width, height)
}

/// Draw `scene` with `renderer` (built for [`SNAPSHOT_FORMAT`]) into a new offscreen texture
/// and read it back.
pub(crate) fn capture(
    renderer: &mut Renderer,
    device: &Device,
    queue: &Queue,
    scene: &Scene,
    width: u32,
    height: u32,
) -> Result<Snapshot> {
    let texture = device.create_texture(&TextureDescriptor {
        label: Some("lumen snapshot"),
        size: Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format: SNAPSHOT_FORMAT,
        usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let view = texture.create_view(&TextureViewDescriptor::default());
    renderer.render_scene(device, queue, scene, &view, width, height)?;
    read_back(device, queue, &texture, width, height)
}

/// One headless device per process (cloned cheaply): snapshots in a process reuse
/// the adapter and device instead of paying their setup (about 25 ms release) on
/// every call. Falls back to a fresh device when the first open failed.
pub(crate) fn shared_device() -> Result<(Device, Queue)> {
    static SHARED: LazyLock<Option<(Device, Queue)>> = LazyLock::new(|| open_device().ok());
    if let Some((device, queue)) = SHARED.as_ref() {
        return Ok((device.clone(), queue.clone()));
    }
    open_device()
}

/// Start opening the shared headless device on a background thread, so its
/// adapter/device setup overlaps the app's font scan and state setup in
/// `--snap` runs. Repeat calls do not spawn more threads.
pub fn prewarm_headless_device() {
    static PREWARM: Once = Once::new();
    PREWARM.call_once(|| {
        PREWARM_SPAWNS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let _ = std::thread::Builder::new()
            .name("lumen-gpu".into())
            .spawn(|| {
                let _ = shared_device();
            });
    });
}

static PREWARM_SPAWNS: AtomicU32 = AtomicU32::new(0);

/// First high-performance adapter and a default device on it.
fn open_device() -> Result<(Device, Queue)> {
    let instance = Instance::new(InstanceDescriptor::new_without_display_handle());
    let adapter = pollster::block_on(instance.request_adapter(&RequestAdapterOptions {
        power_preference: PowerPreference::HighPerformance,
        ..RequestAdapterOptions::default()
    }))?;
    Ok(pollster::block_on(
        adapter.request_device(&DeviceDescriptor::default()),
    )?)
}

/// Bytes per row of the readback buffer: `COPY_BYTES_PER_ROW_ALIGNMENT`-aligned.
pub(crate) fn padded_row_bytes(width: u32) -> Option<u32> {
    width
        .checked_mul(BYTES_PER_PIXEL)?
        .checked_next_multiple_of(COPY_BYTES_PER_ROW_ALIGNMENT)
}

/// Copy `texture` into a mappable buffer and strip the row padding.
fn read_back(
    device: &Device,
    queue: &Queue,
    texture: &Texture,
    width: u32,
    height: u32,
) -> Result<Snapshot> {
    let overflow = || RenderError::InvalidSize {
        width,
        height,
        max: device.limits().max_texture_dimension_2d,
    };
    let padded = padded_row_bytes(width).ok_or_else(overflow)?;
    let buffer_size = u64::from(padded) * u64::from(height);
    let output: Buffer = device.create_buffer(&BufferDescriptor {
        label: Some("lumen snapshot readback"),
        size: buffer_size,
        usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });

    let mut encoder = device.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("lumen snapshot copy"),
    });
    encoder.copy_texture_to_buffer(
        TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: Origin3d::ZERO,
            aspect: TextureAspect::All,
        },
        TexelCopyBufferInfo {
            buffer: &output,
            layout: TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded),
                rows_per_image: Some(height),
            },
        },
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    queue.submit(Some(encoder.finish()));

    let (sender, receiver) = mpsc::channel();
    output.slice(..).map_async(MapMode::Read, move |result| {
        // The receiver outlives the poll below; a send can only fail after it dropped.
        let _ = sender.send(result);
    });
    device.poll(PollType::wait_indefinitely())?;
    if let Ok(result) = receiver.recv() {
        result?;
    }

    let mapped = output.slice(..).get_mapped_range()?;
    let row_bytes = width as usize * BYTES_PER_PIXEL as usize;
    let padded_bytes = padded as usize;
    let expected = padded_bytes
        .checked_mul(height as usize)
        .ok_or_else(overflow)?;
    if mapped.len() < expected {
        return Err(RenderError::ShortReadback {
            got: mapped.len(),
            expected,
        });
    }
    let mut pixels = Vec::with_capacity(row_bytes * height as usize);
    for row in mapped.chunks_exact(padded_bytes).take(height as usize) {
        pixels.extend_from_slice(&row[..row_bytes]);
    }
    drop(mapped);
    output.unmap();

    Ok(Snapshot {
        width,
        height,
        pixels,
    })
}

/// Encode `snapshot` as an 8-bit RGBA PNG file at `path`.
pub fn write_png(path: impl AsRef<std::path::Path>, snapshot: &Snapshot) -> Result<()> {
    let file = std::fs::File::create(path)?;
    let writer = std::io::BufWriter::new(file);
    let mut encoder = png::Encoder::new(writer, snapshot.width, snapshot.height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut png_writer = encoder.write_header()?;
    png_writer.write_image_data(&snapshot.pixels)?;
    Ok(())
}
