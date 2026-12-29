//! CPU time of one `render_scene`: a frame that repaints unchanged text (a spinner, a pulse,
//! the caret) and a frame whose text moved (scrolling). The wait for the GPU is not counted, so
//! this does not use the shared loop of the other crates. Without a GPU adapter it prints nothing.

use std::time::{Duration, Instant};

use lumen_render::Renderer;
use lumen_ui::{Color, El, Scene, Size, build_scene, col, row, text};

const WIDTH: u32 = 1512;
const HEIGHT: u32 = 948;
const ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z"/><path d="M14 2v4a2 2 0 0 0 2 2h4"/><path d="M10 9H8"/><path d="M16 13H8"/><path d="M16 17H8"/></svg>"#;

/// 400 short mono texts, each with an icon, pushed `offset` px down.
fn scene(offset: f32) -> Scene {
    let rows = col().children((0..50).map(|i| {
        row().gap(8.0).children((0..8).map(move |j| {
            row()
                .gap(4.0)
                .child(El::icon(ICON, 14.0, Color::rgb(200, 200, 200)))
                .child(text(format!("let v{i}_{j} = call(\"{j}\");")))
        }))
    }));
    let spacer = col().size(Size::Fixed(1.0), Size::Fixed(offset));
    let root = col().child(spacer).child(rows);
    build_scene(&root, WIDTH as f32, HEIGHT as f32)
}

fn main() {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let Ok(adapter) =
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
    else {
        return;
    };
    let Ok((device, queue)) =
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
    else {
        return;
    };
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let Ok(mut renderer) = Renderer::new(&device, &queue, format) else {
        return;
    };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d {
            width: WIDTH,
            height: HEIGHT,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());

    let mut args = std::env::args().skip(1).filter(|arg| !arg.starts_with('-'));
    let filter = args.next().unwrap_or_default();
    let (still, moved) = (scene(0.0), scene(1.0));
    for (name, frames) in [
        ("render/unchanged_frame_400_texts", [&still, &still]),
        ("render/moved_frame_400_texts", [&still, &moved]),
    ] {
        if !name.contains(&filter) {
            continue;
        }
        let mut samples = Vec::new();
        let began = Instant::now();
        while samples.len() < 20 || began.elapsed() < Duration::from_secs(2) {
            for scene in frames {
                let start = Instant::now();
                if renderer
                    .render_scene(&device, &queue, scene, &view, WIDTH, HEIGHT)
                    .is_err()
                {
                    return;
                }
                samples.push(start.elapsed().as_secs_f64() * 1e6);
                if device.poll(wgpu::PollType::wait_indefinitely()).is_err() {
                    return;
                }
            }
        }
        samples.sort_by(f64::total_cmp);
        let at = |index: usize| samples.get(index).copied().unwrap_or(0.0);
        println!(
            "{name:<44} median {:>10.2} us  p95 {:>10.2} us  min {:>10.2} us  ({})",
            at(samples.len() / 2),
            at(samples.len() * 95 / 100),
            at(0),
            samples.len(),
        );
    }
}
