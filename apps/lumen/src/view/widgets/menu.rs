//! Menu entries and separators shared by the context menu and the application menu.

use crate::icons::{self, AppIcon};
use crate::theme_tokens::fg_u8;
use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width_px};
use crate::view::theme::ICON_MD;
use crate::view::theme::{FS_CAPTION, RADIUS_MD, disabled, wash};
use crate::view::widgets::is_hovered;
use crate::view::theme::{SPACE_MD, SPACE_XL};
use crate::view::theme::LINE_H_SMALL;

const CHEVRON: f32 = ICON_MD;
const PAD_X: f32 = SPACE_MD;
const GAP: f32 = SPACE_MD;
/// Space between a label and its shortcut.
pub(in crate::view) const SHORTCUT_GAP: f32 = SPACE_XL;

fn faded(color: Color, factor: f32) -> Color {
    wash(color, (f32::from(color.a) * factor).round() as u8)
}

/// The fill of the entry under the pointer or the keyboard cursor.
fn highlight(destructive: bool) -> Color {
    if destructive {
        wash(t().danger, if t().dark { 51 } else { 26 })
    } else if t().dark {
        fg_u8(36)
    } else {
        fg_u8(20)
    }
}

/// Description of one menu entry. Build with [`MenuItem::new`] and chain the builders.
#[derive(Debug)]
pub(in crate::view) struct MenuItem<'a> {
    key: String,
    label: &'a str,
    height: f32,
    font: f32,
    icon: Option<(&'static str, f32)>,
    shortcut: &'a str,
    checked: bool,
    submenu: Option<bool>,
    destructive: bool,
    enabled: bool,
    cursor: Option<bool>,
    /// A prebuilt 14px glyph shown instead of `icon` (brand marks).
    leading: Option<El>,
    /// Faint secondary text after the label.
    detail: &'a str,
    highlighted: bool,
    /// Label room left after the padding, icon, shortcut and chevron.
    panel_width: f32,
}

impl<'a> MenuItem<'a> {
    /// `inner_width` is the width of the row itself.
    pub(in crate::view) fn new(
        key: impl Into<String>,
        label: &'a str,
        inner_width: f32,
        height: f32,
        font: f32,
    ) -> Self {
        Self {
            key: key.into(),
            label,
            height,
            font,
            icon: None,
            shortcut: "",
            checked: false,
            submenu: None,
            destructive: false,
            enabled: true,
            cursor: None,
            leading: None,
            detail: "",
            highlighted: false,
            panel_width: inner_width,
        }
    }

    pub(in crate::view) fn icon(mut self, svg: &'static str, size: f32) -> Self {
        self.icon = Some((svg, size));
        self
    }

    pub(in crate::view) fn leading(mut self, glyph: El) -> Self {
        self.leading = Some(glyph);
        self
    }

    pub(in crate::view) fn detail(mut self, detail: &'a str) -> Self {
        self.detail = detail;
        self
    }

    /// Paint the highlight without taking the other entries out of the focus order.
    pub(in crate::view) fn highlighted(mut self, highlighted: bool) -> Self {
        self.highlighted = highlighted;
        self
    }

    pub(in crate::view) fn shortcut(mut self, shortcut: &'a str) -> Self {
        self.shortcut = shortcut;
        self
    }

    /// A check entry that is on.
    pub(in crate::view) fn checked(mut self, checked: bool) -> Self {
        self.checked = checked;
        self
    }

    /// The entry opens a submenu; `open` reports whether it is showing.
    pub(in crate::view) fn submenu(mut self, open: bool) -> Self {
        self.submenu = Some(open);
        self
    }

    pub(in crate::view) fn destructive(mut self, destructive: bool) -> Self {
        self.destructive = destructive;
        self
    }

    pub(in crate::view) fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Roving focus: whether the keyboard cursor is on this entry. Only that entry is in the
    /// focus order, and it paints the highlight.
    pub(in crate::view) fn cursor(mut self, on_cursor: bool) -> Self {
        self.cursor = Some(on_cursor);
        self
    }

    pub(in crate::view) fn build(self, state: &State, press: impl Fn(&mut State) + 'static) -> El {
        let highlighted = self.enabled
            && (self.highlighted || self.cursor == Some(true) || is_hovered(state, &self.key));
        let base = if self.destructive {
            t().danger
        } else {
            t().text
        };
        let dimmed = |color| {
            if self.enabled { color } else { disabled(color) }
        };
        let ink = dimmed(base);
        let secondary = dimmed(t().text_muted);
        let shortcut_w = if self.shortcut.is_empty() {
            0.0
        } else {
            text_width_px(self.shortcut, self.font, false) + 1.0
        };
        let mut reserved = 2.0 * PAD_X;
        if let Some((_, size)) = self.icon {
            reserved += size + GAP;
        }
        if self.leading.is_some() {
            reserved += CHEVRON + GAP;
        }
        if shortcut_w > 0.0 {
            reserved += shortcut_w + SHORTCUT_GAP;
        }
        if self.submenu.is_some() || self.checked {
            reserved += CHEVRON + GAP;
        }
        let shown = fit_text(
            self.label,
            self.font,
            (self.panel_width - reserved).max(40.0),
            false,
        );
        let shown_w = text_width_px(&shown, self.font, false) + 1.0;
        let mut access = lumen_framework::AccessInfo::default().with_disabled(!self.enabled);
        if let Some(open) = self.submenu {
            access = access.with_expanded(open);
        }
        let mut el = row()
            .key(self.key)
            .role(if self.checked {
                "menuitemcheckbox"
            } else {
                "menuitem"
            })
            .label(if self.detail.is_empty() {
                self.label.to_owned()
            } else {
                format!("{} · {}", self.label, self.detail)
            })
            .access(access)
            .focusable(self.enabled && self.cursor.unwrap_or(true))
            .size(Size::Grow(1.0), Size::Fixed(self.height))
            .radius(RADIUS_MD)
            .padding(Edges::xy(PAD_X, 0.0))
            .gap(GAP)
            .align(Align::Center);
        if self.checked {
            el = el.checked(true);
        }
        if let Some((svg, size)) = self.icon {
            el = el.child(El::icon(
                svg,
                size,
                if self.destructive { ink } else { secondary },
            ));
        }
        if let Some(glyph) = self.leading {
            el = el.child(glyph);
        }
        el = el.child(El::text(shown, self.font, ink).size(
            Size::Fixed(shown_w),
            Size::Fixed(lumen_framework::scale::line_height(self.font)),
        ));
        // The detail gives way before it can push the shortcut or chevron off the panel.
        let room = self.panel_width - reserved - shown_w - GAP;
        if !self.detail.is_empty() && room >= 24.0 {
            let detail = fit_text(self.detail, FS_CAPTION, room, false);
            let detail_w = text_width_px(&detail, FS_CAPTION, false) + 1.0;
            el = el.child(
                El::text(detail, FS_CAPTION, secondary)
                    .size(Size::Fixed(detail_w), Size::Fixed(LINE_H_SMALL)),
            );
        }
        if shortcut_w > 0.0 || self.submenu.is_some() || self.checked {
            el = el.child(row().size(Size::Grow(1.0), Size::Fixed(1.0)));
        }
        if shortcut_w > 0.0 {
            el = el.child(El::text(self.shortcut, self.font, secondary).size(
                Size::Fixed(shortcut_w),
                Size::Fixed(lumen_framework::scale::line_height(self.font)),
            ));
        }
        if self.checked {
            el = el.child(El::icon(icons::svg(AppIcon::Check), CHEVRON, ink));
        }
        if self.submenu.is_some() {
            el = el.child(El::icon(
                icons::svg(AppIcon::ChevronRight),
                CHEVRON,
                faded(ink, 0.7),
            ));
        }
        if highlighted {
            el = el.fill(highlight(self.destructive));
        }
        if self.enabled {
            el = el.on_press(press);
        }
        el
    }
}

/// A full-width 1px line between menu groups, centred in `height`.
pub(in crate::view) fn menu_separator(height: f32) -> El {
    col()
        .role("separator")
        .size(Size::Grow(1.0), Size::Fixed(height))
        .justify(Justify::Center)
        .child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(1.0))
                .fill(fg_u8(if t().dark { 26 } else { 18 })),
        )
}
