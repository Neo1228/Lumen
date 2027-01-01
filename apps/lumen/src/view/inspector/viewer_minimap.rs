//! Minimap beside the code: the file compressed into bars with the visible window over them.
//! Pressing a strip of the map scrolls the file to that part.

use crate::view::theme::{ALPHA_DIM, ALPHA_HOVER, ALPHA_PRESSED};
use std::cell::RefCell;
use std::rc::Rc;

use lumen_editor::minimap::{BarKind, MinimapBar, bars, viewport};

use crate::theme_tokens::fg_u8;
use crate::view::i18n::tr_args;
use crate::view::prelude::*;
use crate::view::theme::{TARGET_MIN, accent, divider};
use lumen_i18n::Arg;
use crate::view::theme::{SPACE_SM};

/// Width of the map.
pub(super) const MINIMAP_W: f32 = 64.0;
/// Horizontal inset of the bars inside the map.
const PAD_X: f32 = SPACE_SM;
/// Most press strips along the map's height; a short map has fewer so each stays a full target.
const STRIPS: usize = 20;
/// Tallest a bar is drawn.
const BAR_H: f32 = 2.0;

type BarCache = (u64, usize, Rc<[MinimapBar]>);

thread_local! {
    static CACHE: RefCell<Option<BarCache>> = const { RefCell::new(None) };
}

fn cached_bars(
    state: &State,
    lines: &lumen_core::textlines::TextLines,
    max_bars: usize,
) -> Rc<[MinimapBar]> {
    let identity = state.viewer_identity();
    CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        if let Some((known, count, found)) = cache.as_ref()
            && *known == identity
            && *count == max_bars
        {
            return Rc::clone(found);
        }
        let found: Rc<[MinimapBar]> = Rc::from(bars(lines, max_bars));
        *cache = Some((identity, max_bars, Rc::clone(&found)));
        found
    })
}

/// The map as an absolutely placed overlay at (`x`, `y`), `view_h` tall.
pub(super) fn minimap_overlay(
    state: &State,
    lines: &lumen_core::textlines::TextLines,
    (x, y): (f32, f32),
    view_h: f32,
    (first_row, visible_rows, total_rows): (usize, usize, usize),
) -> El {
    let max_bars = ((view_h / BAR_H) as usize).clamp(8, 400);
    let found = cached_bars(state, lines, max_bars);
    let slot = (view_h / max_bars.min(lines.len().max(1)) as f32).clamp(1.0, BAR_H * 2.0);
    let group = lines.len().div_ceil(max_bars).max(1);
    let inner_w = MINIMAP_W - PAD_X * 2.0;
    let mut map = col()
        .key("viewer.minimap")
        .role("group")
        .label(crate::view::i18n::tr("inspector.viewer.minimap"))
        .size(Size::Fixed(MINIMAP_W), Size::Fixed(view_h))
        .absolute(x, y)
        .border(divider(), 1.0)
        .clip();
    for bar in found.iter() {
        let top = (bar.line / group) as f32 * (view_h / lines.len().div_ceil(group).max(1) as f32);
        let color = match bar.kind {
            BarKind::Code => fg_u8(ALPHA_DIM),
            BarKind::Comment => fg_u8(ALPHA_PRESSED),
        };
        map = map.child(
            col()
                .size(
                    Size::Fixed((bar.length * inner_w).max(1.0)),
                    Size::Fixed((slot - 0.5).max(1.0)),
                )
                .absolute(PAD_X + bar.offset * inner_w, top)
                .fill(color),
        );
    }
    let (top, height) = viewport(total_rows, first_row, visible_rows);
    map = map.child(
        col()
            .key("viewer.minimap.window")
            .size(
                Size::Fixed(MINIMAP_W - 2.0),
                Size::Fixed((height * view_h).max(6.0)),
            )
            .absolute(1.0, top * view_h)
            .fill(fg_u8(ALPHA_HOVER))
            .border(accent().alpha(90), 1.0),
    );
    let strips = ((view_h / TARGET_MIN) as usize).clamp(1, STRIPS);
    let strip_h = view_h / strips as f32;
    for index in 0..strips {
        // Keys name one of the `STRIPS` positions the pointer dispatch maps back to a place.
        let slot = ((index as f32 + 0.5) / strips as f32 * STRIPS as f32) as usize;
        let fraction = (slot as f32 + 0.5) / STRIPS as f32;
        let percent = (fraction * 100.0).round() as usize;
        map = map.child(
            crate::view::widgets::press::Pressable::new(
                format!("viewer.minimap.{slot}"),
                tr_args(
                    "inspector.viewer.minimap_jump",
                    &[("percent", Arg::Usize(percent))],
                ),
            )
            .build(
                row()
                    .size(Size::Fixed(MINIMAP_W), Size::Fixed(strip_h))
                    .absolute(0.0, index as f32 * strip_h),
                move |s: &mut State| s.minimap_jump(fraction),
            ),
        );
    }
    map
}
