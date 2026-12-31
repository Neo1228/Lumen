//! Window GPU setup (adapter, device, swapchain configuration) and its recovery.
//!
//! The same [`init`] runs at start-up and when the device is lost, so recovery
//! can never drift from what a fresh start does.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::RunError;
use crate::window::WindowState;
use lumen_render::Renderer;
use wgpu::{
    Backends, CompositeAlphaMode, Device, DeviceDescriptor, DeviceLostReason, Instance,
    MemoryHints, PowerPreference, PresentMode, Queue, RequestAdapterOptions, Surface,
    SurfaceColorSpace, SurfaceConfiguration, TextureFormat, TextureUsages,
};

/// A device, its queue and the surface configuration chosen for it.
pub(super) struct Gpu {
    pub(super) device: Device,
    pub(super) queue: Queue,
    pub(super) config: SurfaceConfiguration,
    /// Transparent surface (needed by the rounded window shape) is active.
    pub(super) shaped: bool,
    /// The swap chain composites premultiplied alpha (rounded shape or translucent window).
    pub(super) alpha: bool,
    /// Set by the driver callback when this device is lost.
    pub(super) lost: Arc<AtomicBool>,
}

/// One way of getting a picture on screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Attempt {
    /// Restrict the instance to these; `None` keeps its default, `WGPU_BACKEND` included.
    pub(super) backends: Option<Backends>,
    /// Ask for the software (fallback) adapter.
    pub(super) software: bool,
}

/// Backends tried one at a time when the default choice does not work.
pub(super) const OTHER_BACKENDS: &[Backends] = if cfg!(windows) {
    &[Backends::DX12, Backends::VULKAN, Backends::GL]
} else if cfg!(target_os = "macos") {
    &[]
} else {
    &[Backends::VULKAN, Backends::GL]
};

/// What to try after `failed`: the software adapter of the same backends, then each of `others`
/// (hardware, then software). `forced` (the user chose `WGPU_BACKEND`) never leaves that choice.
pub(super) fn next_attempt(failed: Attempt, others: &[Backends], forced: bool) -> Option<Attempt> {
    if !failed.software {
        return Some(Attempt {
            software: true,
            ..failed
        });
    }
    if forced {
        return None;
    }
    let next = match failed.backends {
        None => 0,
        Some(tried) => others.iter().position(|other| *other == tried)? + 1,
    };
    others.get(next).map(|backends| Attempt {
        backends: Some(*backends),
        software: false,
    })
}

/// Whether a frame timing run asks to try the GPU setting `name` (`scripts/perf/frames.py
/// --compare`). Only with the instrument on; otherwise every setting keeps its default.
fn tried(name: &str) -> bool {
    #[expect(
        clippy::disallowed_methods,
        reason = "a framework switch, not a login variable"
    )]
    let read = |key| std::env::var_os(key);
    read("LUMEN_FRAME_STATS").is_some() && read("LUMEN_FRAME_TRY").is_some_and(|set| set == name)
}

/// Open the best adapter that can present to `surface` and configure the surface
/// for `size` (physical px). `want_shape` (rounded window) and `want_glass` (translucent
/// window) ask for a premultiplied-alpha surface; it is granted only when the surface supports it.
pub(super) fn init(
    instance: &Instance,
    surface: &Surface<'_>,
    size: (u32, u32),
    want_shape: bool,
    want_glass: bool,
    software: bool,
) -> Result<Gpu, RunError> {
    let adapter = pollster::block_on(instance.request_adapter(&RequestAdapterOptions {
        power_preference: if tried("adapter") {
            PowerPreference::None
        } else {
            PowerPreference::HighPerformance
        },
        force_fallback_adapter: software,
        compatible_surface: Some(surface),
        apply_limit_buckets: false,
    }))?;
    let (device, queue) = pollster::block_on(adapter.request_device(&DeviceDescriptor {
        memory_hints: if tried("memory") {
            MemoryHints::MemoryUsage
        } else {
            MemoryHints::default()
        },
        ..DeviceDescriptor::default()
    }))?;

    let lost = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&lost);
    device.set_device_lost_callback(move |reason, message| {
        // `Destroyed` is our own `drop` of a replaced device, not a failure.
        if reason == DeviceLostReason::Unknown {
            eprintln!("lumen: GPU device lost: {message}");
            flag.store(true, Ordering::Release);
        }
    });
    // A validation error must not abort the whole app: log it and keep drawing.
    device.on_uncaptured_error(Arc::new(|error| eprintln!("lumen: GPU error: {error}")));

    let capabilities = surface.get_capabilities(&adapter);
    let format = capabilities
        .formats
        .iter()
        .copied()
        .find(|format| *format == TextureFormat::Bgra8Unorm)
        .or_else(|| capabilities.formats.first().copied())
        .unwrap_or(TextureFormat::Bgra8Unorm);
    let present_mode = if capabilities.present_modes.contains(&PresentMode::Fifo) {
        PresentMode::Fifo
    } else {
        capabilities
            .present_modes
            .first()
            .copied()
            .unwrap_or(PresentMode::Fifo)
    };
    // The renderer stores premultiplied alpha, so only `PreMultiplied` is correct.
    // wgpu 31 advertises it on Metal instead of `PostMultiplied`.
    let premultiplied = capabilities
        .alpha_modes
        .contains(&CompositeAlphaMode::PreMultiplied);
    let shaped = want_shape && premultiplied;
    let alpha = (want_shape || want_glass) && premultiplied;
    let alpha_mode = if alpha {
        CompositeAlphaMode::PreMultiplied
    } else if capabilities
        .alpha_modes
        .contains(&CompositeAlphaMode::Opaque)
    {
        CompositeAlphaMode::Opaque
    } else {
        capabilities
            .alpha_modes
            .first()
            .copied()
            .unwrap_or(CompositeAlphaMode::Opaque)
    };
    let config = SurfaceConfiguration {
        usage: TextureUsages::RENDER_ATTACHMENT,
        format,
        color_space: SurfaceColorSpace::Auto,
        width: size.0.max(1),
        height: size.1.max(1),
        present_mode,
        alpha_mode,
        view_formats: Vec::new(),
        desired_maximum_frame_latency: if tried("latency1") { 1 } else { 2 },
    };
    surface.configure(&device, &config);
    Ok(Gpu {
        device,
        queue,
        config,
        shaped,
        alpha,
        lost,
    })
}

/// What to do after the swapchain reports `Lost`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum LostSurface {
    /// First loss in a row: a new surface on the same device usually suffices.
    RecreateSurface,
    /// Still lost after a new surface: the device itself is bad.
    RecreateDevice,
}

/// `consecutive` counts `Lost` results since the last frame that was presented
/// (including this one).
pub(super) fn recovery_after_lost(consecutive: u32) -> LostSurface {
    if consecutive <= 1 {
        LostSurface::RecreateSurface
    } else {
        LostSurface::RecreateDevice
    }
}

impl<S: 'static> WindowState<S> {
    /// The driver reported the device lost since the last check.
    pub(super) fn device_lost(&self) -> bool {
        self.device_lost.load(Ordering::Acquire)
    }

    /// Replace surface, device, queue and renderer with fresh ones for the
    /// window's current size. The runtime, text caches and scene survive; the
    /// next frame redraws everything.
    pub(super) fn recover_gpu(&mut self) -> Result<(), RunError> {
        eprintln!("lumen: recreating the GPU device");
        let surface = self.instance.create_surface(Arc::clone(&self.window))?;
        let size = (self.config.width, self.config.height);
        let open = |software| {
            init(
                &self.instance,
                &surface,
                size,
                self.shaped,
                self.vibrancy.transparent_requested(),
                software,
            )
        };
        let gpu = open(false).or_else(|_| open(true))?;
        let mut renderer = Renderer::new(&gpu.device, &gpu.queue, gpu.config.format)?;
        renderer.set_translucent(self.chrome.glass_active);
        self.surface = surface;
        self.device = gpu.device;
        self.queue = gpu.queue;
        self.config = gpu.config;
        self.shaped = gpu.shaped;
        self.vibrancy.set_alpha_surface(gpu.alpha);
        self.device_lost = gpu.lost;
        self.renderer = renderer;
        self.lost_in_a_row = 0;
        self.force_render = true;
        self.window.request_redraw();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(others: &[Backends], forced: bool) -> Vec<(Option<Backends>, bool)> {
        std::iter::successors(Some(Attempt::default()), |failed| {
            next_attempt(*failed, others, forced)
        })
        .map(|attempt| (attempt.backends, attempt.software))
        .collect()
    }

    #[test]
    fn software_comes_before_the_other_backends() {
        let (vulkan, gl) = (Backends::VULKAN, Backends::GL);
        assert_eq!(
            all(&[vulkan, gl], false),
            [
                (None, false),
                (None, true),
                (Some(vulkan), false),
                (Some(vulkan), true),
                (Some(gl), false),
                (Some(gl), true),
            ]
        );
        assert_eq!(all(&[], false), [(None, false), (None, true)]);
    }

    #[test]
    fn a_backend_the_user_chose_is_not_left() {
        assert_eq!(all(&[Backends::GL], true), [(None, false), (None, true)]);
    }
}
