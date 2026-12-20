//! Coordinate scaling, screenshot metadata, permission onboarding and the secret warning.

use crate::action::{Region, TargetOs};

/// Redaction warning shown before the first screenshot.
pub const SCREENSHOT_SECRET_WARNING: &str = "Screenshots capture every visible window and can contain passwords, tokens or private messages. Redaction is not automatic; review before sending to a model.";

/// Pixel dimensions parsed from a PNG header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PngSize {
    pub width: u32,
    pub height: u32,
}

/// Parse width and height from a PNG IHDR chunk without decoding pixels.
pub fn png_size(bytes: &[u8]) -> Result<PngSize, String> {
    const MAGIC: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    if bytes.len() < 24 || bytes[..8] != MAGIC {
        return Err("not a PNG image".to_owned());
    }
    if &bytes[12..16] != b"IHDR" {
        return Err("PNG has no IHDR header".to_owned());
    }
    let width = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let height = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    if width == 0 || height == 0 {
        return Err("PNG has zero dimensions".to_owned());
    }
    Ok(PngSize { width, height })
}

/// Convert logical screen points to physical pixels for backends that expect pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CoordinateScale {
    /// Physical pixels per logical point on each axis.
    pub scale_x: f64,
    pub scale_y: f64,
}

impl Default for CoordinateScale {
    fn default() -> Self {
        Self {
            scale_x: 1.0,
            scale_y: 1.0,
        }
    }
}

impl CoordinateScale {
    /// Derive scale from physical screenshot pixels and the logical desktop size.
    /// Falls back to `1.0` when either value is zero or implausible.
    #[must_use]
    pub fn from_sizes(
        pixel_width: u32,
        pixel_height: u32,
        logical_width: f64,
        logical_height: f64,
    ) -> Self {
        let derive = |pixels: u32, logical: f64| {
            let ratio = f64::from(pixels) / logical;
            if logical > 0.0 && (0.5..=4.0).contains(&ratio) {
                ratio
            } else {
                1.0
            }
        };
        Self {
            scale_x: derive(pixel_width, logical_width),
            scale_y: derive(pixel_height, logical_height),
        }
    }

    /// Scale a logical point to physical pixels.
    #[must_use]
    pub fn to_physical(&self, x: f64, y: f64) -> (f64, f64) {
        (x * self.scale_x, y * self.scale_y)
    }

    /// Scale physical pixels back to logical points.
    #[must_use]
    pub fn to_logical(&self, x: f64, y: f64) -> (f64, f64) {
        (x / self.scale_x, y / self.scale_y)
    }
}

/// Parse the `0, 0, 1440, 900` bounds printed by a desktop-bounds probe.
pub(crate) fn parse_bounds(text: &str) -> Option<(f64, f64, f64, f64)> {
    let numbers: Vec<f64> = text
        .split([',', '\n', ' '])
        .filter_map(|part| part.trim().parse::<f64>().ok())
        .collect();
    if numbers.len() < 4 {
        return None;
    }
    let (left, top, right, bottom) = (numbers[0], numbers[1], numbers[2], numbers[3]);
    let width = right - left;
    let height = bottom - top;
    (width > 0.0 && height > 0.0).then_some((left, top, width, height))
}

/// Format a region as `x,y,width,height` for `screencapture -R`.
#[must_use]
pub(crate) fn screencapture_region(region: &Region) -> String {
    format!(
        "{},{},{},{}",
        region.x.round() as i64,
        region.y.round() as i64,
        region.width.max(1.0).round() as i64,
        region.height.max(1.0).round() as i64
    )
}

/// One onboarding step shown in settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PermissionStep {
    pub id: &'static str,
    pub title: &'static str,
    pub detail: String,
    /// `x-apple.systempreferences:...` deep link, when one exists.
    pub deep_link: Option<String>,
    /// Copyable reset command (`tccutil reset ...`).
    pub reset_command: Option<String>,
}

/// macOS TCC pane deep links for the two grants computer use needs.
pub const MACOS_ACCESSIBILITY_LINK: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility";
pub const MACOS_SCREEN_RECORDING_LINK: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture";

/// Permission onboarding rows for `os`.
#[must_use]
pub fn permission_steps(os: TargetOs) -> Vec<PermissionStep> {
    match os {
        TargetOs::MacOs => vec![
            PermissionStep {
                id: "accessibility",
                title: "Accessibility",
                detail: "Lets the computer-use helper send clicks and keystrokes through System Events and cliclick.".to_owned(),
                deep_link: Some(MACOS_ACCESSIBILITY_LINK.to_owned()),
                reset_command: Some("tccutil reset Accessibility <bundle-id>".to_owned()),
            },
            PermissionStep {
                id: "screen_recording",
                title: "Screen Recording",
                detail: "Lets screenshots capture window contents instead of an empty desktop.".to_owned(),
                deep_link: Some(MACOS_SCREEN_RECORDING_LINK.to_owned()),
                reset_command: Some("tccutil reset ScreenCapture <bundle-id>".to_owned()),
            },
        ],
        TargetOs::Linux => vec![
            PermissionStep {
                id: "display",
                title: "Display server",
                detail: "X11 uses xdotool with import; Wayland uses grim and ydotool with the ydotoold daemon running.".to_owned(),
                deep_link: None,
                reset_command: None,
            },
            PermissionStep {
                id: "input_group",
                title: "Input access",
                detail: "ydotool needs /dev/uinput access (input group); some Wayland sessions also need a portal grant for screenshots.".to_owned(),
                deep_link: None,
                reset_command: None,
            },
        ],
        TargetOs::Windows => vec![PermissionStep {
            id: "privacy",
            title: "Desktop capture and input",
            detail: "PowerShell drives SendKeys and SendInput. Some managed desktops disable screen capture by policy.".to_owned(),
            deep_link: None,
            reset_command: None,
        }],
    }
}

/// Copyable command that resets one macOS TCC grant.
#[must_use]
pub fn reset_command(os: TargetOs, step_id: &str, bundle_id: &str) -> Option<String> {
    if os != TargetOs::MacOs {
        return None;
    }
    let service = match step_id {
        "accessibility" => "Accessibility",
        "screen_recording" => "ScreenCapture",
        _ => return None,
    };
    Some(format!("tccutil reset {service} {bundle_id}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn png_header_parses_dimensions() {
        let mut bytes = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
        bytes.extend_from_slice(&13u32.to_be_bytes());
        bytes.extend_from_slice(b"IHDR");
        bytes.extend_from_slice(&2560u32.to_be_bytes());
        bytes.extend_from_slice(&1600u32.to_be_bytes());
        bytes.extend_from_slice(&[8, 6, 0, 0, 0]);
        let size = png_size(&bytes).unwrap();
        assert_eq!(size.width, 2560);
        assert_eq!(size.height, 1600);
        assert!(png_size(b"short").is_err());
        assert!(png_size(&[0u8; 32]).is_err());
    }

    #[test]
    fn retina_scale_round_trip() {
        let scale = CoordinateScale::from_sizes(2880, 1800, 1440.0, 900.0);
        assert_eq!(scale.scale_x, 2.0);
        assert_eq!(scale.scale_y, 2.0);
        let (px, py) = scale.to_physical(100.0, 50.0);
        assert_eq!((px, py), (200.0, 100.0));
        assert_eq!(scale.to_logical(px, py), (100.0, 50.0));
        let fallback = CoordinateScale::from_sizes(100, 100, 0.0, 0.0);
        assert_eq!(fallback, CoordinateScale::default());
    }

    #[test]
    fn bounds_and_region_formatting() {
        assert_eq!(
            parse_bounds("0, 0, 1440, 900"),
            Some((0.0, 0.0, 1440.0, 900.0))
        );
        assert_eq!(parse_bounds("garbage"), None);
        let region = Region {
            x: 10.4,
            y: 20.0,
            width: 100.0,
            height: 50.0,
        };
        assert_eq!(screencapture_region(&region), "10,20,100,50");
    }

    #[test]
    fn onboarding_links_and_reset_commands() {
        let steps = permission_steps(TargetOs::MacOs);
        assert_eq!(steps.len(), 2);
        assert!(
            steps[0]
                .deep_link
                .as_deref()
                .unwrap()
                .contains("Privacy_Accessibility")
        );
        assert!(
            steps[1]
                .reset_command
                .as_deref()
                .unwrap()
                .contains("tccutil reset")
        );
        assert_eq!(
            reset_command(TargetOs::MacOs, "screen_recording", "dev.lumen.app").as_deref(),
            Some("tccutil reset ScreenCapture dev.lumen.app")
        );
        assert_eq!(reset_command(TargetOs::Linux, "accessibility", "x"), None);
    }
}
