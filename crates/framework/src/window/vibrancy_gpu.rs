//! Opening the window's GPU surface for a translucent window.
//!
//! A DXGI swap chain made straight from a Windows `HWND` only offers opaque alpha, and DXGI cannot
//! change the alpha mode afterwards. So a window created for translucency (preference on at launch)
//! first tries wgpu's DX12 backend presented through a DirectComposition visual, which offers
//! premultiplied alpha. When that fails or still lacks alpha (no DX12 adapter, old driver), the
//! ordinary instance opens the window exactly as before and the status says no transparent
//! surface was available.

use std::sync::Arc;

use wgpu::{Instance, InstanceDescriptor, Surface};
use winit::event_loop::OwnedDisplayHandle;
use winit::window::Window;

use super::gpu::{self, Gpu};
use crate::RunError;

/// Instance, surface and configured GPU of one window.
pub(super) struct Opened {
    pub(super) instance: Instance,
    pub(super) surface: Surface<'static>,
    pub(super) gpu: Gpu,
}

/// The instance options for `display`; `composition` asks for the Windows DirectComposition
/// presentation path (ignored elsewhere).
fn descriptor(display: OwnedDisplayHandle, composition: bool) -> InstanceDescriptor {
    #[allow(
        unused_mut,
        reason = "only the Windows composition path changes the descriptor"
    )]
    let mut descriptor = InstanceDescriptor::new_with_display_handle(Box::new(display));
    #[cfg(windows)]
    if composition {
        descriptor.backends = wgpu::Backends::DX12;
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
    composition: bool,
) -> Result<Opened, RunError> {
    let instance = Instance::new(descriptor(display, composition));
    let surface = instance.create_surface(Arc::clone(window))?;
    let gpu = gpu::init(&instance, &surface, size, want.0, want.1)?;
    Ok(Opened {
        instance,
        surface,
        gpu,
    })
}

/// Open the GPU for `window`. `want_shape` is the rounded macOS window, `want_glass` a window
/// created for translucency.
pub(super) fn open(
    display: OwnedDisplayHandle,
    window: &Arc<Window>,
    size: (u32, u32),
    want_shape: bool,
    want_glass: bool,
) -> Result<Opened, RunError> {
    let want = (want_shape, want_glass);
    if cfg!(windows)
        && want_glass
        && let Ok(opened) = open_with(display.clone(), window, size, want, true)
        && opened.gpu.alpha
    {
        return Ok(opened);
    }
    open_with(display, window, size, want, false)
}
