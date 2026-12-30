//! Shared settings/section card surfaces.
#![allow(clippy::type_complexity, reason = "boxed press handlers")]

use crate::view::prelude::*;
use crate::view::theme::{Elevation, FS_SMALL, SPACE_MD, SPACE_XL, over, wash};
use crate::view::widgets::controls::{Button, ButtonSize, ButtonSpec, ButtonVariant};

/// Line height of a wrapped banner.
const BANNER_LINE_H: f32 = 17.0;
/// Height of a banner's action button.
const BANNER_ACTION_H: f32 = 24.0;

/// A standard settings group card: `radius 14`, 1px `border/over card`, `card` fill, clipped.
/// Callers add their own padding, rows and fixed size.
pub(in crate::view) fn group_card(
    key: impl Into<String>,
    title: &str,
    width: f32,
    height: f32,
) -> El {
    col()
        .key(key)
        .role("group")
        .label(title.to_owned())
        .size(Size::Fixed(width), Size::Fixed(height))
        .fill(t().card)
        .border(over(t().border, t().card), 1.0)
        .radius(crate::view::settings::metrics::CARD_RADIUS_PX)
        .gap(0.0)
        .clip_rounded()
}

/// Give an already-built card element the card elevation.
pub(in crate::view) fn shadow_card(card: El) -> El {
    card.shadow(Elevation::Card.shadow())
}

/// Modal dialog scaffold: scrim + panel role/label/modal.
pub(in crate::view) struct DialogScaffold<'a> {
    scrim_key: &'a str,
    label: &'a str,
    panel: El,
    panel_w: f32,
    panel_h: f32,
    width: f32,
    height: f32,
    right_sheet: bool,
    on_scrim: Option<Box<dyn Fn(&mut State) + 'static>>,
}

impl<'a> DialogScaffold<'a> {
    pub(in crate::view) fn new(
        scrim_key: &'a str,
        label: &'a str,
        panel: El,
        panel_w: f32,
        panel_h: f32,
        width: f32,
        height: f32,
    ) -> Self {
        Self {
            scrim_key,
            label,
            panel,
            panel_w,
            panel_h,
            width,
            height,
            right_sheet: false,
            on_scrim: None,
        }
    }

    /// Dock the panel to the right edge at full window height.
    pub(in crate::view) fn right_sheet(mut self) -> Self {
        self.right_sheet = true;
        self
    }

    pub(in crate::view) fn on_scrim(mut self, on_scrim: impl Fn(&mut State) + 'static) -> Self {
        self.on_scrim = Some(Box::new(on_scrim));
        self
    }

    pub(in crate::view) fn build(self) -> El {
        let left = if self.right_sheet {
            (self.width - self.panel_w).round().max(0.0)
        } else {
            ((self.width - self.panel_w) / 2.0).round().max(8.0)
        };
        let top = if self.right_sheet {
            0.0
        } else {
            ((self.height - self.panel_h) / 2.0).round().max(16.0)
        };
        let panel_h = if self.right_sheet {
            self.height
        } else {
            self.panel_h
        };
        let close = self
            .on_scrim
            .unwrap_or_else(|| Box::new(|_s: &mut State| {}));
        let scrim_el = super::overlay::scrim(
            self.scrim_key,
            &crate::view::i18n::tr("common.close_dialog"),
            self.width,
            self.height,
            crate::view::theme::SCRIM_ALPHA,
            move |s: &mut State| close(s),
        );
        let panel = if self.right_sheet {
            // A sheet slides out of its edge; the centred dialog zoom would grow it mid-air.
            self.panel.enter(super::enter::drawer(
                &format!("{}.sheet", self.scrim_key),
                super::enter::Side::Right,
            ))
        } else {
            self.panel
        };
        let panel = panel
            .role("dialog")
            .label(self.label.to_owned())
            .access(lumen_framework::AccessInfo::default().with_modal(true))
            .size(Size::Fixed(self.panel_w), Size::Fixed(panel_h))
            .absolute(left, top);
        super::overlay::modal_overlay(self.width, self.height, scrim_el, panel)
    }
}

/// Banner tones for inline notices and error blocks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code, reason = "reference variant set, adopted per call site")]
pub(in crate::view) enum BannerTone {
    Error,
    Warning,
    Info,
    Success,
}

impl BannerTone {
    fn color(self) -> Color {
        match self {
            Self::Error => t().destructive,
            Self::Warning => crate::view::theme::yellow(),
            Self::Info => t().ring,
            Self::Success => crate::view::theme::green(),
        }
    }

    fn live(self) -> lumen_framework::Live {
        match self {
            Self::Error => lumen_framework::Live::Assertive,
            Self::Warning | Self::Info | Self::Success => lumen_framework::Live::Polite,
        }
    }
}

/// A button a banner offers, such as Retry.
struct BannerAction<'a> {
    key: &'a str,
    label: &'a str,
    press: Box<dyn Fn(&mut State) + 'static>,
}

/// Shared banner: the one look of an inline error or notice, `role=alert` with a polite or
/// assertive live region. [`Banner::build`] is one fitted line; [`Banner::wrapped`] wraps the
/// whole message and offers an optional action.
pub(in crate::view) struct Banner<'a> {
    key: Option<&'a str>,
    message: &'a str,
    tone: BannerTone,
    width: f32,
    height: f32,
    action: Option<BannerAction<'a>>,
}

impl<'a> Banner<'a> {
    pub(in crate::view) fn new(key: &'a str, message: &'a str, width: f32) -> Self {
        Self {
            key: Some(key),
            message,
            tone: BannerTone::Error,
            width,
            height: 32.0,
            action: None,
        }
    }

    /// An error banner with no key of its own, for [`Banner::wrapped`].
    pub(in crate::view) fn unkeyed(message: &'a str, width: f32) -> Self {
        Self {
            key: None,
            ..Self::new("", message, width)
        }
    }

    /// Offer `label` as a button beside the message.
    pub(in crate::view) fn action(
        mut self,
        key: &'a str,
        label: &'a str,
        press: impl Fn(&mut State) + 'static,
    ) -> Self {
        self.action = Some(BannerAction {
            key,
            label,
            press: Box::new(press),
        });
        self
    }

    fn surface(&self) -> El {
        let color = self.tone.color();
        let mut banner = row()
            .role("alert")
            .label(self.message.replace('\n', " "))
            .access(lumen_framework::AccessInfo::default().with_live(self.tone.live()))
            .radius(crate::view::theme::RADIUS_MD)
            .fill(over(wash(color, 26), t().panel_surface))
            .border(over(wash(color, 77), t().panel_surface), 1.0)
            .align(Align::Center)
            .gap(SPACE_MD);
        if let Some(key) = self.key {
            banner = banner.key(key);
        }
        banner
    }

    /// One line, cut to the width.
    pub(in crate::view) fn build(self) -> El {
        let color = self.tone.color();
        let text = crate::view::text::fit_text(self.message, FS_SMALL, self.width - 24.0, false);
        self.surface()
            .size(Size::Fixed(self.width), Size::Fixed(self.height))
            .padding(Edges::xy(SPACE_XL, 0.0))
            .child(crate::view::widgets::fixed_label(
                &text, FS_SMALL, color, 16.0,
            ))
    }

    /// The whole message wrapped, with the action on the right. Returns the banner and its
    /// height.
    pub(in crate::view) fn wrapped(mut self, state: &State) -> (El, f32) {
        let action = self.action.take().map(|action| {
            let width = crate::view::widgets::xs_button_width(action.label, FS_SMALL, false);
            let spec = ButtonSpec::new(action.key, action.label)
                .variant(ButtonVariant::Outline)
                .size(ButtonSize::Sm24)
                .width(width);
            (width, Button::new(spec).on_press(action.press).build(state))
        });
        let taken = action.as_ref().map_or(0.0, |(width, _)| width + SPACE_MD);
        let (lines, height) = self.text_lines((self.width - 2.0 * SPACE_XL - taken).max(40.0));
        let height = if action.is_some() {
            height.max(BANNER_ACTION_H + 2.0 * SPACE_MD)
        } else {
            height
        };
        let banner = self
            .surface()
            .size(Size::Fixed(self.width), Size::Fixed(height))
            .padding(Edges::xy(SPACE_XL, SPACE_MD))
            .child(lines)
            .children(action.map(|(_, button)| button));
        (banner, height)
    }

    /// [`Banner::wrapped`] without an action, for callers that hold no `State`.
    pub(in crate::view) fn plain(self) -> (El, f32) {
        let (lines, height) = self.text_lines((self.width - 2.0 * SPACE_XL).max(40.0));
        let banner = self
            .surface()
            .size(Size::Fixed(self.width), Size::Fixed(height))
            .padding(Edges::xy(SPACE_XL, SPACE_MD))
            .child(lines);
        (banner, height)
    }

    fn text_lines(&self, inner: f32) -> (El, f32) {
        let wrapped = crate::view::text::wrap_to_width(self.message, FS_SMALL, inner, false);
        let rows = wrapped.len().max(1) as f32;
        let height = rows * BANNER_LINE_H + 2.0 * SPACE_MD;
        let mut block = col().size(Size::Fixed(inner), Size::Fixed(rows * BANNER_LINE_H));
        for text in wrapped {
            block = block.child(
                El::text(text, FS_SMALL, self.tone.color())
                    .fit_content()
                    .height(Size::Fixed(BANNER_LINE_H)),
            );
        }
        (block, height)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wrapped_banner_grows_with_its_message_and_keeps_one_alert_role() {
        let (short, one) = Banner::unkeyed("short", 400.0).plain();
        assert_eq!(one, BANNER_LINE_H + 2.0 * SPACE_MD);
        assert_eq!(short.role.as_deref(), Some("alert"));
        let long = "word ".repeat(80);
        let (_, many) = Banner::unkeyed(&long, 240.0).plain();
        assert!(many > one);
    }
}
