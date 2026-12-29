//! Windows 11 backdrop: the Mica system material behind a transparent window.
//!
//! `DWMWA_SYSTEMBACKDROP_TYPE` (`DWMSBT_MAINWINDOW`) is public from Windows 11 22H2, build 22621.
//! winit 0.30 wraps the `DwmSetWindowAttribute` call safely (`WindowExtWindows::set_system_backdrop`),
//! so no extra crate and no `unsafe` of ours is needed. The build number comes from the registry
//! (`reg.exe`, the same way the host reads other Windows settings) with `cmd /c ver` as a second
//! source. The parsers are plain functions so they are tested on every host.

#![cfg_attr(
    not(windows),
    allow(
        dead_code,
        reason = "the Windows probe only runs on Windows; its parsers are tested everywhere"
    )
)]

use winit::window::Window;

use super::vibrancy::{GlassBackend, GlassBlocker, Support};

/// First public build with `DWMWA_SYSTEMBACKDROP_TYPE`: Windows 11 22H2.
pub(super) const MICA_MIN_BUILD: u32 = 22621;

/// The build number from `reg.exe query ... /v CurrentBuildNumber`:
/// `    CurrentBuildNumber    REG_SZ    22631`.
pub(super) fn parse_reg_build(output: &str) -> Option<u32> {
    output
        .lines()
        .find(|line| line.contains("CurrentBuildNumber"))
        .and_then(|line| line.split_whitespace().last())
        .and_then(|number| number.parse().ok())
}

/// The build number from `ver`: `Microsoft Windows [Version 10.0.22631.4460]`.
pub(super) fn parse_ver_build(output: &str) -> Option<u32> {
    let start = output.find("Version")? + "Version".len();
    let version = output[start..]
        .trim_start()
        .split(|c: char| !(c.is_ascii_digit() || c == '.'))
        .next()?;
    version.split('.').nth(2)?.parse().ok()
}

/// What a build number allows.
pub(super) fn support_for_build(build: Option<u32>) -> Support {
    match build {
        None => Err(GlassBlocker::WindowsUnknown),
        Some(build) if build < MICA_MIN_BUILD => Err(GlassBlocker::WindowsTooOld),
        Some(_) => Ok(GlassBackend::WindowsMica),
    }
}

/// Probe the running system.
pub(super) fn support() -> Support {
    support_for_build(read_build())
}

#[cfg(windows)]
fn read_build() -> Option<u32> {
    use std::os::windows::process::CommandExt;
    use std::process::Command;

    /// `CREATE_NO_WINDOW`: no console flash for a GUI process.
    const NO_WINDOW: u32 = 0x0800_0000;
    let run = |program: &str, args: &[&str]| {
        #[expect(
            clippy::disallowed_methods,
            reason = "a Windows system tool; desktop apps there already have the user's environment"
        )]
        let output = Command::new(program)
            .args(args)
            .creation_flags(NO_WINDOW)
            .output()
            .ok()?;
        output
            .status
            .success()
            .then(|| String::from_utf8_lossy(&output.stdout).into_owned())
    };
    run(
        "reg.exe",
        &[
            "query",
            r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion",
            "/v",
            "CurrentBuildNumber",
        ],
    )
    .and_then(|text| parse_reg_build(&text))
    .or_else(|| run("cmd.exe", &["/C", "ver"]).and_then(|text| parse_ver_build(&text)))
}

#[cfg(not(windows))]
fn read_build() -> Option<u32> {
    None
}

/// Draw (`on`) or remove the Mica backdrop. `dark` picks the dark or light material.
#[cfg(windows)]
pub(super) fn apply(window: &Window, on: bool, dark: bool) -> Result<(), GlassBlocker> {
    use winit::platform::windows::{BackdropType, WindowExtWindows};
    use winit::window::Theme;

    window.set_system_backdrop(if on {
        BackdropType::MainWindow
    } else {
        BackdropType::None
    });
    // Mica follows the window theme, which would otherwise follow the system rather than the app.
    window.set_theme(on.then_some(if dark { Theme::Dark } else { Theme::Light }));
    Ok(())
}

#[cfg(not(windows))]
pub(super) fn apply(_window: &Window, _on: bool, _dark: bool) -> Result<(), GlassBlocker> {
    Err(GlassBlocker::UnsupportedOs)
}
