use lumen_input::{GlassPhase, GlassStatus};

use super::vibrancy::{GlassBackend, GlassBlocker, StatusInput, Support, status_of};
use super::vibrancy_linux::{WaylandGlobals, wayland_globals, wayland_support};
use super::vibrancy_windows::{MICA_MIN_BUILD, parse_reg_build, support_for_build};

fn input(support: Support) -> StatusInput {
    StatusInput {
        support,
        transparent_requested: false,
        alpha_surface: false,
        failed: None,
        wants: false,
        active: false,
    }
}

fn status(input: &StatusInput) -> (GlassPhase, &'static str) {
    let GlassStatus { phase, code } = status_of(input);
    (phase, code)
}

#[test]
fn a_supported_system_is_available_until_the_preference_applies() {
    for backend in GlassBackend::ALL {
        let idle = StatusInput {
            alpha_surface: true,
            transparent_requested: true,
            ..input(Ok(backend))
        };
        assert_eq!(status(&idle), (GlassPhase::Available, backend.code()));
        let active = StatusInput {
            wants: true,
            active: true,
            ..idle
        };
        assert_eq!(status(&active), (GlassPhase::Active, backend.code()));
    }
}

#[test]
fn a_refused_transparent_surface_is_reported_not_retried_forever() {
    let refused = StatusInput {
        wants: true,
        transparent_requested: true,
        alpha_surface: false,
        ..input(Ok(GlassBackend::KdeX11))
    };
    assert_eq!(
        status(&refused),
        (GlassPhase::Unavailable, GlassBlocker::NoAlphaSurface.code())
    );
}

#[test]
fn the_registry_build_number_is_read_from_reg_output() {
    let output = "\r\nHKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\r\n    CurrentBuildNumber    REG_SZ    22631\r\n\r\n";
    assert_eq!(parse_reg_build(output), Some(22631));
    assert_eq!(
        parse_reg_build("    CurrentBuildNumber    REG_SZ    19045"),
        Some(19045)
    );
    assert_eq!(
        parse_reg_build("ERROR: The system was unable to find the specified registry key"),
        None
    );
    assert_eq!(
        parse_reg_build("    CurrentBuildNumber    REG_SZ    n/a"),
        None
    );
    assert_eq!(parse_reg_build(""), None);
}

#[test]
fn mica_needs_windows_11_22h2() {
    assert_eq!(support_for_build(None), Err(GlassBlocker::WindowsUnknown));
    assert_eq!(
        support_for_build(Some(MICA_MIN_BUILD - 1)),
        Err(GlassBlocker::WindowsTooOld)
    );
    assert_eq!(
        support_for_build(Some(19045)),
        Err(GlassBlocker::WindowsTooOld),
        "Windows 10 22H2"
    );
    assert_eq!(
        support_for_build(Some(MICA_MIN_BUILD)),
        Ok(GlassBackend::WindowsMica)
    );
    assert_eq!(
        support_for_build(Some(26100)),
        Ok(GlassBackend::WindowsMica)
    );
}

#[test]
fn the_wayland_globals_decide_the_backend() {
    let kde = wayland_globals(["wl_compositor", "org_kde_kwin_blur_manager", "xdg_wm_base"]);
    assert_eq!(wayland_support(kde), Ok(GlassBackend::KdeWayland));
    let both = wayland_globals([
        "ext_background_effect_manager_v1",
        "org_kde_kwin_blur_manager",
    ]);
    assert_eq!(
        wayland_support(both),
        Ok(GlassBackend::KdeWayland),
        "winit speaks the KDE protocol, so it wins when both are offered"
    );
    let ext_only = wayland_globals(["wl_compositor", "ext_background_effect_manager_v1"]);
    assert_eq!(
        ext_only,
        WaylandGlobals {
            kde_blur: false,
            ext_effect: true
        }
    );
    assert_eq!(wayland_support(ext_only), Err(GlassBlocker::WaylandExtOnly));
    assert_eq!(
        wayland_support(wayland_globals(["wl_compositor"])),
        Err(GlassBlocker::WaylandNoBlur)
    );
    assert_eq!(
        wayland_support(wayland_globals([])),
        Err(GlassBlocker::WaylandNoBlur)
    );
}
