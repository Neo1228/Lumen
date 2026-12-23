//! Shared settings/section card surfaces.
#![allow(clippy::type_complexity, reason = "boxed press handlers")]

use crate::view::prelude::*;
use crate::view::theme::{FS_SMALL, over, wash};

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
        .clip()
}

/// Add `shadow-xs` behind an already-built card element.
pub(in crate::view) fn shadow_card(card: El, width: f32, height: f32, radius: f32) -> El {
    super::shadow::with_shadow(card, width, height, radius)
}

/// Modal dialog scaffold: scrim + panel role/label/modal + optional dialog shadow/highlight.
pub(in crate::view) struct DialogScaffold<'a> {
    scrim_key: &'a str,
    label: &'a str,
    panel: El,
    panel_w: f32,
    panel_h: f32,
    width: f32,
    height: f32,
    shadow: bool,
    highlight: bool,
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
            shadow: false,
            highlight: false,
            right_sheet: false,
            on_scrim: None,
        }
    }

    pub(in crate::view) fn shadow(mut self, shadow: bool) -> Self {
        self.shadow = shadow;
        self
    }

    pub(in crate::view) fn highlight(mut self, highlight: bool) -> Self {
        self.highlight = highlight;
        self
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
        let mut panel = self
            .panel
            .role("dialog")
            .label(self.label.to_owned())
            .access(lumen_framework::AccessInfo::default().with_modal(true))
            .size(Size::Fixed(self.panel_w), Size::Fixed(panel_h))
            .absolute(left, top);
        if self.shadow {
            panel = panel.shadow(lumen_framework::Shadow::dialog(t().dark));
        }
        if self.highlight {
            let highlight = Color::rgba(255, 255, 255, if t().dark { 15 } else { 20 });
            // Absolute offsets start at the content box; the highlight belongs under the border.
            let padding = panel.style.padding;
            panel = panel.child(
                row()
                    .size(Size::Fixed(self.panel_w - 2.0), Size::Fixed(1.0))
                    .absolute(1.0 - padding.left, 1.0 - padding.top)
                    .fill(highlight),
            );
        }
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

/// Shared banner: `role=alert` for errors/warnings with a polite/assertive live region.
pub(in crate::view) struct Banner<'a> {
    key: &'a str,
    message: &'a str,
    tone: BannerTone,
    width: f32,
    height: f32,
}

impl<'a> Banner<'a> {
    pub(in crate::view) fn new(key: &'a str, message: &'a str, width: f32) -> Self {
        Self {
            key,
            message,
            tone: BannerTone::Error,
            width,
            height: 32.0,
        }
    }

    pub(in crate::view) fn build(self) -> El {
        let color = self.tone.color();
        let text = crate::view::text::fit_text(self.message, FS_SMALL, self.width - 24.0, false);
        row()
            .key(self.key)
            .role("alert")
            .label(self.message.to_owned())
            .access(lumen_framework::AccessInfo::default().with_live(self.tone.live()))
            .size(Size::Fixed(self.width), Size::Fixed(self.height))
            .radius(crate::view::theme::RADIUS_MD)
            .fill(over(wash(color, 26), t().panel_surface))
            .border(over(wash(color, 77), t().panel_surface), 1.0)
            .padding(Edges::xy(12.0, 0.0))
            .align(Align::Center)
            .child(crate::view::widgets::fixed_label(
                &text, FS_SMALL, color, 16.0,
            ))
    }
}
