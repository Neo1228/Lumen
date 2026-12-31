//! Opening the window's GPU surface for a translucent window.
//!
//! A DXGI swap chain made straight from a Windows `HWND` only offers opaque alpha, and DXGI cannot
//! change the alpha mode afterwards. So a window created for translucency (preference on at launch)
//! first tries wgpu's DX12 backend presented through a DirectComposition visual, which offers
//! premultiplied alpha. When that fails or still lacks alpha (no DX12 adapter, old driver), the
//! ordinary instance opens the window exactly as before and the status says no transparent
//! surface was available.

use std::sync::Arc;

use wgpu::{Backends, Instance, InstanceDescriptor, Surface};
use winit::event_loop::OwnedDisplayHandle;
use winit::window::Window;

use super::gpu::{self, Attempt, Gpu, OTHER_BACKENDS};
use crate::RunError;

/// Instance, surface and configured GPU of one window.
pub(super) struct Opened {
    pub(super) instance: Instance,
    pub(super) surface: Surface<'static>,
    pub(super) gpu: Gpu,
}

/// The instance options for `display`, honouring the `WGPU_*` environment variables.
/// `composition` asks for the Windows DirectComposition presentation path (ignored elsewhere).
fn descriptor(
    display: OwnedDisplayHandle,
    backends: Option<Backends>,
    composition: bool,
) -> InstanceDescriptor {
    let mut descriptor = InstanceDescriptor::new_with_display_handle(Box::new(display)).with_env();
    if let Some(backends) = backends {
        descriptor.backends = backends;
    }
    #[cfg(windows)]
    if composition {
        descriptor.backends = Backends::DX12;
        descriptor.backend_options.dx12.presentation_system =
            wgpu::Dx12SwapchainKind::DxgiFromVisual;
    }
    #[cfg(not(windows))]
    let _ = composition;
    descriptor
}

fn open_with(
    display: OwnedDisplayHandle,
    window: &Arc<Window>,
    size: (u32, u32),
    want: (bool, bool),
    attempt: Attempt,
    composition: bool,
) -> Result<Opened, RunError> {
    let instance = Instance::new(descriptor(display, attempt.backends, composition));
    let surface = instance.create_surface(Arc::clone(window))?;
    let gpu = gpu::init(&instance, &surface, size, want.0, want.1, attempt.software)?;
    Ok(Opened {
        instance,
        surface,
        gpu,
    })
}

/// Open the GPU for `window`. `want_shape` is the rounded macOS window, `want_glass` a window
/// created for translucency. A failing adapter or device moves on to the next [`Attempt`]; the
/// first failure is the one reported.
pub(super) fn open(
    display: OwnedDisplayHandle,
    window: &Arc<Window>,
    size: (u32, u32),
    want_shape: bool,
    want_glass: bool,
) -> Result<Opened, RunError> {
    let want = (want_shape, want_glass);
    let chosen = Backends::from_env();
    if cfg!(windows)
        && want_glass
        && chosen.is_none_or(|backends| backends.contains(Backends::DX12))
        && let Ok(opened) = open_with(
            display.clone(),
            window,
            size,
            want,
            Attempt::default(),
            true,
        )
        && opened.gpu.alpha
    {
        return Ok(opened);
    }
    let mut attempt = Attempt::default();
    let mut first_failure = None;
    loop {
        match open_with(display.clone(), window, size, want, attempt, false) {
            Ok(opened) => return Ok(opened),
            Err(failure) => {
                eprintln!("lumen: GPU setup failed with {attempt:?}: {failure}");
                match gpu::next_attempt(attempt, OTHER_BACKENDS, chosen.is_some()) {
                    Some(next) => attempt = next,
                    None => return Err(first_failure.unwrap_or(failure)),
                }
                if first_failure.is_none() {
                    first_failure = Some(failure);
                }
            }
        }
    }
}
