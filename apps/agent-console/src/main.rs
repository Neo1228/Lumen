//! Native control-room shell for the Lumen agent runtime: a winit window over the renderer and UI crates.
//!
//! See the [crate layout](../../../docs/architecture/crates.md) and the [agent platform](../../../docs/architecture/agent-platform.md).

#![warn(unused_qualifications, rust_2018_idioms, unreachable_pub)]

mod scene;

use std::path::PathBuf;
use std::sync::Arc;

use lumen_agent_runtime::Platform;
use lumen_render::{Renderer, render_headless, write_png};
use lumen_ui::Scene;
use thiserror::Error;
use wgpu::{
    CompositeAlphaMode, DeviceDescriptor, Instance, InstanceDescriptor, PresentMode,
    RequestAdapterOptions, Surface, SurfaceColorSpace, SurfaceConfiguration, TextureFormat,
    TextureUsages, TextureViewDescriptor,
};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{Key, NamedKey};
use winit::window::{Window, WindowId};

use crate::scene::control_room_scene;

#[derive(Debug, Error)]
enum AppError {
    #[error("{0}")]
    Message(String),
    #[error(transparent)]
    Render(#[from] lumen_render::RenderError),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

impl AppError {
    fn message(value: impl std::fmt::Display) -> Self {
        Self::Message(value.to_string())
    }
}

#[derive(Default)]
struct Options {
    snap: Option<PathBuf>,
    tree: bool,
    approve: bool,
    help: bool,
    width: u32,
    height: u32,
}

fn main() {
    if let Err(error) = run() {
        eprintln!("lumen-agent-console: {error}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), AppError> {
    let options = parse_args()?;
    if options.help {
        print_help();
        return Ok(());
    }
    if options.snap.is_some() || options.tree {
        return run_headless(options);
    }
    run_window(options)
}

/// Largest accepted surface side in pixels (typical GPU texture limit).
const MAX_SIDE: u32 = 16384;

fn parse_args() -> Result<Options, AppError> {
    parse_options(std::env::args().skip(1))
}

fn parse_options(args: impl Iterator<Item = String>) -> Result<Options, AppError> {
    let mut options = Options {
        width: 1440,
        height: 900,
        ..Options::default()
    };
    let mut args = args;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--snap" => {
                let path = args
                    .next()
                    .ok_or_else(|| AppError::Message("--snap requires a path".into()))?;
                options.snap = Some(PathBuf::from(path));
            }
            "--tree" => options.tree = true,
            "--approve" => options.approve = true,
            "--help" | "-h" => options.help = true,
            "--width" => options.width = number_arg(&mut args, "--width")?,
            "--height" => options.height = number_arg(&mut args, "--height")?,
            "--window" => {}
            other => {
                return Err(AppError::Message(format!(
                    "unknown argument: {other} (try --help)"
                )));
            }
        }
    }
    if !(1..=MAX_SIDE).contains(&options.width) || !(1..=MAX_SIDE).contains(&options.height) {
        return Err(AppError::Message(format!(
            "width and height must be between 1 and {MAX_SIDE}"
        )));
    }
    Ok(options)
}

/// The value after a numeric flag.
fn number_arg(args: &mut impl Iterator<Item = String>, flag: &str) -> Result<u32, AppError> {
    let value = args
        .next()
        .ok_or_else(|| AppError::Message(format!("{flag} requires a number")))?;
    value
        .parse()
        .map_err(|_| AppError::Message(format!("invalid {}: {value}", &flag[2..])))
}

fn help_text() -> String {
    String::from(
        "Lumen Agent Console — native GPU control room for isolated agent workspaces\n\n\
Usage:\n\
\u{20}\u{20}lumen-agent-console [--width N] [--height N]    open native window\n\
\u{20}\u{20}lumen-agent-console --snap out.png [--tree]     render headless PNG\n\
\u{20}\u{20}lumen-agent-console --tree                      print element tree\n\n\
Options:\n\
\u{20}\u{20}--approve    resolve the first pending approval before rendering\n\
\u{20}\u{20}--width N    window/snapshot width in pixels (default 1440)\n\
\u{20}\u{20}--height N   window/snapshot height in pixels (default 900)\n\
\u{20}\u{20}--window     open native window (default)\n\
\u{20}\u{20}-h, --help   show this help\n",
    )
}

fn print_help() {
    print!("{}", help_text());
}

fn approve_first(platform: &mut Platform) {
    if let Some(id) = platform.approvals.iter().map(|a| a.id).next() {
        let _ = platform.approve(id);
    }
}

fn run_headless(options: Options) -> Result<(), AppError> {
    let mut platform = Platform::scripted();
    if options.approve {
        approve_first(&mut platform);
    }
    let scene = control_room_scene(&platform, options.width as f32, options.height as f32);
    if options.tree {
        print!("{}", scene.tree);
    }
    if let Some(path) = options.snap {
        let snapshot = render_headless(&scene, options.width, options.height)?;
        write_png(&path, &snapshot)?;
        println!(
            "wrote {} ({}x{}, {} rects, {} text runs)",
            path.display(),
            snapshot.width,
            snapshot.height,
            scene.rects.len(),
            scene.texts.len()
        );
    }
    Ok(())
}

fn scale_scene(scene: &Scene, factor: f32) -> Scene {
    scene.scaled(factor)
}

struct WindowApp {
    width: u32,
    height: u32,
    approve: bool,
    state: Option<WindowState>,
    error: Option<AppError>,
}

struct WindowState {
    instance: Instance,
    device: wgpu::Device,
    queue: wgpu::Queue,
    surface: Surface<'static>,
    config: SurfaceConfiguration,
    renderer: Renderer,
    platform: Platform,
    // Keep the window last so the surface is dropped before the native handle.
    window: Arc<Window>,
}

impl WindowState {
    fn new(
        window: Arc<Window>,
        event_loop: &ActiveEventLoop,
        platform: Platform,
    ) -> Result<Self, AppError> {
        let size = window.inner_size();
        let width = size.width.max(1);
        let height = size.height.max(1);

        let instance = Instance::new(InstanceDescriptor::new_with_display_handle(Box::new(
            event_loop.owned_display_handle(),
        )));
        let surface = instance
            .create_surface(window.clone())
            .map_err(AppError::message)?;
        let adapter = pollster::block_on(instance.request_adapter(&RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            force_fallback_adapter: false,
            compatible_surface: Some(&surface),
            apply_limit_buckets: false,
        }))
        .map_err(AppError::message)?;
        let (device, queue) =
            pollster::block_on(adapter.request_device(&DeviceDescriptor::default()))
                .map_err(AppError::message)?;

        let format = TextureFormat::Bgra8Unorm;
        let config = SurfaceConfiguration {
            usage: TextureUsages::RENDER_ATTACHMENT,
            format,
            color_space: SurfaceColorSpace::Auto,
            width,
            height,
            present_mode: PresentMode::Fifo,
            alpha_mode: CompositeAlphaMode::Opaque,
            view_formats: Vec::new(),
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&device, &config);
        let renderer = Renderer::new(&device, &queue, format)?;

        Ok(Self {
            instance,
            device,
            queue,
            surface,
            config,
            renderer,
            platform,
            window,
        })
    }

    fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&self.device, &self.config);
        self.window.request_redraw();
    }

    fn redraw(&mut self) -> Result<(), AppError> {
        let scale = self.window.scale_factor() as f32;
        let scale = if scale > 0.0 { scale } else { 1.0 };
        let logical_width = self.config.width as f32 / scale;
        let logical_height = self.config.height as f32 / scale;
        let scene = control_room_scene(&self.platform, logical_width, logical_height);
        let scene = scale_scene(&scene, scale);

        let frame = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame) => frame,
            wgpu::CurrentSurfaceTexture::Suboptimal(_) => {
                self.surface.configure(&self.device, &self.config);
                self.window.request_redraw();
                return Ok(());
            }
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => {
                return Ok(());
            }
            wgpu::CurrentSurfaceTexture::Outdated => {
                self.surface.configure(&self.device, &self.config);
                self.window.request_redraw();
                return Ok(());
            }
            wgpu::CurrentSurfaceTexture::Lost => {
                self.surface = self
                    .instance
                    .create_surface(self.window.clone())
                    .map_err(AppError::message)?;
                self.surface.configure(&self.device, &self.config);
                self.window.request_redraw();
                return Ok(());
            }
            wgpu::CurrentSurfaceTexture::Validation => {
                return Err(AppError::Message("surface validation error".into()));
            }
        };

        let view = frame.texture.create_view(&TextureViewDescriptor::default());
        self.renderer.render_scene(
            &self.device,
            &self.queue,
            &scene,
            &view,
            self.config.width,
            self.config.height,
        )?;
        self.queue.present(frame);
        Ok(())
    }

    fn approve_next(&mut self) {
        if let Some(id) = self.platform.approvals.iter().map(|a| a.id).next() {
            let _ = self.platform.approve(id);
        }
    }

    fn reset(&mut self) {
        self.platform = Platform::scripted();
    }
}

impl ApplicationHandler for WindowApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.state.is_some() {
            return;
        }
        let attributes = Window::default_attributes()
            .with_title("LUMEN — Native Control Room")
            .with_inner_size(LogicalSize::new(self.width as f64, self.height as f64));
        let window = match event_loop.create_window(attributes) {
            Ok(window) => Arc::new(window),
            Err(error) => {
                self.error = Some(AppError::message(error));
                event_loop.exit();
                return;
            }
        };
        let mut platform = Platform::scripted();
        if self.approve {
            approve_first(&mut platform);
        }
        let state = match WindowState::new(window, event_loop, platform) {
            Ok(state) => state,
            Err(error) => {
                self.error = Some(error);
                event_loop.exit();
                return;
            }
        };
        state.window.request_redraw();
        self.state = Some(state);
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        let Some(state) = self.state.as_mut() else {
            return;
        };
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => state.resize(size.width, size.height),
            WindowEvent::RedrawRequested => {
                if let Err(error) = state.redraw() {
                    self.error = Some(error);
                    event_loop.exit();
                }
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                match &event.logical_key {
                    Key::Named(NamedKey::Escape) => event_loop.exit(),
                    Key::Character(value) if value.eq_ignore_ascii_case("q") => event_loop.exit(),
                    Key::Character(value) if value.eq_ignore_ascii_case("a") => {
                        state.approve_next();
                        state.window.request_redraw();
                    }
                    Key::Character(value) if value.eq_ignore_ascii_case("r") => {
                        state.reset();
                        state.window.request_redraw();
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
}

fn run_window(options: Options) -> Result<(), AppError> {
    let event_loop = EventLoop::new().map_err(AppError::message)?;
    let mut app = WindowApp {
        width: options.width,
        height: options.height,
        approve: options.approve,
        state: None,
        error: None,
    };
    event_loop.run_app(&mut app).map_err(AppError::message)?;
    if let Some(error) = app.error {
        return Err(error);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::{BG, BORDER, CARD, TEXT};
    use lumen_ui::Theme;

    #[test]
    fn palette_comes_from_lumen_theme() {
        let theme = Theme::dark();
        assert_eq!(
            (BG, CARD, BORDER, TEXT),
            (theme.bg, theme.surface, theme.border, theme.text)
        );
    }

    #[test]
    fn control_room_scene_renders_seeded_platform_without_overflow() {
        let platform = Platform::seeded();
        let scene = control_room_scene(&platform, 1440.0, 900.0);
        assert!(scene.tree.contains("Control Room"));
        assert!(scene.texts.iter().any(|t| t.content == "POLICY ENGINE"));
        assert!(
            scene
                .texts
                .iter()
                .all(|t| t.rect.w.is_finite() && t.rect.h.is_finite())
        );
    }

    #[test]
    fn policy_card_has_room_for_every_row() -> Result<(), String> {
        let platform = Platform::seeded();
        let scene = control_room_scene(&platform, 1440.0, 900.0);
        let header = scene.texts.iter().find(|t| t.content == "POLICY ENGINE");
        let last = scene
            .texts
            .iter()
            .find(|t| t.content.starts_with("approval single-use"));
        let (Some(header), Some(last)) = (header, last) else {
            return Err("policy rows missing".into());
        };
        let card = scene
            .rects
            .iter()
            .filter(|r| r.rect.y <= header.rect.y && r.rect.contains(header.rect.x, header.rect.y))
            .map(|r| r.rect)
            .min_by(|a, b| (a.w * a.h).total_cmp(&(b.w * b.h)));
        let Some(card) = card else {
            return Err("policy card rect missing".into());
        };
        assert!(
            last.rect.y + last.rect.h <= card.y + card.h + 0.5,
            "{last:?} outside {card:?}"
        );
        Ok(())
    }

    #[test]
    fn help_text_names_the_binary_and_flags() {
        let help = help_text();
        assert!(help.starts_with("Lumen Agent Console"));
        for flag in [
            "--snap",
            "--tree",
            "--approve",
            "--width",
            "--height",
            "--help",
        ] {
            assert!(help.contains(flag), "{flag}");
        }
    }

    #[test]
    fn option_parsing_table() {
        let parse = |args: &[&str]| parse_options(args.iter().map(|a| (*a).to_owned()));
        let ok = parse(&["--width", "800", "--height", "600", "--tree", "--approve"]).unwrap();
        assert_eq!(
            (ok.width, ok.height, ok.tree, ok.approve),
            (800, 600, true, true)
        );
        let snap = parse(&["--snap", "out.png"]).unwrap();
        assert_eq!(snap.snap, Some(PathBuf::from("out.png")));
        for (args, needle) in [
            (&["--width"][..], "--width requires a number"),
            (&["--height", "x"], "invalid height: x"),
            (&["--width", "0"], "between 1 and"),
            (&["--height", "99999"], "between 1 and"),
            (&["--snap"], "--snap requires a path"),
            (&["--bogus"], "unknown argument: --bogus"),
        ] {
            let err = parse(args).err().map(|e| e.to_string()).unwrap_or_default();
            assert!(err.contains(needle), "{args:?}: {err}");
        }
    }
}
