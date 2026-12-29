//! Failure states. Empty and loading states live in [`super::states`].

use super::surfaces::Banner;
use crate::view::prelude::*;

/// The [`Banner`] for `lines` of failure text, announced as an alert when it appears. Returns
/// the box and its height.
pub(in crate::view) fn error_box(lines: &[String], width: f32) -> (El, f32) {
    Banner::unkeyed(&lines.join("\n"), width).plain()
}
