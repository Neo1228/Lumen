//! Full-size image viewer opened from a composer chip or a transcript attachment chip.
//! Escape closes it; Left/Right step through the images of the same message or draft.

use std::cell::RefCell;
use std::fs;
use std::sync::Arc;

use lumen_common::hash::sha256_hex;
use lumen_input::KeyInput;
use lumen_provider::MAX_IMAGE_BYTES;

use crate::State;
use crate::attachments::{ATTACHMENTS_DIR, decode_base64};

/// Where the lightbox images come from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum LightboxSource {
    /// The images staged in the composer.
    Pending,
    /// The stored images of one message, by content hash.
    Stored(Vec<(String, String)>),
}

/// One image of the open lightbox with its place in the set.
#[derive(Clone, Debug)]
pub struct LightboxView {
    pub name: String,
    pub bytes: Arc<[u8]>,
    /// Zero-based position and set size.
    pub position: (usize, usize),
    /// Scale over the fitted size (`1.0` = fitted).
    pub zoom: f32,
    /// Offset from the centre in pixels, applied while zoomed.
    pub pan: (f32, f32),
    /// Clockwise quarter turns (`0..=3`).
    pub quarter_turns: u8,
}

/// Position, name and bytes of the image on screen.
type LightboxCurrent = (usize, String, Arc<[u8]>);

/// Zoom step for `+` / `-` (`IMAGE_VIEWER_ZOOM_STEP`).
pub(crate) const LIGHTBOX_ZOOM_STEP: f32 = 1.25;
/// Zoom clamps around the fitted size.
pub(crate) const LIGHTBOX_ZOOM_MIN: f32 = 0.25;
pub(crate) const LIGHTBOX_ZOOM_MAX: f32 = 8.0;
/// Pixels one arrow key moves a zoomed picture.
pub(crate) const LIGHTBOX_PAN_STEP: f32 = 60.0;

#[derive(Debug, Default)]
pub(crate) struct LightboxState {
    open: Option<(LightboxSource, usize)>,
    /// Decoded bytes of the image on screen, keyed by its position.
    current: RefCell<Option<LightboxCurrent>>,
    /// Scale over the fitted size (1.0 = fitted).
    zoom: f32,
    /// Offset from the centre in pixels, applied only while zoomed.
    pan: (f32, f32),
    /// Clockwise quarter turns.
    quarter_turns: u8,
}

impl LightboxState {
    fn reset_view(&mut self) {
        self.zoom = 1.0;
        self.pan = (0.0, 0.0);
        self.quarter_turns = 0;
    }
}

impl State {
    /// Open staged composer image `index` full size.
    pub fn open_pending_image(&mut self, index: usize) {
        if index < self.composer.pending_images.len() {
            self.preview.lightbox.open = Some((LightboxSource::Pending, index));
            self.preview.lightbox.reset_view();
            *self.preview.lightbox.current.borrow_mut() = None;
        }
    }

    /// Open stored image `index` of a message whose images are `(name, sha256)` pairs.
    pub fn open_stored_image(&mut self, images: Vec<(String, String)>, index: usize) {
        if index < images.len() {
            self.preview.lightbox.open = Some((LightboxSource::Stored(images), index));
            self.preview.lightbox.reset_view();
            *self.preview.lightbox.current.borrow_mut() = None;
        }
    }

    pub fn close_image_lightbox(&mut self) {
        self.preview.lightbox.open = None;
        *self.preview.lightbox.current.borrow_mut() = None;
    }

    /// Re-read the current lightbox image after a failed decode or a changed file.
    pub fn retry_image_lightbox(&mut self) {
        *self.preview.lightbox.current.borrow_mut() = None;
    }

    /// Zoom the open lightbox by `factor`, clamped, keeping the pan bounded.
    pub fn zoom_image_lightbox(&mut self, factor: f32) {
        if !factor.is_finite() || factor <= 0.0 {
            return;
        }
        self.preview.lightbox.zoom =
            (self.preview.lightbox.zoom * factor).clamp(LIGHTBOX_ZOOM_MIN, LIGHTBOX_ZOOM_MAX);
        if self.preview.lightbox.zoom <= 1.0 {
            self.preview.lightbox.pan = (0.0, 0.0);
        }
    }

    /// Move a zoomed picture by `(dx, dy)` pixels; ignored at the fitted size.
    pub fn pan_image_lightbox(&mut self, dx: f32, dy: f32) {
        if self.preview.lightbox.zoom <= 1.0 {
            return;
        }
        self.preview.lightbox.pan.0 += dx;
        self.preview.lightbox.pan.1 += dy;
    }

    /// Turn the picture a quarter clockwise (right) or anticlockwise (left).
    pub fn rotate_image_lightbox(&mut self, clockwise: bool) {
        self.preview.lightbox.quarter_turns = if clockwise {
            (self.preview.lightbox.quarter_turns + 1) % 4
        } else {
            (self.preview.lightbox.quarter_turns + 3) % 4
        };
    }

    /// Fit the picture back to the view and clear its pan and rotation.
    pub fn fit_image_lightbox(&mut self) {
        self.preview.lightbox.reset_view();
    }

    #[must_use]
    pub fn image_lightbox_open(&self) -> bool {
        self.preview.lightbox.open.is_some()
    }

    /// Move to the next (`+1`) or previous (`-1`) image of the set, wrapping around.
    pub fn step_image_lightbox(&mut self, delta: isize) {
        let total = self.lightbox_total();
        if total < 2 {
            return;
        }
        if let Some((_, index)) = &mut self.preview.lightbox.open {
            *index = (*index as isize + delta).rem_euclid(total as isize) as usize;
        }
        self.preview.lightbox.reset_view();
        *self.preview.lightbox.current.borrow_mut() = None;
    }

    fn lightbox_total(&self) -> usize {
        match &self.preview.lightbox.open {
            Some((LightboxSource::Pending, _)) => self.composer.pending_images.len(),
            Some((LightboxSource::Stored(images), _)) => images.len(),
            None => 0,
        }
    }

    /// The image the lightbox shows (bytes decoded and verified once per position), or `None`
    /// when closed or the image can no longer be read.
    #[must_use]
    pub fn image_lightbox(&self) -> Option<LightboxView> {
        let (source, index) = self.preview.lightbox.open.as_ref()?;
        let total = self.lightbox_total();
        if *index >= total {
            return None;
        }
        if let Some((at, name, bytes)) = &*self.preview.lightbox.current.borrow()
            && at == index
        {
            return Some(LightboxView {
                name: name.clone(),
                bytes: Arc::clone(bytes),
                position: (*index, total),
                zoom: self.preview.lightbox.zoom,
                pan: self.preview.lightbox.pan,
                quarter_turns: self.preview.lightbox.quarter_turns,
            });
        }
        let (name, bytes) = match source {
            LightboxSource::Pending => {
                let image = self.composer.pending_images.get(*index)?;
                (image.name.clone(), decode_base64(&image.data)?)
            }
            LightboxSource::Stored(images) => {
                let (name, sha) = images.get(*index)?;
                if sha.len() != 64 || !sha.chars().all(|ch| ch.is_ascii_hexdigit()) {
                    return None;
                }
                let path = self.host.data_dir.join(ATTACHMENTS_DIR).join(sha);
                let meta = fs::metadata(&path).ok()?;
                if !meta.is_file() || meta.len() > MAX_IMAGE_BYTES as u64 {
                    return None;
                }
                let bytes = fs::read(&path).ok()?;
                if sha256_hex(&bytes) != *sha {
                    return None;
                }
                (name.clone(), bytes)
            }
        };
        let bytes: Arc<[u8]> = bytes.into();
        *self.preview.lightbox.current.borrow_mut() =
            Some((*index, name.clone(), Arc::clone(&bytes)));
        Some(LightboxView {
            name,
            bytes,
            position: (*index, total),
            zoom: self.preview.lightbox.zoom,
            pan: self.preview.lightbox.pan,
            quarter_turns: self.preview.lightbox.quarter_turns,
        })
    }

    /// Keys while the lightbox is open: Escape closes, Left/Right step; every other key is
    /// swallowed so the composer behind it stays untouched.
    pub(crate) fn lightbox_key(&mut self, key: &KeyInput) -> bool {
        if self.preview.lightbox.open.is_none() {
            return false;
        }
        let zoomed = self.preview.lightbox.zoom > 1.0 + 0.001;
        match key {
            KeyInput::Escape | KeyInput::Enter => self.close_image_lightbox(),
            KeyInput::Text(text) if text == "+" || text == "=" => {
                self.zoom_image_lightbox(LIGHTBOX_ZOOM_STEP)
            }
            KeyInput::Text(text) if text == "-" || text == "_" => {
                self.zoom_image_lightbox(1.0 / LIGHTBOX_ZOOM_STEP);
            }
            KeyInput::Text(text) if text == "0" => self.fit_image_lightbox(),
            KeyInput::Text(text) if text.eq_ignore_ascii_case("r") => {
                self.rotate_image_lightbox(true);
            }
            KeyInput::Left if zoomed => self.pan_image_lightbox(LIGHTBOX_PAN_STEP, 0.0),
            KeyInput::Right if zoomed => self.pan_image_lightbox(-LIGHTBOX_PAN_STEP, 0.0),
            KeyInput::Up if zoomed => self.pan_image_lightbox(0.0, LIGHTBOX_PAN_STEP),
            KeyInput::Down if zoomed => self.pan_image_lightbox(0.0, -LIGHTBOX_PAN_STEP),
            KeyInput::Left | KeyInput::Up => self.step_image_lightbox(-1),
            KeyInput::Right | KeyInput::Down => self.step_image_lightbox(1),
            _ => return false,
        }
        true
    }
}
