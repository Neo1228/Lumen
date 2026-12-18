//! Allocation and timing probe for the framework hot paths (see `scripts/alloc_probe.sh`).
//!
//! A counting global allocator needs `unsafe`, so this lives outside the
//! `forbid(unsafe_code)` workspace. It prints one line per scenario:
//! `name: <time>/iter, <allocs>/iter, <bytes>/iter`.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use lumen_render::{Renderer, measure_text};
use lumen_ui::{Color, Cx, El, Env, Runtime, Scene, col, row};

struct Counting;

static ALLOCS: AtomicU64 = AtomicU64::new(0);
static BYTES: AtomicU64 = AtomicU64::new(0);

// SAFETY: forwards every call unchanged to the system allocator.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCS.fetch_add(1, Ordering::Relaxed);
        BYTES.fetch_add(layout.size() as u64, Ordering::Relaxed);
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        ALLOCS.fetch_add(1, Ordering::Relaxed);
        BYTES.fetch_add(new_size as u64, Ordering::Relaxed);
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

fn measure(name: &str, iters: u32, mut body: impl FnMut(u32)) {
    body(0); // warm
    let a0 = ALLOCS.load(Ordering::Relaxed);
    let b0 = BYTES.load(Ordering::Relaxed);
    let t = Instant::now();
    for i in 1..=iters {
        body(i);
    }
    let dt = t.elapsed() / iters;
    let allocs = (ALLOCS.load(Ordering::Relaxed) - a0) / u64::from(iters);
    let bytes = (BYTES.load(Ordering::Relaxed) - b0) / u64::from(iters);
    println!("{name}: {dt:?}/iter, {allocs} allocs/iter, {bytes} B/iter");
}

const ROWS: usize = 5_000;

fn rows_view(_: &(), _: &mut Cx<()>) -> El {
    let mut list = col();
    for i in 0..ROWS {
        list = list.child(
            row()
                .key(format!("row.{i}"))
                .role("button")
                .label(format!("Row number {i}"))
                .size_px(380.0, 20.0)
                .on_press::<()>(|_| {})
                .child(El::text(
                    format!("Row number {i}"),
                    13.0,
                    Color::rgba(200, 200, 200, 255),
                )),
        );
    }
    list
}

fn ui_scenarios() {
    let mut rt = Runtime::new((), rows_view, (400.0, 600.0), Env::default());
    rt.frame(0.016);
    measure(
        "ui: hover change -> scene rebuild (5k keyed rows)",
        40,
        |i| {
            rt.pointer_move(10.0, (i % 2) as f32 * 40.0 + 5.0);
        },
    );
    measure(
        "ui: resize + frame (Runtime scene rebuild, 5k rows)",
        20,
        |i| {
            rt.resize(400.0 + (i % 2) as f32, 600.0);
            rt.frame(0.016);
        },
    );
    measure(
        "ui: mark_dirty + frame (view + layout, 5k rows)",
        10,
        |_| {
            rt.mark_dirty();
            rt.frame(0.016);
        },
    );
    measure(
        "ui: view function alone (build + drop El tree, 5k rows)",
        10,
        |_| {
            std::hint::black_box(rows_view(&(), &mut Cx::new(lumen_ui::tok::theme(true))));
        },
    );
    let tree = rows_view(&(), &mut Cx::new(lumen_ui::tok::theme(true)));
    measure(
        "ui: build_scene of a built tree (layout + hits, 5k rows)",
        10,
        |_| {
            std::hint::black_box(lumen_ui::build_scene(&tree, 400.0, 600.0));
        },
    );
    let mut out = Scene::default();
    measure("ui: scaled_into 2x (5k rows)", 40, |_| {
        rt.scene().scaled_into(2.0, &mut out)
    });
    measure("ui: scaled_for_render_into 2x (5k rows)", 40, |_| {
        rt.scene().scaled_for_render_into(2.0, &mut out)
    });
    let long = "A fairly long transcript line that has to be shortened to fit a narrow column of the sidebar".repeat(2);
    measure("ui: ellipsize_to_width (long line -> 120 px)", 500, |_| {
        std::hint::black_box(lumen_render::ellipsize_to_width(
            &long, 13.0, false, false, 120.0,
        ));
    });
    measure("ui: measure_text hit (cached)", 2000, |_| {
        measure_text("Row number 42", 13.0, false, false);
    });
}

const BAD_ICON: &str = "<svg this is not xml";
const GOOD_ICON: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 24 24\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"2\"><circle cx=\"12\" cy=\"12\" r=\"9\"/></svg>";

fn view_with_icons(_: &(), _: &mut Cx<()>) -> El {
    let mut list = col();
    for i in 0..300 {
        let source = if i % 10 == 0 { BAD_ICON } else { GOOD_ICON };
        list = list.child(
            row()
                .size_px(380.0, 20.0)
                .child(El::icon(source, 16.0, Color::rgba(200, 200, 200, 255)))
                .child(El::text(
                    format!("Line {i} of the transcript"),
                    13.0,
                    Color::rgba(220, 220, 220, 255),
                ))
                .fill(Color::rgba(30, 30, 30, 255)),
        );
    }
    list
}

const ROWS_20K: usize = 20_000;

fn rows_view_20k(_: &(), _: &mut Cx<()>) -> El {
    let mut list = col();
    for i in 0..ROWS_20K {
        list = list.child(
            row()
                .key(format!("row.{i}"))
                .role("button")
                .label(format!("Row number {i}"))
                .size_px(380.0, 20.0)
                .on_press::<()>(|_| {})
                .child(El::text(
                    format!("Row number {i}"),
                    13.0,
                    Color::rgba(200, 200, 200, 255),
                )),
        );
    }
    list
}

/// 20k-node scene (the task's node-count probe): per-frame allocations of a
/// dirty frame (view + layout + scene rebuild), a resize rebuild, and the two
/// scene projections.
fn scene_20k_scenarios() {
    let tree = rows_view_20k(&(), &mut Cx::new(lumen_ui::tok::theme(true)));
    let mut rt = Runtime::new((), rows_view_20k, (400.0, 600.0), Env::default());
    rt.frame(0.016);
    measure(
        "ui20k: mark_dirty + frame (view + layout, 20k rows)",
        5,
        |_| {
            rt.mark_dirty();
            rt.frame(0.016);
        },
    );
    measure("ui20k: resize + frame (scene rebuild, 20k rows)", 10, |i| {
        rt.resize(400.0 + (i % 2) as f32, 600.0);
        rt.frame(0.016);
    });
    let mut out = Scene::default();
    measure("ui20k: scaled_into 2x with hits", 10, |_| {
        rt.scene().scaled_into(2.0, &mut out);
    });
    measure("ui20k: scaled_for_render_into 2x", 10, |_| {
        rt.scene().scaled_for_render_into(2.0, &mut out);
    });
    measure(
        "ui20k: view function alone (build + drop El tree)",
        5,
        |_| {
            std::hint::black_box(rows_view_20k(
                &(),
                &mut Cx::new(lumen_ui::tok::theme(true)),
            ));
        },
    );
    measure("ui20k: build_scene of a built tree", 3, |_| {
        std::hint::black_box(lumen_ui::build_scene(&tree, 400.0, 600.0));
    });
}

fn rounded_view(_: &(), _: &mut Cx<()>) -> El {
    let mut list = col();
    for i in 0..200 {
        list = list.child(
            row()
                .key(format!("clip.{i}"))
                .size_px(380.0, 20.0)
                .radius(6.0)
                .clip_rounded()
                .child(El::text(
                    format!("Clipped rounded line {i}"),
                    13.0,
                    Color::rgba(220, 220, 220, 255),
                )),
        );
    }
    list
}

fn render_scenarios() {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter =
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
            .expect("adapter");
    let (device, queue) =
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
            .expect("device");
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d {
            width: 800,
            height: 1200,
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
    let mut renderer = Renderer::new(&device, &queue, format).expect("renderer");
    let mut rt = Runtime::new((), view_with_icons, (400.0, 600.0), Env::default());
    rt.frame(0.016);
    let scene = rt.scene().scaled_for_render(2.0);
    println!(
        "render scene: {} texts, {} icons",
        scene.texts.len(),
        scene.icons.len()
    );
    let mut only = |name: &str, scene: &Scene| {
        measure(name, 30, |_| {
            renderer
                .render_scene(&device, &queue, scene, &view, 800, 1200)
                .expect("frame");
            device
                .poll(wgpu::PollType::wait_indefinitely())
                .expect("poll");
        });
    };
    let mut rects_only = Scene::default();
    rects_only.rects = scene.rects.clone();
    only("render: steady frame, rects only", &rects_only);
    let mut texts_only = Scene::default();
    texts_only.texts = scene.texts.clone();
    only("render: steady frame, texts only", &texts_only);
    let mut icons_only = Scene::default();
    icons_only.icons = scene.icons.clone();
    only("render: steady frame, icons only (30 invalid)", &icons_only);
    only("render: empty scene", &Scene::default());
    // Font-lock contention: a second thread measures uncached text (needs the
    // shared font lock) while this thread renders; report the worst stall it sees.
    {
        use std::sync::atomic::{AtomicBool, Ordering as O};
        let stop = std::sync::Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let worker = std::thread::spawn(move || {
            let mut worst = std::time::Duration::ZERO;
            let mut total = std::time::Duration::ZERO;
            let mut n = 0u32;
            while !flag.load(O::Relaxed) {
                let word = format!("probe {n} lock {}", n.wrapping_mul(7919));
                let t = Instant::now();
                measure_text(&word, 13.0, false, false);
                let d = t.elapsed();
                worst = worst.max(d);
                total += d;
                n += 1;
                std::thread::sleep(std::time::Duration::from_micros(200));
            }
            (worst, total / n.max(1), n)
        });
        let mut churn = scene.clone();
        for frame in 0..60u32 {
            for (i, t) in churn.texts.iter_mut().enumerate().take(30) {
                t.content = format!("churn {frame} {i}");
            }
            renderer
                .render_scene(&device, &queue, &churn, &view, 800, 1200)
                .expect("frame");
            device
                .poll(wgpu::PollType::wait_indefinitely())
                .expect("poll");
        }
        stop.store(true, O::Relaxed);
        let (worst, mean, n) = worker.join().expect("worker");
        println!(
            "render: font-lock waiter during 60 churn frames: worst {worst:?}, mean {mean:?} over {n} measures"
        );
    }
    measure(
        "render: churn frame (30 of 300 texts new each frame)",
        30,
        |i| {
            let mut churn = scene.clone();
            for (k, t) in churn.texts.iter_mut().enumerate().take(30) {
                t.content = format!("fresh {i} {k}");
            }
            renderer
                .render_scene(&device, &queue, &churn, &view, 800, 1200)
                .expect("frame");
            device
                .poll(wgpu::PollType::wait_indefinitely())
                .expect("poll");
        },
    );
    measure(
        "render: steady frame (300 texts, 300 icons, 30 invalid)",
        30,
        |_| {
            renderer
                .render_scene(&device, &queue, &scene, &view, 800, 1200)
                .expect("frame");
            device
                .poll(wgpu::PollType::wait_indefinitely())
                .expect("poll");
        },
    );
    // Rounded-clipped text: each text is split into one scissor band per pixel row
    // along the corner arcs; the area buffer must be reused, not rebuilt per frame.
    let mut rounded_rt = Runtime::new((), rounded_view, (400.0, 600.0), Env::default());
    rounded_rt.frame(0.016);
    let rounded = rounded_rt.scene().scaled_for_render(2.0);
    println!("render rounded scene: {} texts", rounded.texts.len());
    measure(
        "render: steady frame, 200 rounded-clipped texts",
        30,
        |_| {
            renderer
                .render_scene(&device, &queue, &rounded, &view, 800, 1200)
                .expect("frame");
            device
                .poll(wgpu::PollType::wait_indefinitely())
                .expect("poll");
        },
    );
}

/// 20k candidate targets (the task's measurement-cache benchmark): each is
/// measured by every caller (layout/render/hit/a11y use the same cache), then
/// measured again to show the second frame shapes nothing.
fn measure_cache_targets() {
    use lumen_input::TextMeasureCache;
    const TARGETS: usize = 20_000;
    let targets: Vec<String> = (0..TARGETS)
        .map(|i| format!("target {i} candidate line for one shared cache"))
        .collect();
    TextMeasureCache::clear();
    TextMeasureCache::reset_stats();
    let started = Instant::now();
    for target in &targets {
        // The four consumers of one measured line: layout, paint, hit test
        // and the accessibility tree. Only the first reaches the shaper.
        for _ in 0..4 {
            std::hint::black_box(measure_text(target, 13.0, false, false));
        }
    }
    let first = started.elapsed();
    let after_first = TextMeasureCache::stats();
    TextMeasureCache::reset_stats();
    let started = Instant::now();
    for target in &targets {
        std::hint::black_box(measure_text(target, 13.0, false, false));
    }
    let second = started.elapsed();
    let after_second = TextMeasureCache::stats();
    println!(
        "measure cache: {TARGETS} targets x4 consumers, first frame {first:?} (hits, misses, entries)={after_first:?}, second frame {second:?} {after_second:?}"
    );
}

fn main() {
    measure_cache_targets();
    ui_scenarios();
    scene_20k_scenarios();
    render_scenarios();
}
