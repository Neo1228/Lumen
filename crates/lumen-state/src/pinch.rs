//! Trackpad pinch: zoom the picture or page under the pointer, inside the same limits as the
//! viewer's zoom keys and buttons.

use crate::State;

/// Largest change one gesture step may ask for.
const STEP_MIN: f32 = 0.5;
const STEP_MAX: f32 = 2.0;

impl State {
    /// Fit scale the view last computed; callers start wheel zoom from it while in Fit mode.
    pub fn image_note_fit(&self, fit: f32) {
        if fit.is_finite() && fit > 0.0 {
            self.preview.image_view.last_fit.set(fit);
        }
    }

    /// The pan to paint: the stored one held within `max` to each side, so the picture does
    /// not leave its pane. Kept, because a pinch zooms from what is on screen.
    pub fn image_painted_pan(&self, max: (f32, f32)) -> (f32, f32) {
        let pan = self.preview.image_view.pan;
        let shown = (pan.0.clamp(-max.0, max.0), pan.1.clamp(-max.1, max.1));
        self.preview.image_view.shown_pan.set(shown);
        shown
    }

    /// One pinch step at `point` over the element `key` whose box is `rect`; `delta` is the
    /// magnification change (0.1 is a tenth larger). Anywhere else the gesture does nothing.
    pub fn pinch_zoom(
        &mut self,
        point: (f32, f32),
        delta: f32,
        key: &str,
        rect: (f32, f32, f32, f32),
    ) {
        if !delta.is_finite() || delta == 0.0 {
            return;
        }
        let factor = (1.0 + delta).clamp(STEP_MIN, STEP_MAX);
        let centre = (rect.0 + rect.2 * 0.5, rect.1 + rect.3 * 0.5);
        if key.starts_with("viewer.image.") {
            // The canvas holds the picture off centre by the pan; its layers are the picture.
            let shown = self.preview.image_view.shown_pan.get();
            let picture = if key == "viewer.image.canvas" {
                (centre.0 + shown.0, centre.1 + shown.1)
            } else {
                centre
            };
            let before = self.image_effective_scale();
            if self.image_zoom_by(factor) {
                let grow = 1.0 - self.image_effective_scale() / before;
                self.preview.image_view.pan = (
                    shown.0 + (point.0 - picture.0) * grow,
                    shown.1 + (point.1 - picture.1) * grow,
                );
            }
        } else if key.starts_with("viewer.svg.") {
            // A drawing has no pan: it zooms where it is laid out.
            self.image_zoom_by(factor);
        } else if key.starts_with("viewer.pdf.") {
            self.pdf_pinch(point.1, factor, rect.1);
        } else if key.starts_with("lightbox.") {
            self.zoom_image_lightbox(factor);
        }
    }
}
