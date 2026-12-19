use std::collections::HashSet;

use lumen_input::{GlassPhase, GlassStatus};

use super::vibrancy::{
    GLASS_BACKEND_CODES, GLASS_BLOCKER_CODES, GlassBackend, GlassBlocker, StatusInput, Support,
    status_of,
};
use super::vibrancy_linux::{WaylandGlobals, wayland_globals, wayland_support, x11_support};
use super::vibrancy_windows::{
    MICA_MIN_BUILD, parse_reg_build, parse_ver_build, support_for_build,
};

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
fn every_code_is_listed_once_and_nothing_else() {
    let mut codes: Vec<&str> = GlassBackend::ALL.iter().map(|b| b.code()).collect();
    codes.extend(GlassBlocker::ALL.iter().map(|b| b.code()));
    let unique: HashSet<&str> = codes.iter().copied().collect();
    assert_eq!(unique.len(), codes.len(), "duplicate code");
    let backend_codes: Vec<&str> = GlassBackend::ALL.iter().map(|b| b.code()).collect();
    assert_eq!(
        backend_codes, GLASS_BACKEND_CODES,
        "GLASS_BACKEND_CODES lists the backends"
    );
    let blocker_codes: Vec<&str> = GlassBlocker::ALL.iter().map(|b| b.code()).collect();
    assert_eq!(
        blocker_codes, GLASS_BLOCKER_CODES,
        "GLASS_BLOCKER_CODES lists the blockers"
    );
    for code in codes {
        assert!(
            code.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'),
            "{code}: codes are lower-case words and digits joined by dashes"
        );
    }
}

#[test]
fn a_blocker_is_unavailable_with_its_code() {
    for blocker in GlassBlocker::ALL {
        let blocked = input(Err(blocker));
        assert_eq!(
            status(&blocked),
            (GlassPhase::Unavailable, blocker.code()),
            "{blocker:?}"
        );
        // Wanting it, or even an alpha surface, does not hide the reason.
        let eager = StatusInput {
            wants: true,
            alpha_surface: true,
            transparent_requested: true,
            ..blocked
        };
        assert_eq!(status(&eager).0, GlassPhase::Unavailable, "{blocker:?}");
    }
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
fn turning_it_on_after_launch_asks_for_a_restart() {
    // Windows and Linux: the window was created opaque, so the surface has no alpha.
    let toggled = StatusInput {
        wants: true,
        ..input(Ok(GlassBackend::WindowsMica))
    };
    assert_eq!(
        status(&toggled),
        (GlassPhase::NeedsRestart, GlassBackend::WindowsMica.code())
    );
    // Not asked for: nothing to restart.
    let idle = StatusInput {
        wants: false,
        ..toggled
    };
    assert_eq!(status(&idle).0, GlassPhase::Available);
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
fn a_runtime_refusal_beats_every_other_state() {
    let failed = StatusInput {
        failed: Some(GlassBlocker::ApplyFailed),
        wants: true,
        active: true,
        alpha_surface: true,
        ..input(Ok(GlassBackend::KdeX11))
    };
    assert_eq!(
        status(&failed),
        (GlassPhase::Unavailable, GlassBlocker::ApplyFailed.code())
    );
}

#[test]
fn only_a_blocker_marks_the_setting_unsupported() {
    assert!(GlassStatus::new(GlassPhase::Available, "x").supported());
    assert!(GlassStatus::new(GlassPhase::Active, "x").supported());
    assert!(GlassStatus::new(GlassPhase::NeedsRestart, "x").supported());
    assert!(!GlassStatus::new(GlassPhase::Unavailable, "x").supported());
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
fn the_ver_build_number_is_the_third_component() {
    assert_eq!(
        parse_ver_build("\r\nMicrosoft Windows [Version 10.0.22631.4460]\r\n"),
        Some(22631)
    );
    assert_eq!(
        parse_ver_build("Microsoft Windows [Version 10.0.19045.5011]"),
        Some(19045)
    );
    assert_eq!(parse_ver_build("Microsoft Windows [Version 10.0]"), None);
    assert_eq!(parse_ver_build("no version here"), None);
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

#[test]
fn x11_blur_needs_the_hint_in_net_supported() {
    assert_eq!(x11_support(true), Ok(GlassBackend::KdeX11));
    assert_eq!(x11_support(false), Err(GlassBlocker::X11NoBlurHint));
}
