//! Shared feedback widgets: `Badge`, `PillButton`, `Chip`, `ProgressBar`, `Skeleton`.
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
    FS_SMALL, FS_TINY, RADIUS_MD, RADIUS_SM, dim, divider, fg_text, muted, over,
};
use crate::view::widgets::{ElExt, is_hovered};

/// Colour tone of a badge or chip.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::view) enum BadgeTone {
    #[default]
    Default,
    Muted,
    Accent,
    Success,
    Warning,
    Danger,
    Info,
}

impl BadgeTone {
    fn color(self) -> Color {
        match self {
            Self::Default => fg_text(),
            Self::Muted => muted(),
            Self::Accent => t().primary,
            Self::Success => crate::view::theme::green(),
            Self::Warning => crate::view::theme::yellow(),
            Self::Danger => t().destructive,
            Self::Info => t().ring,
        }
    }
}

/// Static badge (`Badge`), height 18/20px, optional dot, no press action.
pub(in crate::view) struct Badge<'a> {
    label: &'a str,
    tone: BadgeTone,
    height: f32,
    dot: bool,
    outlined: bool,
}

impl<'a> Badge<'a> {
    pub(in crate::view) fn new(label: &'a str) -> Self {
        Self {
            label,
            tone: BadgeTone::Default,
            height: 18.0,
            dot: false,
            outlined: true,
        }
    }

    pub(in crate::view) fn tone(mut self, tone: BadgeTone) -> Self {
        self.tone = tone;
        self
    }

    pub(in crate::view) fn height(mut self, height: f32) -> Self {
        self.height = height;
        self
    }

    pub(in crate::view) fn dot(mut self, dot: bool) -> Self {
        self.dot = dot;
        self
    }

    pub(in crate::view) fn outlined(mut self, outlined: bool) -> Self {
        self.outlined = outlined;
        self
    }

    pub(in crate::view) fn build(self) -> El {
        let color = self.tone.color();
        let shown = fit_text(self.label, FS_TINY, 180.0, true);
        let text_w = text_width_px(&shown, FS_TINY, true) + 1.0;
        let dot_w = if self.dot { 10.0 } else { 0.0 };
        row()
            .key(format!("badge.{}", self.label))
            .role("status")
            .label(self.label.to_owned())
            .size(Size::Fixed(text_w + dot_w + 14.0), Size::Fixed(self.height))
            .fill(Color::rgba(color.r, color.g, color.b, 24))
            .border(
                if self.outlined {
                    over(color, t().card)
                } else {
                    Color::TRANSPARENT
                },
                1.0,
            )
            .radius(self.height / 2.0)
            .padding(Edges::xy(7.0, 0.0))
            .gap(4.0)
            .align(Align::Center)
            .then_if(self.dot, |el| {
                el.child(
                    row()
                        .size(Size::Fixed(6.0), Size::Fixed(6.0))
                        .radius(3.0)
                        .fill(color),
                )
            })
            .child(
                El::text(shown, FS_TINY, color)
                    .medium()
                    .size(Size::Fixed(text_w), Size::Fixed(16.0)),
            )
    }
}

/// Interactive pill/filter button; toggles report `aria-pressed`, never `checked`.
pub(in crate::view) struct PillButton<'a> {
    key: &'a str,
    label: &'a str,
    width: f32,
    height: f32,
    active: bool,
    enabled: bool,
    radius: f32,
}

impl<'a> PillButton<'a> {
    pub(in crate::view) fn new(key: &'a str, label: &'a str, width: f32) -> Self {
        Self {
            key,
            label,
            width,
            height: 26.0,
            active: false,
            enabled: true,
            radius: RADIUS_MD,
        }
    }

    pub(in crate::view) fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    pub(in crate::view) fn height(mut self, height: f32) -> Self {
        self.height = height;
        self
    }

    pub(in crate::view) fn radius(mut self, radius: f32) -> Self {
        self.radius = radius;
        self
    }

    pub(in crate::view) fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub(in crate::view) fn build(self, state: &State, press: impl Fn(&mut State) + 'static) -> El {
        let hovered = is_hovered(state, self.key) && self.enabled;
        let shown = fit_text(self.label, FS_SMALL, (self.width - 16.0).max(24.0), false);
        let color = if !self.enabled {
            dim()
        } else if self.active || hovered {
            fg_text()
        } else {
            muted()
        };
        let mut el = row()
            .button(self.key, self.label)
            .pressed(self.active)
            .access(
                lumen_framework::AccessInfo::default()
                    .with_pressed(self.active)
                    .with_disabled(!self.enabled),
            )
            .focusable(self.enabled)
            .size(Size::Fixed(self.width.max(32.0)), Size::Fixed(self.height))
            .fill(if self.active {
                t().accent
            } else if hovered {
                fg_u8(18)
            } else {
                Color::TRANSPARENT
            })
            .border(
                if self.active {
                    Color::TRANSPARENT
                } else {
                    divider()
                },
                1.0,
            )
            .radius(self.radius)
            .center()
            .child(crate::view::widgets::fixed_label_medium(
                &shown, FS_SMALL, color, 17.0,
            ));
        if self.enabled {
            el = el.on_press(press);
        }
        el
    }
}

/// A removable / selectable chip with optional icon.
pub(in crate::view) struct Chip<'a> {
    key: &'a str,
    label: &'a str,
    tone: BadgeTone,
    active: bool,
    height: f32,
    removable: bool,
    icon: Option<AppIcon>,
}

impl<'a> Chip<'a> {
    pub(in crate::view) fn new(key: &'a str, label: &'a str) -> Self {
        Self {
            key,
            label,
            tone: BadgeTone::Default,
            active: false,
            height: 24.0,
            removable: false,
            icon: None,
        }
    }

    pub(in crate::view) fn tone(mut self, tone: BadgeTone) -> Self {
        self.tone = tone;
        self
    }

    pub(in crate::view) fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    pub(in crate::view) fn height(mut self, height: f32) -> Self {
        self.height = height;
        self
    }

    pub(in crate::view) fn removable(mut self, removable: bool) -> Self {
        self.removable = removable;
        self
    }

    pub(in crate::view) fn icon(mut self, icon: AppIcon) -> Self {
        self.icon = Some(icon);
        self
    }

    pub(in crate::view) fn build(self) -> El {
        let color = if self.active {
            t().accent_foreground
        } else {
            self.tone.color()
        };
        let shown = fit_text(self.label, FS_SMALL, 200.0, false);
        let text_w = text_width_px(&shown, FS_SMALL, false) + 1.0;
        let icon_w = if self.icon.is_some() { 16.0 } else { 0.0 };
        let remove_w = if self.removable { 16.0 } else { 0.0 };
        let mut chip = row()
            .key(self.key)
            .label(self.label.to_owned())
            .size(
                Size::Fixed(text_w + icon_w + remove_w + 16.0),
                Size::Fixed(self.height),
            )
            .fill(if self.active {
                t().accent
            } else {
                Color::rgba(color.r, color.g, color.b, 20)
            })
            .border(
                if self.active {
                    Color::TRANSPARENT
                } else {
                    over(color, t().card)
                },
                1.0,
            )
            .radius(self.height / 2.0)
            .padding(Edges::xy(8.0, 0.0))
            .gap(4.0)
            .align(Align::Center);
        if let Some(icon) = self.icon {
            chip = chip.child(El::icon(icons::svg(icon), 12.0, color));
        }
        chip = chip
            .child(El::text(shown, FS_SMALL, color).size(Size::Fixed(text_w), Size::Fixed(16.0)));
        if self.removable {
            chip = chip.child(El::icon(icons::svg(AppIcon::Close), 12.0, color));
        }
        chip
    }
}

/// Determinate or indeterminate progress bar with the shared track fill and progressbar role.
pub(in crate::view) struct ProgressBar {
    width: f32,
    height: f32,
    value: Option<f32>,
    color: Option<Color>,
}

impl ProgressBar {
    pub(in crate::view) fn new(width: f32, height: f32) -> Self {
        Self {
            width,
            height,
            value: None,
            color: None,
        }
    }

    pub(in crate::view) fn value(mut self, value: f32) -> Self {
        self.value = Some(value.clamp(0.0, 1.0));
        self
    }

    pub(in crate::view) fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }

    pub(in crate::view) fn build(self) -> El {
        let value = self.value.unwrap_or(0.0);
        let fill_w = (self.width * value).max(0.0);
        let color = self.color.unwrap_or_else(|| t().primary);
        row()
            .key("progress.bar")
            .role("progressbar")
            .access(lumen_framework::AccessInfo::default().with_numeric(
                f64::from(value),
                0.0,
                1.0,
                0.01,
            ))
            .size(Size::Fixed(self.width), Size::Fixed(self.height))
            .fill(fg_u8(18))
            .radius(self.height / 2.0)
            .child(
                row()
                    .size(Size::Fixed(fill_w), Size::Fixed(self.height))
                    .fill(color)
                    .radius(self.height / 2.0),
            )
    }
}

/// Skeleton bar or list of bars. Motion stays the reference highlight sweep (`El::sweep`);
/// reduced motion paints the plain bar. (The old `pulse` wording in the inventory is stale.)
pub(in crate::view) struct Skeleton {
    width: f32,
    height: f32,
    radius: f32,
}

impl Skeleton {
    pub(in crate::view) fn new(width: f32, height: f32) -> Self {
        Self {
            width,
            height,
            radius: RADIUS_SM,
        }
    }

    pub(in crate::view) fn radius(mut self, radius: f32) -> Self {
        self.radius = radius;
        self
    }

    pub(in crate::view) fn build(self) -> El {
        let fill = fg_u8(18);
        row()
            .key("skeleton.bar")
            .size(Size::Fixed(self.width), Size::Fixed(self.height))
            .fill(fill)
            .radius(self.radius)
            .sweep(fill)
    }

    pub(in crate::view) fn rows(count: usize, width: f32, height: f32, gap: f32) -> El {
        let mut block = col()
            .key("skeleton.rows")
            .size(Size::Fixed(width), Size::Auto)
            .gap(gap);
        let shares = [1.0, 0.82, 0.64];
        for index in 0..count {
            let w = (width * shares[index % shares.len()]).max(20.0);
            block = block.child(Self::new(w, height).build());
        }
        block
    }
}

/// Convenience pill button.
pub(in crate::view) fn pill_button(
    state: &State,
    label: &str,
    key: &str,
    width: f32,
    active: bool,
    press: impl Fn(&mut State) + 'static,
) -> El {
    PillButton::new(key, label, width)
        .active(active)
        .build(state, press)
}
