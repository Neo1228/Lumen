//! Shared settings/section card surfaces.
#![allow(
    dead_code,
    clippy::type_complexity,
    reason = "shared design-system APIs adopted across migration waves"
)]

use crate::view::prelude::*;
use crate::view::theme::{FS_SMALL, FS_TINY, dim, fg_text, muted, over};
use crate::view::widgets::ElExt;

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

/// Surface tone of a shared `Card`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::view) enum CardSurface {
    #[default]
    Card,
    Panel,
    Popover,
    Dialog,
}

/// Shared card builder: fill/border/radius/padding/clip/role in one place.
pub(in crate::view) struct Card<'a> {
    key: &'a str,
    title: &'a str,
    width: f32,
    height: f32,
    surface: CardSurface,
    radius: f32,
    padding: Edges,
    gap: f32,
    border: Option<(Color, f32)>,
    clip: bool,
    role: Option<&'a str>,
}

impl<'a> Card<'a> {
    pub(in crate::view) fn new(key: &'a str, title: &'a str, width: f32, height: f32) -> Self {
        Self {
            key,
            title,
            width,
            height,
            surface: CardSurface::Card,
            radius: crate::view::settings::metrics::CARD_RADIUS_PX,
            padding: Edges::default(),
            gap: 0.0,
            border: None,
            clip: true,
            role: None,
        }
    }

    pub(in crate::view) fn surface(mut self, surface: CardSurface) -> Self {
        self.surface = surface;
        self
    }

    pub(in crate::view) fn radius(mut self, radius: f32) -> Self {
        self.radius = radius;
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

    pub(in crate::view) fn border(mut self, color: Color, width: f32) -> Self {
        self.border = Some((color, width));
        self
    }

    pub(in crate::view) fn clip(mut self, clip: bool) -> Self {
        self.clip = clip;
        self
    }

    pub(in crate::view) fn role(mut self, role: &'a str) -> Self {
        self.role = Some(role);
        self
    }

    pub(in crate::view) fn build(self) -> El {
        let (fill, border) = match self.surface {
            CardSurface::Card => (t().card, over(t().border, t().card)),
            CardSurface::Panel => (t().panel_surface, t().panel_border),
            CardSurface::Popover => (t().popover, over(t().menu_border, t().popover)),
            CardSurface::Dialog => (
                t().dialog_surface,
                over(crate::view::theme::floating_border(), t().dialog_surface),
            ),
        };
        let mut card = col()
            .key(self.key)
            .label(self.title.to_owned())
            .size(Size::Fixed(self.width), Size::Fixed(self.height))
            .fill(fill)
            .radius(self.radius)
            .padding(self.padding)
            .gap(self.gap);
        if let Some(role) = self.role {
            card = card.role(role);
        } else {
            card = card.role("group");
        }
        if let Some((color, width)) = self.border {
            card = card.border(color, width);
        } else {
            card = card.border(border, 1.0);
        }
        if self.clip {
            card = card.clip();
        }
        card
    }
}

/// Section-header variants from the design system inventory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::view) enum SectionHeaderVariant {
    /// 36px sidebar row over the sidebar surface.
    Sidebar,
    /// 15px/21px settings group title with optional description.
    SettingsGroup,
    /// 51px page title row.
    Page,
    /// 30px uppercase popover heading.
    Popover,
}

/// Build a section header in one of the shared variants.
pub(in crate::view) fn section_header_variant(
    variant: SectionHeaderVariant,
    title: &str,
    right: &str,
    width: f32,
) -> El {
    let key = format!("section.{}", crate::view::text::slug(title));
    match variant {
        SectionHeaderVariant::Sidebar => crate::view::widgets::section_header(title, right),
        SectionHeaderVariant::SettingsGroup => col()
            .key(key)
            .heading(2)
            .label(title.to_owned())
            .size(
                Size::Fixed(width),
                Size::Fixed(if right.is_empty() { 21.0 } else { 21.0 + 18.0 }),
            )
            .gap(2.0)
            .child(
                El::text(title.to_owned(), 15.0, fg_text())
                    .semibold()
                    .size(Size::Fixed(width), Size::Fixed(21.0)),
            )
            .then_if(!right.is_empty(), |el| {
                el.child(
                    El::text(right.to_owned(), 12.5, muted())
                        .size(Size::Fixed(width), Size::Fixed(18.0)),
                )
            }),
        SectionHeaderVariant::Page => row()
            .key(key)
            .heading(1)
            .label(title.to_owned())
            .size(Size::Fixed(width), Size::Fixed(51.0))
            .padding(Edges::xy(24.0, 0.0))
            .align(Align::Center)
            .gap(8.0)
            .child(El::text(title.to_owned(), 15.0, fg_text()).semibold().size(
                Size::Fixed(crate::view::text::text_width_px(title, 15.0, true) + 1.0),
                Size::Fixed(21.0),
            ))
            .child(crate::view::widgets::spacer())
            .child(El::text(right.to_owned(), FS_TINY, dim())),
        SectionHeaderVariant::Popover => row()
            .key(key)
            .heading(2)
            .label(title.to_owned())
            .size(Size::Fixed(width), Size::Fixed(30.0))
            .align(Align::Center)
            .child(
                El::text(title.to_uppercase(), FS_TINY, muted())
                    .semibold()
                    .size(Size::Fixed(width), Size::Fixed(16.0)),
            )
            .then_if(!right.is_empty(), |el| {
                el.child(crate::view::widgets::spacer()).child(El::text(
                    right.to_owned(),
                    FS_TINY,
                    dim(),
                ))
            }),
    }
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
            panel = panel.child(
                row()
                    .size(Size::Fixed(self.panel_w - 2.0), Size::Fixed(1.0))
                    .absolute(1.0, 1.0)
                    .fill(highlight),
            );
        }
        super::overlay::modal_overlay(self.width, self.height, scrim_el, panel)
    }
}

/// Popover panel wrapper around `popover_surface` with shared padding/radius/enter hooks.
pub(in crate::view) struct PopoverPanel {
    el: El,
}

impl PopoverPanel {
    pub(in crate::view) fn new(key: impl Into<String>, width: f32, height: f32) -> Self {
        Self {
            el: super::overlay::popover_surface(key).size(Size::Fixed(width), Size::Fixed(height)),
        }
    }

    pub(in crate::view) fn radius(mut self, radius: f32) -> Self {
        self.el = self.el.radius(radius);
        self
    }

    pub(in crate::view) fn padding(mut self, padding: Edges) -> Self {
        self.el = self.el.padding(padding);
        self
    }

    pub(in crate::view) fn gap(mut self, gap: f32) -> Self {
        self.el = self.el.gap(gap);
        self
    }

    pub(in crate::view) fn role(mut self, role: &str) -> Self {
        self.el = self.el.role(role);
        self
    }

    pub(in crate::view) fn label(mut self, label: impl Into<String>) -> Self {
        self.el = self.el.label(label);
        self
    }

    pub(in crate::view) fn build(self) -> El {
        self.el
    }
}

/// Menu panel: the shared popover surface with the folded menu padding (7px vertical).
pub(in crate::view) struct MenuPanel {
    el: El,
}

impl MenuPanel {
    pub(in crate::view) fn new(key: impl Into<String>, width: f32, height: f32) -> Self {
        Self {
            el: super::overlay::popover_surface(key)
                .role("menu")
                .padding(Edges::xy(1.0, 7.0))
                .size(Size::Fixed(width), Size::Fixed(height)),
        }
    }

    pub(in crate::view) fn radius(mut self, radius: f32) -> Self {
        self.el = self.el.radius(radius);
        self
    }

    pub(in crate::view) fn padding(mut self, padding: Edges) -> Self {
        self.el = self.el.padding(padding);
        self
    }

    pub(in crate::view) fn label(mut self, label: impl Into<String>) -> Self {
        self.el = self.el.label(label);
        self
    }

    pub(in crate::view) fn build(self) -> El {
        self.el
    }
}

/// Banner tones for inline notices and error blocks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

    pub(in crate::view) fn tone(mut self, tone: BannerTone) -> Self {
        self.tone = tone;
        self
    }

    pub(in crate::view) fn height(mut self, height: f32) -> Self {
        self.height = height;
        self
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
            .fill(over(
                Color::rgba(color.r, color.g, color.b, 26),
                t().panel_surface,
            ))
            .border(
                over(
                    Color::rgba(color.r, color.g, color.b, 77),
                    t().panel_surface,
                ),
                1.0,
            )
            .padding(Edges::xy(12.0, 0.0))
            .align(Align::Center)
            .child(crate::view::widgets::fixed_label(
                &text, FS_SMALL, color, 16.0,
            ))
    }
}
