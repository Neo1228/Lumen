#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "tests assert by unwrapping"
)]

use crate::el::{El, col, row};
use crate::geometry::{Color, Edges, Rect, Size};
use crate::runtime::{Cx, Env, Runtime, ScrollKey};
use crate::scene::build_scene;
use crate::scroll::{RoundedClip, ScrollbarStyle, thumb_span};

#[derive(Default)]
struct St {
    pressed: u32,
}

fn runtime(view: fn(&St, &mut Cx<St>) -> El, w: f32, h: f32) -> Runtime<St> {
    let mut rt = Runtime::new(St::default(), view, (w, h), Env::default());
    rt.frame(0.0);
    rt
}

/// 100x40 scroller at (10, 10) with a 300 px wide content row.
fn simple_view(_: &St, _: &mut Cx<St>) -> El {
    col().w_full().h_full().padding(Edges::all(10.0)).child(
        row()
            .key("code")
            .scroll_x()
            .size_px(100.0, 40.0)
            .scroll_content_width(300.0)
            .child(El::spacer().key("wide").size_px(300.0, 20.0)),
    )
}

/// Wrap `el` in a viewport-sized column so it keeps its own size.
fn outer(el: El) -> El {
    col().w_full().h_full().child(el)
}

fn wide_x(rt: &Runtime<St>) -> f32 {
    rt.presented("wide").map_or(f32::NAN, |r| r.x)
}

mod clip;
mod offsets;
mod overlays;
mod thumb;
