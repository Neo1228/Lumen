//! Trackpad pinch over a picture or a page.

use crate::state::State;
use lumen_framework::HitInfo;

/// Pass a pinch step on with the key and box of the element under the pointer.
pub(crate) fn on_pinch(state: &mut State, x: f32, y: f32, delta: f32, hit: Option<&HitInfo>) {
    let Some((key, rect)) = hit.and_then(|hit| Some((hit.key.as_deref()?, hit.rect))) else {
        return;
    };
    state.pinch_zoom((x, y), delta, key, (rect.x, rect.y, rect.w, rect.h));
}
