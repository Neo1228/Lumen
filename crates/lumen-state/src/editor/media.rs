//! Image previews: decoding (JPEG, GIF, WebP and PNG/APNG in-tree) with animation playback,
//! zoom, pan, rotation, transparency checkerboard and clipboard copy.

use std::cell::{Cell, RefCell};
use std::sync::Arc;
#[cfg(any(target_os = "macos", target_os = "windows"))]
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use lumen_editor::image_decode::{self, Animation, LoopCount};
use lumen_editor::image_decode::info::{ImageInfo, format_for_path, image_metadata};

use crate::State;
use crate::status::StatusMessage;
use lumen_i18n::Arg;

const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

/// Smallest zoom factor (5%): the picture is a thumbnail, the pane is still readable.
pub const MIN_IMAGE_ZOOM: f32 = 0.05;
/// Largest zoom factor (1600%): individual pixels are inspectable.
pub const MAX_IMAGE_ZOOM: f32 = 16.0;
/// Shortest frame display time used by playback, so zero-delay frames do not spin the loop.
pub(crate) const MIN_FRAME_MS: f32 = 20.0;

/// How the image is scaled inside the viewer pane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ImageZoom {
    /// Fit the whole picture inside the pane (never enlarged past 100%).
    Fit,
    /// One image pixel per logical pixel.
    Actual,
    /// Explicit zoom factor (1.0 = 100%).
    Custom(f32),
}

/// One composited animation frame from the embedded animation decoder.
type AnimCache = (u64, usize, u64, Option<Arc<Animation>>);

thread_local! {
    /// Last decoded animation (or the absence of one), keyed by viewer revision, buffer
    /// address and length so repaints and size probes do not decode again.
    static VIEWER_ANIM: RefCell<Option<AnimCache>> = const { RefCell::new(None) };
}

/// Viewer image controls and playback state, reset whenever the open image changes.
#[derive(Debug)]
pub struct ImageView {
    /// Viewer revision the state below belongs to; `None` until an image is shown.
    image_id: Option<u64>,
    zoom: ImageZoom,
    /// Clockwise rotation in quarter turns (0..=3).
    rotation: u8,
    checker: bool,
    pub(crate) pan: (f32, f32),
    /// Current animation frame index.
    frame: usize,
    playing: bool,
    /// Completed plays so far (for finite loop counts).
    loops_done: u32,
    /// Time spent in the current frame.
    elapsed_ms: f32,
    last_tick: Option<Instant>,
    /// Fit scale computed by the view on the last paint (used to start wheel zoom from Fit).
    pub(crate) last_fit: Cell<f32>,
    /// The pan the view last painted (the stored one held inside the picture).
    pub(crate) shown_pan: Cell<(f32, f32)>,
    /// Pan drag start: pointer position and the pan offset when the drag began.
    drag: Option<(f32, f32, f32, f32)>,
    /// Path the controls above belong to.
    path: String,
    /// Controls left behind by images shown earlier (oldest first), restored when one returns.
    remembered: Vec<(String, ImageControls)>,
}

/// The user-set part of an image view: kept per file across tab switches and reloads.
#[derive(Clone, Copy, Debug, PartialEq)]
struct ImageControls {
    zoom: ImageZoom,
    rotation: u8,
    checker: bool,
    pan: (f32, f32),
}

/// Images whose view controls are remembered.
const REMEMBERED_IMAGES: usize = 24;

impl Default for ImageView {
    fn default() -> Self {
        Self {
            image_id: None,
            zoom: ImageZoom::Fit,
            rotation: 0,
            checker: true,
            pan: (0.0, 0.0),
            frame: 0,
            playing: false,
            loops_done: 0,
            elapsed_ms: 0.0,
            last_tick: None,
            last_fit: Cell::new(1.0),
            shown_pan: Cell::new((0.0, 0.0)),
            drag: None,
            path: String::new(),
            remembered: Vec::new(),
        }
    }
}

impl ImageView {
    /// Show another image: keep the outgoing file's controls and restore the incoming file's.
    fn reset(&mut self, id: Option<u64>, path: &str) {
        let fit = self.last_fit.get();
        let mut remembered = std::mem::take(&mut self.remembered);
        if self.image_id.is_some() && !self.path.is_empty() {
            let controls = ImageControls {
                zoom: self.zoom,
                rotation: self.rotation,
                checker: self.checker,
                pan: self.pan,
            };
            remembered.retain(|(known, _)| *known != self.path);
            remembered.push((std::mem::take(&mut self.path), controls));
            if remembered.len() > REMEMBERED_IMAGES {
                remembered.remove(0);
            }
        }
        *self = Self {
            image_id: id,
            path: path.to_owned(),
            ..Self::default()
        };
        if let Some((_, controls)) = remembered.iter().find(|(known, _)| known == path) {
            self.zoom = controls.zoom;
            self.rotation = controls.rotation;
            self.checker = controls.checker;
            self.pan = controls.pan;
        }
        self.remembered = remembered;
        self.last_fit.set(fit);
    }
}

/// Content fingerprint of an image buffer (head, tail and length) so recycled allocations with
/// the same length never reuse a stale cached decode.
fn buffer_fingerprint(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 1_469_598_103_934_665_603;
    let mut push = |byte: u8| {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(1_099_511_628_211);
    };
    let head = bytes.len().min(64);
    for byte in &bytes[..head] {
        push(*byte);
    }
    let tail = bytes.len().saturating_sub(64).max(head);
    for byte in &bytes[tail..] {
        push(*byte);
    }
    hash ^ (bytes.len() as u64)
}

/// Read-only snapshot of the image view controls for layout code.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ImageViewSnapshot {
    pub zoom: ImageZoom,
    pub rotation: u8,
    pub checker: bool,
    pub pan: (f32, f32),
    pub frame: usize,
    pub playing: bool,
}

impl Default for ImageViewSnapshot {
    fn default() -> Self {
        Self {
            zoom: ImageZoom::Fit,
            rotation: 0,
            checker: true,
            pan: (0.0, 0.0),
            frame: 0,
            playing: false,
        }
    }
}

pub(crate) type ImageInfoEntry = (String, u64, Option<ImageInfo>);

impl State {
    /// True when the open file's image bytes are a PNG (decoded by the PNG decoder).
    pub fn viewer_image_is_png(&self) -> bool {
        self.preview
            .viewer
            .as_ref()
            .and_then(|viewer| viewer.image_png.as_deref())
            .is_some_and(|bytes| bytes.starts_with(PNG_SIGNATURE))
    }

    /// Header metadata of the open image when it is not a PNG (JPEG, GIF or WebP).
    pub fn viewer_image_info(&self) -> Option<ImageInfo> {
        let viewer = self.preview.viewer.as_ref()?;
        let bytes = viewer.image_png.as_deref()?;
        if bytes.starts_with(PNG_SIGNATURE) {
            return None;
        }
        let mut cache = self.code.tools.image_info.borrow_mut();
        if let Some((path, rev, info)) = cache.as_ref()
            && *path == viewer.path
            && *rev == viewer.rev
        {
            return *info;
        }
        let info = image_metadata(bytes).or_else(|| format_for_path(&viewer.path));
        *cache = Some((viewer.path.clone(), viewer.rev, info));
        info
    }

    /// One-line image description for the viewer header note.
    pub fn viewer_image_note(&self) -> Option<String> {
        self.preview.viewer.as_ref()?;
        let frames = self.viewer_image_animation().map(|anim| anim.frame_count());
        let lang = self.lang();
        let mut parts = Vec::new();
        let info = if self.viewer_image_is_png() {
            None
        } else {
            Some(self.viewer_image_info()?)
        };
        let format = info.as_ref().map_or("PNG", |info| info.format);
        parts.push(lumen_i18n::text_args(
            lang,
            "viewer_note.image",
            &[("format", Arg::Str(format))],
        ));
        if let Some((w, h)) = self.viewer_image_dimensions() {
            parts.push(format!("{w}×{h}"));
        }
        let detail = info.as_ref().and_then(|info| info.detail);
        if let Some(detail) = detail.filter(|&detail| detail != "animated") {
            let id = format!("viewer_note.detail.{}", detail.replace(' ', "_"));
            parts.push(lumen_i18n::text(lang, &id));
        }
        if let Some(count) = frames.filter(|&n| n > 1) {
            parts.push(lumen_i18n::text(lang, "viewer_note.animated"));
            parts.push(lumen_i18n::text_args(
                lang,
                "viewer_note.frames",
                &[("count", Arg::Usize(count))],
            ));
        }
        if let Some(anim) = self.viewer_image_animation() {
            match anim.loop_count {
                LoopCount::Infinite => {
                    parts.push(lumen_i18n::text(lang, "viewer_note.loop"));
                }
                LoopCount::Times(1) => {}
                LoopCount::Times(n) => parts.push(lumen_i18n::text_args(
                    lang,
                    "viewer_note.loops",
                    &[("count", Arg::Usize(n as usize))],
                )),
            }
        }
        Some(parts.join(" · "))
    }

    /// Decode JPEG, GIF, WebP or PNG bytes for the viewer preview: `(width, height, RGBA8)`.
    /// Animated files return their first composited frame.
    #[must_use]
    pub fn decode_viewer_image(&self, bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
        let decoded = image_decode::decode_image(bytes).ok()??;
        Some((decoded.width, decoded.height, decoded.rgba))
    }

    /// Pixel dimensions of the open image, read from the header or the decoded animation.
    pub fn viewer_image_dimensions(&self) -> Option<(u32, u32)> {
        let viewer = self.preview.viewer.as_ref()?;
        let bytes = viewer.image_png.as_deref()?;
        if let Some(anim) = self.viewer_image_animation() {
            return Some((anim.width, anim.height));
        }
        image_metadata(bytes)
            .and_then(|info| Some((info.width?, info.height?)))
            .or_else(|| {
                image_decode::decode_image(bytes)
                    .ok()
                    .flatten()
                    .map(|i| (i.width, i.height))
            })
    }

    /// Decoded animation of the open image, or `None` for still images. Cached per viewer
    /// revision, buffer address and length.
    #[must_use]
    pub fn viewer_image_animation(&self) -> Option<Arc<Animation>> {
        let viewer = self.preview.viewer.as_ref()?;
        let bytes = viewer.image_png.as_deref()?;
        let fingerprint = buffer_fingerprint(bytes);
        let key = (viewer.rev, bytes.len(), fingerprint);
        let cached = VIEWER_ANIM.with(|cache| {
            cache
                .borrow()
                .as_ref()
                .filter(|(rev, len, fp, _)| (*rev, *len, *fp) == key)
                .map(|(_, _, _, anim)| anim.clone())
        });
        if let Some(anim) = cached {
            return anim;
        }
        // Only GIF, WebP and PNG can carry frames; avoid decoding still JPEGs here.
        let anim = if bytes.starts_with(b"GIF87a")
            || bytes.starts_with(b"GIF89a")
            || bytes.starts_with(PNG_SIGNATURE)
            || (bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP")
        {
            image_decode::decode_animation(bytes)
                .ok()
                .flatten()
                .map(Arc::new)
        } else {
            None
        };
        VIEWER_ANIM.with(|cache| {
            *cache.borrow_mut() = Some((key.0, key.1, key.2, anim.clone()));
        });
        anim
    }

    /// Number of frames of the open image (1 for a still image, 0 when nothing is open).
    pub fn viewer_image_frame_count(&self) -> usize {
        if let Some(anim) = self.viewer_image_animation() {
            anim.frame_count().max(1)
        } else if self
            .preview
            .viewer
            .as_ref()
            .and_then(|v| v.image_png.as_ref())
            .is_some()
        {
            1
        } else {
            0
        }
    }

    /// Pixels of one decoded frame (unrotated, straight RGBA8): `(width, height, rgba)`.
    pub fn viewer_image_frame_rgba(&self, frame: usize) -> Option<(u32, u32, Vec<u8>)> {
        let viewer = self.preview.viewer.as_ref()?;
        let bytes = viewer.image_png.as_deref()?;
        if let Some(anim) = self.viewer_image_animation() {
            let index = frame.min(anim.frame_count().saturating_sub(1));
            let data = anim.frames.get(index)?;
            return Some((anim.width, anim.height, data.rgba.clone()));
        }
        let decoded = image_decode::decode_image(bytes).ok()??;
        Some((decoded.width, decoded.height, decoded.rgba))
    }

    /// The current viewer revision when an image is open.
    fn current_image_id(&self) -> Option<u64> {
        self.preview
            .viewer
            .as_ref()
            .filter(|viewer| viewer.image_png.is_some())
            .map(|viewer| viewer.rev)
    }

    /// Reset the image controls when the open viewer content changed.
    pub(crate) fn image_view_sync(&mut self) {
        let current = self.current_image_id();
        if self.preview.image_view.image_id == current {
            return;
        }
        let animated = self
            .viewer_image_animation()
            .is_some_and(|anim| anim.is_animated());
        let path = self
            .preview
            .viewer
            .as_ref()
            .map(|viewer| viewer.path.clone())
            .unwrap_or_default();
        self.preview.image_view.reset(current, &path);
        let reduce = self.reduce_motion_effective();
        self.preview.image_view.playing = animated && !reduce;
    }

    /// Snapshot of the image controls; defaults when the viewer changed but no action ran yet.
    pub fn image_view(&self) -> ImageViewSnapshot {
        if self.preview.image_view.image_id != self.current_image_id() {
            return ImageViewSnapshot::default();
        }
        ImageViewSnapshot {
            zoom: self.preview.image_view.zoom,
            rotation: self.preview.image_view.rotation,
            checker: self.preview.image_view.checker,
            pan: self.preview.image_view.pan,
            frame: self.preview.image_view.frame,
            playing: self.preview.image_view.playing,
        }
    }

    /// Current effective scale (1.0 = 100%).
    pub fn image_effective_scale(&self) -> f32 {
        match self.preview.image_view.zoom {
            ImageZoom::Fit => self
                .preview
                .image_view
                .last_fit
                .get()
                .clamp(MIN_IMAGE_ZOOM, MAX_IMAGE_ZOOM),
            ImageZoom::Actual => 1.0,
            ImageZoom::Custom(scale) => scale.clamp(MIN_IMAGE_ZOOM, MAX_IMAGE_ZOOM),
        }
    }

    /// Fit the image to the pane.
    pub fn image_zoom_fit(&mut self) {
        self.image_view_sync();
        self.preview.image_view.zoom = ImageZoom::Fit;
        self.preview.image_view.pan = (0.0, 0.0);
        self.preview.image_view.drag = None;
    }

    /// Show the image at 100% (one image pixel per logical pixel).
    pub fn image_zoom_actual(&mut self) {
        self.image_view_sync();
        self.preview.image_view.zoom = ImageZoom::Actual;
        self.preview.image_view.pan = (0.0, 0.0);
        self.preview.image_view.drag = None;
    }

    /// Multiply the current scale by `factor` (clamped to the zoom range).
    pub fn image_zoom_by(&mut self, factor: f32) -> bool {
        if !factor.is_finite() || factor <= 0.0 {
            return false;
        }
        self.image_view_sync();
        let base = self.image_effective_scale();
        let next = (base * factor).clamp(MIN_IMAGE_ZOOM, MAX_IMAGE_ZOOM);
        if (next - base).abs() < 1e-4
            && matches!(self.preview.image_view.zoom, ImageZoom::Custom(_))
        {
            return false;
        }
        self.preview.image_view.zoom = ImageZoom::Custom(next);
        // Keep the pan proportional to the zoom change so the same area stays in view.
        let ratio = next / base.max(1e-6);
        let pan = self.preview.image_view.pan;
        self.preview.image_view.pan = (pan.0 * ratio, pan.1 * ratio);
        true
    }

    /// Zoom in one step (125%).
    pub fn image_zoom_in(&mut self) -> bool {
        self.image_zoom_by(1.25)
    }

    /// Zoom out one step (80%).
    pub fn image_zoom_out(&mut self) -> bool {
        self.image_zoom_by(0.8)
    }

    /// Wheel/trackpad zoom: negative `delta` (wheel up) zooms in. Returns true when it changed.
    pub fn image_wheel_zoom(&mut self, delta: f32) -> bool {
        if !delta.is_finite() || delta == 0.0 {
            return false;
        }
        let clamped = delta.clamp(-240.0, 240.0);
        self.image_zoom_by((-clamped * 0.0025).exp())
    }

    /// Wheel over the image pane while an image is shown zooms instead of scrolling.
    pub(crate) fn image_wheel_at(&mut self, x: f32, y: f32, delta: f32) -> bool {
        let _ = (x, y);
        if self
            .preview
            .viewer
            .as_ref()
            .and_then(|viewer| viewer.image_png.as_ref())
            .is_none()
        {
            return false;
        }
        self.image_wheel_zoom(delta)
    }

    /// Toggle the transparency checkerboard behind the picture.
    pub fn image_toggle_checker(&mut self) -> bool {
        self.image_view_sync();
        self.preview.image_view.checker = !self.preview.image_view.checker;
        self.preview.image_view.checker
    }

    /// Rotate the picture 90 degrees clockwise.
    pub fn image_rotate(&mut self) -> bool {
        self.image_view_sync();
        self.preview.image_view.rotation = (self.preview.image_view.rotation + 1) % 4;
        self.preview.image_view.pan = (0.0, 0.0);
        true
    }

    /// Start a pan drag at logical pointer `(x, y)`.
    pub fn image_pan_start(&mut self, x: f32, y: f32) -> bool {
        self.image_view_sync();
        if self.current_image_id().is_none() {
            return false;
        }
        let pan = self.preview.image_view.pan;
        self.preview.image_view.drag = Some((x, y, pan.0, pan.1));
        true
    }

    /// Update the pan drag. Returns true when the offset changed.
    pub fn image_pan_move(&mut self, x: f32, y: f32) -> bool {
        let Some((sx, sy, px, py)) = self.preview.image_view.drag else {
            return false;
        };
        let next = (px + (x - sx), py + (y - sy));
        if (next.0 - self.preview.image_view.pan.0).abs() < 0.01
            && (next.1 - self.preview.image_view.pan.1).abs() < 0.01
        {
            return false;
        }
        self.preview.image_view.pan = next;
        true
    }

    /// End the pan drag.
    pub fn image_pan_end(&mut self) -> bool {
        self.preview.image_view.drag.take().is_some()
    }

    /// True while a pan drag is in progress.
    pub fn image_panning(&self) -> bool {
        self.preview.image_view.drag.is_some()
    }

    /// Step the animation by `delta` frames (wraps), pausing playback.
    pub fn image_frame_step(&mut self, delta: i32) -> bool {
        self.image_view_sync();
        let count = self.viewer_image_frame_count();
        if count <= 1 {
            return false;
        }
        let current = self.preview.image_view.frame % count;
        let next = (current as i64 + i64::from(delta)).rem_euclid(count as i64) as usize;
        self.preview.image_view.frame = next;
        self.preview.image_view.playing = false;
        self.preview.image_view.elapsed_ms = 0.0;
        self.preview.image_view.loops_done = 0;
        self.preview.image_view.last_tick = None;
        true
    }

    /// Play or pause the animation. Restarts from the first frame when a finite play finished.
    pub fn image_frame_toggle_play(&mut self) -> bool {
        self.image_view_sync();
        let Some(anim) = self.viewer_image_animation() else {
            return false;
        };
        if !anim.is_animated() {
            return false;
        }
        if self.preview.image_view.playing {
            self.preview.image_view.playing = false;
            self.preview.image_view.last_tick = None;
        } else {
            let at_end = matches!(anim.loop_count, LoopCount::Times(n) if self.preview.image_view.loops_done >= n.max(1));
            if at_end {
                self.preview.image_view.frame = 0;
                self.preview.image_view.loops_done = 0;
            }
            self.preview.image_view.playing = true;
            self.preview.image_view.elapsed_ms = 0.0;
            self.preview.image_view.last_tick = Some(Instant::now());
        }
        true
    }

    /// True when an animation is open and playing (the host keeps frames coming).
    pub fn image_animation_playing(&self) -> bool {
        if !self.preview.image_view.playing
            || self.preview.image_view.image_id != self.current_image_id()
        {
            return false;
        }
        self.viewer_image_animation()
            .is_some_and(|anim| anim.is_animated())
    }

    /// Advance playback by `dt_ms` of wall time. Returns true when the visible frame changed.
    pub fn image_animation_advance(&mut self, dt_ms: f32) -> bool {
        if !dt_ms.is_finite() || dt_ms <= 0.0 || !self.image_animation_playing() {
            return false;
        }
        let (Some(anim), count) = (
            self.viewer_image_animation(),
            self.viewer_image_frame_count(),
        ) else {
            return false;
        };
        if count <= 1 {
            return false;
        }
        let delays: Vec<u32> = anim.frames.iter().map(|frame| frame.delay_ms).collect();
        let loops = anim.loop_count;
        let mut changed = false;
        self.preview.image_view.elapsed_ms += dt_ms.min(60_000.0);
        let mut guard = 0usize;
        loop {
            guard += 1;
            if guard > 1024 || !self.preview.image_view.playing {
                break;
            }
            let index = self
                .preview
                .image_view
                .frame
                .min(delays.len().saturating_sub(1));
            let delay = delays
                .get(index)
                .copied()
                .unwrap_or(100)
                .max(MIN_FRAME_MS as u32) as f32;
            if self.preview.image_view.elapsed_ms < delay {
                break;
            }
            self.preview.image_view.elapsed_ms -= delay;
            if index + 1 < delays.len() {
                self.preview.image_view.frame = index + 1;
                changed = true;
                continue;
            }
            match loops {
                LoopCount::Infinite => {
                    self.preview.image_view.frame = 0;
                    changed = true;
                }
                LoopCount::Times(n) => {
                    self.preview.image_view.loops_done += 1;
                    if self.preview.image_view.loops_done >= n.max(1) {
                        self.preview.image_view.playing = false;
                        self.preview.image_view.elapsed_ms = 0.0;
                        self.preview.image_view.last_tick = None;
                        self.preview.image_view.frame = delays.len().saturating_sub(1);
                        changed = true;
                        break;
                    }
                    self.preview.image_view.frame = 0;
                    changed = true;
                }
            }
        }
        if changed {
            self.mark_dirty();
        }
        changed
    }

    /// Tick playback from the clock; called from [`State::tick`] while playing.
    pub(crate) fn image_animation_tick(&mut self) -> bool {
        self.image_view_sync();
        if !self.image_animation_playing() {
            self.preview.image_view.last_tick = None;
            return false;
        }
        let now = Instant::now();
        let dt = self
            .preview
            .image_view
            .last_tick
            .map_or(0.0, |last| now.duration_since(last).as_secs_f32() * 1000.0);
        self.preview.image_view.last_tick = Some(now);
        if dt < 1.0 {
            return false;
        }
        self.image_animation_advance(dt)
    }

    /// Rotated pixels of the current frame for display or copy: `(width, height, rgba)`.
    pub fn viewer_image_display_rgba(&self) -> Option<(u32, u32, Vec<u8>)> {
        let (width, height, rgba) = self.viewer_image_frame_rgba(self.image_view().frame)?;
        let rotation = self.image_view().rotation;
        Some(image_decode::anim::rotate_rgba(
            &rgba, width, height, rotation,
        ))
    }

    /// Copy the currently displayed frame (rotated, upright) to the system clipboard as PNG.
    /// Returns false when no image is open. The PNG encode and the clipboard helper (`osascript`,
    /// PowerShell, `wl-copy`) run on a worker; the outcome is reported when it lands.
    pub fn copy_viewer_image(&mut self) -> bool {
        self.image_view_sync();
        let Some((width, height, rgba)) = self.viewer_image_display_rgba() else {
            self.status = StatusMessage::error(lumen_i18n::tr("state.msg.image_copy_failed"));
            return false;
        };
        self.spawn_task(
            "copy image",
            move || {
                image_decode::encode_png(width, height, &rgba)
                    .is_some_and(|png| write_image_to_clipboard(&png))
            },
            |state, copied| {
                state.status = if copied {
                    StatusMessage::success(lumen_i18n::tr("state.msg.image_copied"))
                } else {
                    StatusMessage::error(lumen_i18n::tr("state.msg.image_copy_failed"))
                };
            },
        );
        true
    }
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

/// Write encoded PNG bytes to the system clipboard.
fn write_image_to_clipboard(png: &[u8]) -> bool {
    platform_copy(png)
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn temp_png_path() -> std::path::PathBuf {
    let seq = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("lumen-image-{}-{seq}.png", std::process::id()))
}

#[cfg(target_os = "macos")]
fn platform_copy(png: &[u8]) -> bool {
    const SCRIPT: &str = "on run argv\n\
set the clipboard to (read (POSIX file (item 1 of argv)) as «class PNGf»)\n\
end run";
    let path = temp_png_path();
    if std::fs::write(&path, png).is_err() {
        return false;
    }
    let status = lumen_common::proc::command(lumen_common::host::program("osascript"))
        .arg("-e")
        .arg(SCRIPT)
        .arg(&path)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
    let _ = std::fs::remove_file(&path);
    status.is_ok_and(|status| status.success())
}

#[cfg(target_os = "linux")]
fn platform_copy(png: &[u8]) -> bool {
    use std::io::Write as _;
    use std::process::Stdio;
    let feed = |program: &str, args: &[&str]| -> Option<bool> {
        let Ok(mut child) = lumen_common::proc::command(lumen_common::host::program(program))
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        else {
            return None;
        };
        if let Some(mut stdin) = child.stdin.take()
            && stdin.write_all(png).is_err()
        {
            let _ = child.wait();
            return Some(false);
        }
        Some(child.wait().is_ok_and(|status| status.success()))
    };
    feed("wl-copy", &["--type", "image/png"])
        .or_else(|| {
            feed(
                "xclip",
                &["-selection", "clipboard", "-t", "image/png", "-i"],
            )
        })
        .unwrap_or(false)
}

#[cfg(target_os = "windows")]
fn platform_copy(png: &[u8]) -> bool {
    const SCRIPT: &str = "Add-Type -AssemblyName System.Windows.Forms; \
Add-Type -AssemblyName System.Drawing; \
$img = [System.Drawing.Image]::FromFile($env:LUMEN_CLIP_IMG); \
[System.Windows.Forms.Clipboard]::SetImage($img); \
$img.Dispose()";
    let path = temp_png_path();
    if std::fs::write(&path, png).is_err() {
        return false;
    }
    let status = lumen_common::proc::command(lumen_common::host::program("powershell"))
        .args(["-NoProfile", "-NonInteractive", "-STA", "-Command", SCRIPT])
        .env("LUMEN_CLIP_IMG", &path)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
    let _ = std::fs::remove_file(&path);
    status.is_ok_and(|status| status.success())
}

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
fn platform_copy(_png: &[u8]) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn view_controls_return_with_their_file() {
        let mut view = ImageView::default();
        view.reset(Some(1), "a.png");
        view.zoom = ImageZoom::Custom(2.0);
        view.pan = (5.0, 6.0);
        view.reset(Some(2), "b.png");
        assert_eq!(view.zoom, ImageZoom::Fit, "a new file starts fitted");
        view.checker = false;
        view.reset(Some(3), "a.png");
        assert_eq!(view.zoom, ImageZoom::Custom(2.0));
        assert_eq!(view.pan, (5.0, 6.0));
        view.reset(Some(4), "b.png");
        assert!(!view.checker);
        for index in 0..(REMEMBERED_IMAGES + 5) {
            view.reset(Some(10 + index as u64), &format!("{index}.png"));
        }
        assert!(view.remembered.len() <= REMEMBERED_IMAGES);
    }
}
