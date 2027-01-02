//! The page and dialog frames: the widths, paddings and marks every page and dialog
//! takes. The rules and their sources are in `docs/design/frames.md`.

use crate::view::prelude::*;
use crate::view::theme::{
    FS_TITLE, LINE_H_TITLE, SPACE_2XS, SPACE_3XL, SPACE_LG, SPACE_MD, SPACE_XL, edges, fg_text,
};
use lumen_framework::AccessInfo;

/// Space kept between a dialog panel and the window edge.
pub(in crate::view) const DIALOG_EDGE: f32 = SPACE_3XL;
/// Outer padding of a page, and the narrow step below [`PAGE_NARROW_W`].
pub(in crate::view) const PAGE_PAD: f32 = SPACE_3XL;
pub(in crate::view) const PAGE_PAD_NARROW: f32 = SPACE_LG;
/// A page narrower than this takes the narrow padding.
pub(in crate::view) const PAGE_NARROW_W: f32 = 520.0;
/// Offset of the close button from the panel's top and right edges: it centres on the title line.
pub(in crate::view) const CLOSE_TOP: f32 = SPACE_3XL - SPACE_2XS;
pub(in crate::view) const CLOSE_RIGHT: f32 = SPACE_LG;

/// Height of the header of a dialog that runs its body to the panel's edges: the title
/// sits where a padded panel puts it, with the body gap below.
pub(in crate::view) const HEADER_H: f32 = SPACE_3XL + LINE_H_TITLE + SPACE_XL;
/// Height of a header whose title carries a subtitle line.
pub(in crate::view) const SUBTITLE_HEADER_H: f32 = 80.0;
/// The footer's right inset, from the panel's outer edge; the sweep holds every footer to it.
#[cfg(test)]
pub(in crate::view) const FOOTER_INSET: f32 = SPACE_3XL;
/// Size of the close button.
pub(in crate::view) const CLOSE_SIZE: f32 = 28.0;

/// Padding of that header: the title 24 from the left and top, the close button 12 from
/// the right edge, its centre on the title's.
pub(in crate::view) fn header_pad() -> Edges {
    edges(SPACE_3XL, CLOSE_TOP, CLOSE_RIGHT, SPACE_LG + SPACE_2XS)
}

/// The header of a dialog whose body runs to the panel's edges: title and close button.
pub(in crate::view) fn header(panel_w: f32, title: &str, close: El) -> El {
    let words = El::text(title.to_owned(), FS_TITLE, fg_text())
        .semibold()
        .key("frame.title")
        .size(Size::Grow(1.0), Size::Fixed(LINE_H_TITLE));
    row()
        .size(Size::Fixed(panel_w), Size::Fixed(HEADER_H))
        .padding(header_pad())
        .align(Align::Center)
        .gap(SPACE_MD)
        .child(words)
        .child(close)
}

/// Put the close button of a padded panel `panel_w` wide where every dialog has it.
pub(in crate::view) fn pinned(close: El, panel_w: f32) -> El {
    let edge = SPACE_3XL;
    close.absolute(panel_w - CLOSE_SIZE - CLOSE_RIGHT - edge, CLOSE_TOP - edge)
}

/// The width of a popover anchored to a control.
pub(in crate::view) const POPOVER_W: f32 = 320.0;

/// The widths a dialog may have.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::view) enum DialogWidth {
    /// A question with its answers.
    Confirm,
    /// A form or a short text.
    Form,
    /// A list, a log or a detail view.
    Detail,
    /// An editor or a board that needs two or more columns.
    Workbench,
}

impl DialogWidth {
    pub(in crate::view) const fn px(self) -> f32 {
        match self {
            Self::Confirm => 420.0,
            Self::Form => 520.0,
            Self::Detail => 640.0,
            Self::Workbench => 920.0,
        }
    }

    /// The width in a window `window` wide.
    pub(in crate::view) fn fit(self, window: f32) -> f32 {
        self.px().min((window - 2.0 * DIALOG_EDGE).max(0.0))
    }
}

/// The widest a page body gets. A canvas page (a board, a device screen) fills instead.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::view) enum PageWidth {
    /// Settings and other pages that are read.
    Reading,
    /// Lists, tables and dashboards.
    Wide,
}

impl PageWidth {
    pub(in crate::view) const fn px(self) -> f32 {
        match self {
            Self::Reading => 720.0,
            Self::Wide => 920.0,
        }
    }
}

/// Outer padding of a page `page_w` wide.
pub(in crate::view) fn page_pad(page_w: f32) -> f32 {
    if page_w < PAGE_NARROW_W {
        PAGE_PAD_NARROW
    } else {
        PAGE_PAD
    }
}

/// The last segments of the keys of controls that only leave a dialog.
const WAY_OUT: &[&str] = &["cancel", "close", "close_x", "dismiss", "no", "x"];

fn marked(el: &El) -> bool {
    el.access.as_ref().is_some_and(|info| info.initial_focus) || el.children.iter().any(marked)
}

fn mark_first_way_out(el: &mut El) -> bool {
    let way_out = el.focusable
        && el
            .key
            .as_deref()
            .and_then(|key| key.rsplit('.').next())
            .is_some_and(|last| WAY_OUT.contains(&last));
    if way_out {
        let taken = std::mem::replace(el, crate::view::widgets::spacer());
        *el = safe_start(taken);
        return true;
    }
    el.children.iter_mut().any(mark_first_way_out)
}

/// Where a dialog with no field opens: on the control it marked itself, else on its first
/// way out, never on an action.
pub(in crate::view) fn with_safe_start(mut panel: El) -> El {
    if !marked(&panel) {
        mark_first_way_out(&mut panel);
    }
    panel
}

/// Mark `button` as the place focus starts when its dialog has no text field.
pub(in crate::view) fn safe_start(mut button: El) -> El {
    let info = button
        .access
        .take()
        .map_or_else(AccessInfo::default, |info| (*info).clone());
    button.access(info.with_initial_focus())
}
