//! Trackpad pinch: the gesture reaches the app with what lies under the pointer.

use lumen_ui::{HitInfo, Runtime};

/// What an app does with a pinch: pointer position, magnification step (0.1 is a tenth
/// larger) and the element under the pointer.
pub type PinchHandler<S> = fn(&mut S, f32, f32, f32, Option<&HitInfo>);

/// Hand one pinch step at (`x`, `y`) to `on_pinch`; the window and tests both come here.
pub fn pinch<S: 'static>(
    runtime: &mut Runtime<S>,
    x: f32,
    y: f32,
    delta: f32,
    on_pinch: PinchHandler<S>,
) {
    let mut hit = runtime.hit_at(x, y);
    if let Some(info) = &mut hit
        && let Some(target) = runtime
            .scene()
            .hits
            .iter()
            .rev()
            .find(|target| target.key.as_deref() == info.key.as_deref())
    {
        // A picture or page larger than its pane: the whole box, not the part in view.
        info.rect = target.shape;
    }
    on_pinch(runtime.state_mut(), x, y, delta, hit.as_ref());
}
