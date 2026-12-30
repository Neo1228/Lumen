//! Screenshots and display geometry.

use super::*;
use crate::mask::{self, Listed, PixelRect};

impl Computer {
    pub(super) fn screenshot(
        &self,
        region: Option<&Region>,
        display: Option<u32>,
    ) -> Result<ComputerOutput, String> {
        let path = temp_image_path("png");
        let mut used: Vec<String> = Vec::new();
        let displays = self.displays();
        // A further display is captured as its own rectangle of the global space.
        let whole = match (region, display.unwrap_or(1)) {
            (Some(_), _) | (None, 1) => None,
            (None, number) => {
                let found = usize::try_from(number)
                    .ok()
                    .and_then(|number| number.checked_sub(1))
                    .and_then(|index| displays.get(index));
                let Some(&(x, y, width, height)) = found else {
                    return Err(format!(
                        "no display {number}; this machine reports {}",
                        displays.len().max(1)
                    ));
                };
                Some(Region {
                    x,
                    y,
                    width,
                    height,
                })
            }
        };
        let area = region.or(whole.as_ref());
        let shot = match self.grab_in_process(area, whole.is_some()) {
            Some(shot) => shot?,
            None => {
                if self.os != TargetOs::MacOs {
                    return Err("screen capture is disabled with a custom helper PATH".to_owned());
                }
                let shot = self
                    .capture(area, &path, &mut used)
                    .and_then(|()| {
                        fs::read(&path).map_err(|err| format!("screenshot file missing: {err}"))
                    })
                    .and_then(|bytes| self.encode(area, whole.is_some(), &path, bytes, &mut used));
                // Absent when the capture itself failed.
                let _ = fs::remove_file(&path);
                shot?
            }
        };
        let mut note = String::new();
        if !shot.hidden {
            note.push_str("; this desktop does not report window positions, so Lumen's own window is not masked");
        }
        if displays.len() > 1 {
            note = format!("; {} displays, pick one with `display`", displays.len());
        }
        if let Ok(front) = self.front_app() {
            note.push_str(&format!("; frontmost app: {}", front.name));
        }
        Ok(ComputerOutput {
            text: format!(
                "screenshot {}x{} px; give computer_* coordinates as pixels of this image{note}",
                shot.width, shot.height
            ),
            image: Some(shot.bytes),
            mime: shot.mime,
            width: Some(shot.width),
            height: Some(shot.height),
            mapping: shot.mapping,
            used,
        })
    }

    /// Capture, scale and encode without spawning anything. `None` means use the helpers.
    #[cfg(target_os = "macos")]
    pub(super) fn grab_in_process(
        &self,
        area: Option<&Region>,
        whole_display: bool,
    ) -> Option<Result<Shot, String>> {
        if self.os != TargetOs::MacOs || self.path.is_some() {
            return None;
        }
        let rect = area.map(|r| (r.x, r.y, r.width, r.height));
        let image = crate::mac::grab(rect)?;
        let width = u32::try_from(image.width()).ok()?;
        let height = u32::try_from(image.height()).ok()?;
        let (origin_x, origin_y, span_w, span_h) = match rect {
            Some(rect) => rect,
            None => {
                let &(_, _, w, h) = self.displays().first()?;
                (0.0, 0.0, w, h)
            }
        };
        let wanted = if area.is_some() && !whole_display {
            width.max(height)
        } else {
            span_w.max(span_h).round() as u32
        };
        let (out_w, out_h) = shot_size(width, height, wanted);
        let mapping = Mapping {
            origin_x,
            origin_y,
            scale_x: span_w / f64::from(out_w),
            scale_y: span_h / f64::from(out_h),
        };
        let masked = own_areas(crate::mac::windows(), mapping, out_w, out_h);
        let hidden = masked.is_some();
        let masked = masked.unwrap_or_default();
        Some(
            crate::mac::encode_png(&image, out_w, out_h, &masked).map(|bytes| Shot {
                bytes,
                mime: "image/png",
                width: out_w,
                height: out_h,
                mapping,
                hidden,
            }),
        )
    }

    #[cfg(any(target_os = "linux", windows))]
    pub(super) fn grab_in_process(
        &self,
        area: Option<&Region>,
        whole_display: bool,
    ) -> Option<Result<Shot, String>> {
        if self.path.is_some() || self.os == TargetOs::MacOs {
            return None;
        }
        let rect = area.map(|r| (r.x, r.y, r.width, r.height));
        Some(crate::desktop::capture(rect).and_then(|(image, covered)| {
            let (width, height) = image.dimensions();
            let (origin_x, origin_y, span_w, span_h) = covered;
            // A full screen is shrunk to logical size; a zoomed region keeps its detail.
            let wanted = if area.is_some() && !whole_display {
                width.max(height)
            } else {
                span_w.max(span_h).round() as u32
            };
            let (out_w, out_h) = shot_size(width, height, wanted);
            let mut rgb = crate::desktop::scaled_rgb(&image, out_w, out_h);
            let mapping = Mapping {
                origin_x,
                origin_y,
                scale_x: span_w / f64::from(out_w),
                scale_y: span_h / f64::from(out_h),
            };
            let masked = own_areas(crate::desktop::windows(), mapping, out_w, out_h);
            let hidden = masked.is_some();
            mask::paint(&mut rgb, out_w, &masked.unwrap_or_default());
            Ok(Shot {
                bytes: encode_png(&rgb, out_w, out_h)?,
                mime: "image/png",
                width: out_w,
                height: out_h,
                mapping,
                hidden,
            })
        }))
    }

    #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
    pub(super) fn grab_in_process(
        &self,
        _area: Option<&Region>,
        _whole_display: bool,
    ) -> Option<Result<Shot, String>> {
        None
    }

    /// Display rectangles known to the system, main display first. Empty when unknown.
    pub(super) fn displays(&self) -> Vec<(f64, f64, f64, f64)> {
        if self.path.is_some() {
            return Vec::new();
        }
        #[cfg(target_os = "macos")]
        if self.os == TargetOs::MacOs {
            return crate::mac::displays();
        }
        #[cfg(any(target_os = "linux", windows))]
        if self.os != TargetOs::MacOs {
            return crate::desktop::displays();
        }
        Vec::new()
    }

    /// Shrink and compress a capture, and say how its pixels map back to the screen.
    pub(super) fn encode(
        &self,
        region: Option<&Region>,
        whole_display: bool,
        path: &Path,
        png: Vec<u8>,
        used: &mut Vec<String>,
    ) -> Result<Shot, String> {
        let PngSize { width, height } = png_size(&png)?;
        // Screen units covered by the capture.
        let (origin_x, origin_y, span_w, span_h) = match region {
            Some(region) => (region.x, region.y, region.width, region.height),
            None => {
                let (w, h) = self
                    .logical_desktop(used)
                    .unwrap_or((f64::from(width), f64::from(height)));
                (0.0, 0.0, w, h)
            }
        };
        let shot = |bytes, mime, width: u32, height: u32| Shot {
            bytes,
            mime,
            width,
            height,
            mapping: Mapping {
                origin_x,
                origin_y,
                scale_x: span_w / f64::from(width),
                scale_y: span_h / f64::from(height),
            },
            // Helper programs run only where the search path was replaced.
            hidden: true,
        };
        let Some(sips) = self.which("sips") else {
            return Ok(shot(png, "image/png", width, height));
        };
        // A full screen is shrunk to logical size; a zoomed region keeps its Retina detail.
        let wanted = match region {
            Some(_) if !whole_display => width.max(height),
            _ => span_w.max(span_h).round() as u32,
        };
        let (out_w, out_h) = shot_size(width, height, wanted);
        let jpeg_path = temp_image_path("jpg");
        let mut jpeg = Vec::new();
        for quality in [70, 45] {
            let args = [
                "-s",
                "format",
                "jpeg",
                "-s",
                "formatOptions",
                &quality.to_string(),
                "-z",
                &out_h.to_string(),
                &out_w.to_string(),
                &path.to_string_lossy(),
                "--out",
                &jpeg_path.to_string_lossy(),
            ]
            .map(str::to_owned);
            let encoded = self.run(&sips, &args, &[]).and_then(|_| {
                fs::read(&jpeg_path).map_err(|err| format!("encoded screenshot missing: {err}"))
            });
            // Absent when the encoder failed.
            let _ = fs::remove_file(&jpeg_path);
            jpeg = encoded?;
            if jpeg.len() <= SHOT_BYTE_BUDGET {
                break;
            }
        }
        used.push("sips".to_owned());
        Ok(shot(jpeg, "image/jpeg", out_w, out_h))
    }

    pub(super) fn capture(
        &self,
        region: Option<&Region>,
        path: &Path,
        used: &mut Vec<String>,
    ) -> Result<(), String> {
        let program = self.program("screencapture")?;
        let mut args = vec!["-x".to_owned()];
        if let Some(region) = region {
            args.push("-R".to_owned());
            args.push(screencapture_region(region));
        }
        args.push(path.to_string_lossy().into_owned());
        self.run(&program, &args, &[])?;
        used.push("screencapture".to_owned());
        Ok(())
    }

    /// Size of the desktop in points, which the captured pixels may exceed.
    pub(super) fn logical_desktop(&self, used: &mut Vec<String>) -> Option<(f64, f64)> {
        if let Some(&(_, _, width, height)) = self.displays().first() {
            return Some((width, height));
        }
        let program = self.which("osascript")?;
        let args = ["-e".to_owned(), OSA_GLOBAL_BOUNDS.to_owned()];
        let output = self.run(&program, &args, &[]).ok()?;
        used.push("osascript".to_owned());
        parse_bounds(&output.stdout).map(|(_, _, w, h)| (w, h))
    }
}

/// The parts of the capture showing Lumen, or `None` when the windows are unknown.
#[cfg(any(target_os = "macos", target_os = "linux", windows))]
fn own_areas(
    windows: Option<Vec<Listed>>,
    mapping: Mapping,
    width: u32,
    height: u32,
) -> Option<Vec<PixelRect>> {
    windows.map(|windows| {
        mask::areas(
            &windows,
            (mapping.origin_x, mapping.origin_y),
            (mapping.scale_x, mapping.scale_y),
            (width, height),
        )
    })
}
