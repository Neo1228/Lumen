//! Shared list/menu row primitives: hover/selected/disabled/roving-focus and accessible state
//! live here so tables, menus and settings rows do not reimplement them.
#![allow(
    dead_code,
    clippy::type_complexity,
    reason = "shared design-system APIs adopted across migration waves"
)]

use crate::icons::{self, AppIcon};
use crate::theme_tokens::fg_u8;
use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width_px};
use crate::view::theme::{
    FS_BODY, FS_CAPTION, FS_SMALL, FS_TINY, RADIUS_MD, RADIUS_SM, dim, edges, fg_text, muted,
};
use crate::view::widgets::is_hovered;

/// Accessibility role of a shared row.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::view) enum RowRole {
    #[default]
    ListItem,
    Option,
    MenuItem,
    Button,
    Presentation,
}

impl RowRole {
    const fn as_str(self) -> &'static str {
        match self {
            Self::ListItem => "listitem",
            Self::Option => "option",
            Self::MenuItem => "menuitem",
            Self::Button => "button",
            Self::Presentation => "presentation",
        }
    }
}

/// Visual surface of a shared list row.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::view) enum RowSurface {
    #[default]
    Plain,
    Menu,
    Settings,
    Panel,
}

/// Shared list row (`ListRow`): density height, hover/selected fill, roving focus and a11y
/// selected/disabled facts.
pub(in crate::view) struct ListRow<'a> {
    key: &'a str,
    label: &'a str,
    width: f32,
    height: f32,
    role: RowRole,
    surface: RowSurface,
    selected: bool,
    disabled: bool,
    padding: Edges,
    gap: f32,
    radius: f32,
    roving: bool,
    press: Option<Box<dyn Fn(&mut State) + 'static>>,
}

impl<'a> ListRow<'a> {
    pub(in crate::view) fn new(key: &'a str, label: &'a str, width: f32, height: f32) -> Self {
        Self {
            key,
            label,
            width,
            height,
            role: RowRole::ListItem,
            surface: RowSurface::Plain,
            selected: false,
            disabled: false,
            padding: edges(10.0, 0.0, 10.0, 0.0),
            gap: 8.0,
            radius: RADIUS_MD,
            roving: false,
            press: None,
        }
    }

    pub(in crate::view) fn role(mut self, role: RowRole) -> Self {
        self.role = role;
        self
    }

    pub(in crate::view) fn surface(mut self, surface: RowSurface) -> Self {
        self.surface = surface;
        self
    }

    pub(in crate::view) fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    pub(in crate::view) fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub(in crate::view) fn padding(mut self, padding: Edges) -> Self {
        self.padding = padding;
        self
    }

    pub(in crate::view) fn gap(mut self, gap: f32) -> Self {
        self.gap = gap;
        self
    }

    pub(in crate::view) fn radius(mut self, radius: f32) -> Self {
        self.radius = radius;
        self
    }

    pub(in crate::view) fn roving(mut self, roving: bool) -> Self {
        self.roving = roving;
        self
    }

    pub(in crate::view) fn on_press(mut self, press: impl Fn(&mut State) + 'static) -> Self {
        self.press = Some(Box::new(press));
        self
    }

    /// Build the row skeleton; callers add their content children.
    pub(in crate::view) fn build(self, state: &State) -> El {
        let hovered = is_hovered(state, self.key) && !self.disabled;
        let (fill, hover_fill) = match self.surface {
            RowSurface::Plain => (Color::TRANSPARENT, fg_u8(if t().dark { 36 } else { 20 })),
            RowSurface::Menu => (Color::TRANSPARENT, fg_u8(if t().dark { 36 } else { 20 })),
            RowSurface::Settings => (t().card, fg_u8(if t().dark { 24 } else { 14 })),
            RowSurface::Panel => (t().panel_surface, fg_u8(if t().dark { 30 } else { 16 })),
        };
        let access = lumen_framework::AccessInfo::default()
            .with_selected(self.selected)
            .with_disabled(self.disabled);
        let mut row_el = row()
            .button(self.key, self.label)
            .role(self.role.as_str())
            .access(access)
            .size(Size::Fixed(self.width), Size::Fixed(self.height))
            .padding(self.padding)
            .gap(self.gap)
            .radius(self.radius)
            .align(Align::Center)
            .fill(if self.selected {
                t().accent
            } else if hovered {
                hover_fill
            } else {
                fill
            })
            .fade_fill();
        if self.disabled {
            row_el = row_el.focusable(false);
        } else if self.roving {
            row_el = row_el.focusable(hovered);
        }
        if let Some(press) = self.press
            && !self.disabled
        {
            row_el = row_el.on_press(move |s: &mut State| press(s));
        }
        row_el
    }
}

/// Shared menu row: 24/26px row with label, optional shortcut, submenu chevron and destructive
/// or disabled handling.
pub(in crate::view) struct MenuRow<'a> {
    key: &'a str,
    label: &'a str,
    width: f32,
    height: f32,
    shortcut: &'a str,
    submenu: bool,
    destructive: bool,
    disabled: bool,
    checked: Option<bool>,
    press: Option<Box<dyn Fn(&mut State) + 'static>>,
}

impl<'a> MenuRow<'a> {
    pub(in crate::view) fn new(key: &'a str, label: &'a str, width: f32) -> Self {
        Self {
            key,
            label,
            width,
            height: 26.0,
            shortcut: "",
            submenu: false,
            destructive: false,
            disabled: false,
            checked: None,
            press: None,
        }
    }

    pub(in crate::view) fn height(mut self, height: f32) -> Self {
        self.height = height;
        self
    }

    pub(in crate::view) fn shortcut(mut self, shortcut: &'a str) -> Self {
        self.shortcut = shortcut;
        self
    }

    pub(in crate::view) fn submenu(mut self, submenu: bool) -> Self {
        self.submenu = submenu;
        self
    }

    pub(in crate::view) fn destructive(mut self, destructive: bool) -> Self {
        self.destructive = destructive;
        self
    }

    pub(in crate::view) fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub(in crate::view) fn checked(mut self, checked: bool) -> Self {
        self.checked = Some(checked);
        self
    }

    pub(in crate::view) fn on_press(mut self, press: impl Fn(&mut State) + 'static) -> Self {
        self.press = Some(Box::new(press));
        self
    }

    pub(in crate::view) fn build(self, state: &State) -> El {
        let hovered = is_hovered(state, self.key) && !self.disabled;
        let ink = if self.disabled {
            dim()
        } else if self.destructive {
            t().destructive
        } else {
            fg_text()
        };
        let shortcut_w = if self.shortcut.is_empty() {
            0.0
        } else {
            text_width_px(self.shortcut, FS_BODY, false) + 1.0
        };
        let chevron_w = if self.submenu { 16.0 } else { 0.0 };
        let label_budget = (self.width - 16.0 - shortcut_w - chevron_w - 16.0).max(32.0);
        let shown = fit_text(self.label, FS_BODY, label_budget, false);
        let shown_w = text_width_px(&shown, FS_BODY, false) + 1.0;
        let mut access = lumen_framework::AccessInfo::default().with_disabled(self.disabled);
        if self.submenu {
            access = access.with_expanded(false);
        }
        let mut row_el = row()
            .button(self.key, self.label)
            .role("menuitem")
            .access(access)
            .size(Size::Fixed(self.width), Size::Fixed(self.height))
            .padding(edges(10.0, 0.0, 10.0, 0.0))
            .gap(8.0)
            .radius(RADIUS_SM)
            .align(Align::Center)
            .fill(if hovered && !self.destructive {
                fg_u8(if t().dark { 36 } else { 20 })
            } else {
                Color::TRANSPARENT
            })
            .fade_fill();
        if let Some(checked) = self.checked {
            row_el = row_el.child(
                row()
                    .size(Size::Fixed(14.0), Size::Fixed(14.0))
                    .center()
                    .then_if(checked, |el| {
                        el.child(El::icon(icons::svg(AppIcon::Check), 14.0, ink))
                    }),
            );
        }
        row_el = row_el.child(
            El::text(shown, FS_BODY, ink)
                .medium()
                .size(Size::Fixed(shown_w), Size::Fixed(18.0)),
        );
        row_el = row_el.child(crate::view::widgets::spacer());
        if !self.shortcut.is_empty() {
            row_el = row_el.child(
                El::text(self.shortcut.to_owned(), FS_BODY, muted())
                    .size(Size::Fixed(shortcut_w), Size::Fixed(18.0)),
            );
        }
        if self.submenu {
            row_el = row_el.child(El::icon(icons::svg(AppIcon::ChevronRight), 14.0, muted()));
        }
        if self.disabled {
            row_el = row_el.focusable(false);
        } else if let Some(press) = self.press {
            row_el = row_el.on_press(move |s: &mut State| press(s));
        }
        row_el
    }
}

/// A simple key/value row used by About and plugin pages.
pub(in crate::view) fn key_value_row(
    key: &str,
    label: &str,
    value: &str,
    width: f32,
    label_w: f32,
) -> El {
    row()
        .key(key)
        .size(Size::Fixed(width), Size::Fixed(22.0))
        .gap(10.0)
        .align(Align::Center)
        .child(
            El::text(label.to_owned(), FS_CAPTION, muted())
                .size(Size::Fixed(label_w), Size::Fixed(16.0)),
        )
        .child(
            El::text(
                fit_text(value, FS_SMALL, (width - label_w - 10.0).max(40.0), false),
                FS_SMALL,
                fg_text(),
            )
            .size(
                Size::Fixed((width - label_w - 10.0).max(40.0)),
                Size::Fixed(16.0),
            ),
        )
}

/// Shared 24px keycap text width helper.
pub(in crate::view) fn shortcut_hint_width(shortcut: &str) -> f32 {
    text_width_px(shortcut, FS_TINY, false) + 1.0
}
