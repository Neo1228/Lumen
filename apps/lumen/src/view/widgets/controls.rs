//! Shared button controls: `ButtonSpec`/`Button`, `IconButtonSpec`, `DialogButton` and
//! `DialogFooter`. Variants mirror the reference button set; sizes and semantics are explicit so
//! call sites keep their existing pixels while sharing the state/hover/a11y logic.
#![allow(
    dead_code,
    clippy::type_complexity,
    reason = "shared design-system APIs adopted across migration waves"
)]

use crate::icons::{self, AppIcon};
use crate::theme_tokens::fg_u8;
use crate::view::prelude::*;
use crate::view::text::{fit_text_weight, text_width_px_weight};
use crate::view::theme::{ALPHA_HOVER, FS_SMALL, RADIUS_MD, dim, fg_text, muted, over};
use crate::view::widgets::{ElExt, is_hovered};

/// Visual variants of the shared button.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::view) enum ButtonVariant {
    Primary,
    #[default]
    Secondary,
    Outline,
    /// The dialog-input outline (`bg-input/30`, `border-input`).
    OutlineQuiet,
    Ghost,
    Text,
    Danger,
    DangerOutline,
}

/// Reference button sizes (24, 32 and 36 px high).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::view) enum ButtonSize {
    Sm24,
    #[default]
    Md32,
    Lg36,
}

impl ButtonSize {
    pub(in crate::view) const fn height(self) -> f32 {
        match self {
            Self::Sm24 => 24.0,
            Self::Md32 => 32.0,
            Self::Lg36 => 36.0,
        }
    }

    pub(in crate::view) const fn font(self) -> f32 {
        match self {
            Self::Sm24 => FS_SMALL,
            Self::Md32 | Self::Lg36 => 14.0,
        }
    }
}

/// What pressing the button means for accessibility.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::view) enum ButtonSemantics {
    #[default]
    Action,
    Toggle,
    Disclosure,
    Menu,
    Selected,
}

/// Description of one button. Build with `ButtonSpec::new` and chain the builders.
#[derive(Clone, Debug)]
pub(in crate::view) struct ButtonSpec<'a> {
    pub key: &'a str,
    pub label: &'a str,
    pub variant: ButtonVariant,
    pub size: ButtonSize,
    pub enabled: bool,
    pub semantics: ButtonSemantics,
    pub active: bool,
    pub icon: Option<AppIcon>,
    pub hint: Option<&'a str>,
    pub width: Option<f32>,
    pub height: Option<f32>,
    pub font: Option<f32>,
    pub radius: Option<f32>,
    pub fill_override: Option<Color>,
    pub ink_override: Option<Color>,
    pub border_override: Option<Color>,
    pub shadow_xs: bool,
}

impl<'a> ButtonSpec<'a> {
    pub(in crate::view) fn new(key: &'a str, label: &'a str) -> Self {
        Self {
            key,
            label,
            variant: ButtonVariant::Secondary,
            size: ButtonSize::Md32,
            enabled: true,
            semantics: ButtonSemantics::Action,
            active: false,
            icon: None,
            hint: None,
            width: None,
            height: None,
            font: None,
            radius: None,
            fill_override: None,
            ink_override: None,
            border_override: None,
            shadow_xs: false,
        }
    }

    pub(in crate::view) fn variant(mut self, variant: ButtonVariant) -> Self {
        self.variant = variant;
        self
    }

    pub(in crate::view) fn size(mut self, size: ButtonSize) -> Self {
        self.size = size;
        self
    }

    pub(in crate::view) fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub(in crate::view) fn semantics(mut self, semantics: ButtonSemantics) -> Self {
        self.semantics = semantics;
        self
    }

    pub(in crate::view) fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    pub(in crate::view) fn icon(mut self, icon: AppIcon) -> Self {
        self.icon = Some(icon);
        self
    }

    pub(in crate::view) fn hint(mut self, hint: &'a str) -> Self {
        self.hint = Some(hint);
        self
    }

    pub(in crate::view) fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    pub(in crate::view) fn height(mut self, height: f32) -> Self {
        self.height = Some(height);
        self
    }

    pub(in crate::view) fn font(mut self, font: f32) -> Self {
        self.font = Some(font);
        self
    }

    pub(in crate::view) fn radius(mut self, radius: f32) -> Self {
        self.radius = Some(radius);
        self
    }

    pub(in crate::view) fn fill(mut self, fill: Color) -> Self {
        self.fill_override = Some(fill);
        self
    }

    pub(in crate::view) fn ink(mut self, ink: Color) -> Self {
        self.ink_override = Some(ink);
        self
    }

    pub(in crate::view) fn border(mut self, border: Color) -> Self {
        self.border_override = Some(border);
        self
    }

    pub(in crate::view) fn shadow_xs(mut self) -> Self {
        self.shadow_xs = true;
        self
    }
}

/// A stateful button before its press handler is attached. Build with `Button::new(spec)`.
pub(in crate::view) struct Button<'a> {
    spec: ButtonSpec<'a>,
    press: Option<Box<dyn Fn(&mut State) + 'static>>,
}

impl<'a> Button<'a> {
    pub(in crate::view) fn new(spec: ButtonSpec<'a>) -> Self {
        Self { spec, press: None }
    }

    pub(in crate::view) fn on_press(mut self, press: impl Fn(&mut State) + 'static) -> Self {
        self.press = Some(Box::new(press));
        self
    }

    pub(in crate::view) fn build(self, state: &State) -> El {
        let spec = &self.spec;
        let enabled = spec.enabled;
        let hovered = is_hovered(state, spec.key) && enabled;
        let height = spec.height.unwrap_or_else(|| spec.size.height());
        let font = spec.font.unwrap_or_else(|| spec.size.font());
        let radius = spec.radius.unwrap_or(RADIUS_MD);
        let (default_fill, default_ink, default_border) = variant_colors(spec.variant, hovered);
        let fill = spec.fill_override.unwrap_or(default_fill);
        let mut ink = spec.ink_override.unwrap_or(default_ink);
        let border = spec.border_override.unwrap_or(default_border);
        if !enabled {
            ink = Color::rgba(ink.r, ink.g, ink.b, (f32::from(ink.a) * 0.5) as u8);
        }
        let shown = fit_text_weight(spec.label, font, 600.0, lumen_framework::FontWeight::Medium);
        let text_w =
            text_width_px_weight(spec.label, font, lumen_framework::FontWeight::Medium) + 1.0;
        let icon_w = if spec.icon.is_some() { 18.0 } else { 0.0 };
        let hint_w = if spec.hint.is_some() { 26.0 } else { 0.0 };
        let width = spec
            .width
            .unwrap_or_else(|| (text_w + 24.0 + icon_w + hint_w).max(48.0).ceil());
        let mut access = lumen_framework::AccessInfo::default();
        if !enabled {
            access = access.with_disabled(true);
        }
        match spec.semantics {
            ButtonSemantics::Toggle => access = access.with_pressed(spec.active),
            ButtonSemantics::Disclosure => access = access.with_expanded(spec.active),
            ButtonSemantics::Menu => access = access.with_menu_popup(),
            ButtonSemantics::Selected => access = access.with_selected(spec.active),
            ButtonSemantics::Action => {}
        }
        let pad_x = if spec.width.is_some() && width < text_w + 24.0 {
            ((width - text_w) / 2.0).max(0.0)
        } else {
            12.0
        };
        let mut button = row()
            .button(spec.key, spec.label)
            .access(access)
            .focusable(enabled)
            .size(Size::Fixed(width), Size::Fixed(height))
            .fill(fill)
            .border(border, 1.0)
            .radius(radius)
            .padding(Edges::xy(pad_x, 0.0))
            .then_if(spec.shadow_xs, |el| {
                el.shadow(lumen_framework::Shadow::xs())
            })
            .gap(6.0)
            .center();
        if let Some(icon) = spec.icon {
            button = button.child(El::icon(icons::svg(icon), 14.0, ink));
        }
        let line_h = if font >= 14.0 { font + 6.0 } else { font + 4.0 };
        button = button.child(
            El::text(shown, font, ink)
                .medium()
                .size(Size::Fixed(text_w), Size::Fixed(line_h)),
        );
        if let Some(hint) = spec.hint {
            button = button.child(
                row()
                    .size(Size::Fixed(20.0), Size::Fixed(16.0))
                    .radius(4.0)
                    .border(Color::rgba(ink.r, ink.g, ink.b, 64), 1.0)
                    .center()
                    .child(
                        El::text(hint.to_owned(), 10.0, ink)
                            .medium()
                            .size(Size::Fixed(10.0), Size::Fixed(14.0)),
                    ),
            );
        }
        if enabled && let Some(press) = self.press {
            button = button.on_press(move |s: &mut State| press(s));
        }
        button
    }
}

fn variant_colors(variant: ButtonVariant, hovered: bool) -> (Color, Color, Color) {
    match variant {
        ButtonVariant::Primary => {
            let fill = if hovered {
                over(
                    Color::rgba(t().primary.r, t().primary.g, t().primary.b, 230),
                    t().panel_surface,
                )
            } else {
                t().primary
            };
            (fill, t().primary_foreground, Color::TRANSPARENT)
        }
        ButtonVariant::Secondary => (
            if hovered {
                fg_u8(ALPHA_HOVER)
            } else {
                t().secondary
            },
            fg_text(),
            t().border,
        ),
        ButtonVariant::Outline => {
            let fill = if hovered {
                t().accent
            } else if t().dark {
                let input = t().input;
                Color::rgba(input.r, input.g, input.b, (f32::from(input.a) * 0.3) as u8)
            } else {
                Color::TRANSPARENT
            };
            let border = if hovered { t().ring } else { t().input };
            let ink = if hovered {
                t().accent_foreground
            } else {
                fg_text()
            };
            (fill, ink, border)
        }
        ButtonVariant::OutlineQuiet => {
            let i = t().input;
            let wash = |k: f32| Color::rgba(i.r, i.g, i.b, (f32::from(i.a) * k) as u8);
            let fill = if t().dark {
                wash(if hovered { 0.5 } else { 0.3 })
            } else if hovered {
                fg_u8(ALPHA_HOVER)
            } else {
                Color::TRANSPARENT
            };
            (fill, fg_text(), over(i, t().dialog_surface))
        }
        ButtonVariant::Ghost => (
            if hovered {
                fg_u8(ALPHA_HOVER)
            } else {
                Color::TRANSPARENT
            },
            if hovered { fg_text() } else { muted() },
            Color::TRANSPARENT,
        ),
        ButtonVariant::Text => (
            if hovered {
                fg_u8(ALPHA_HOVER)
            } else {
                Color::TRANSPARENT
            },
            fg_text(),
            Color::TRANSPARENT,
        ),
        ButtonVariant::Danger => {
            let fill = if hovered {
                over(
                    Color::rgba(t().destructive.r, t().destructive.g, t().destructive.b, 230),
                    t().panel_surface,
                )
            } else if t().dark {
                over(
                    Color::rgba(t().destructive.r, t().destructive.g, t().destructive.b, 153),
                    t().panel_surface,
                )
            } else {
                t().destructive
            };
            (fill, Color::rgb(255, 255, 255), Color::TRANSPARENT)
        }
        ButtonVariant::DangerOutline => (
            if hovered {
                Color::rgba(t().destructive.r, t().destructive.g, t().destructive.b, 24)
            } else {
                Color::TRANSPARENT
            },
            t().destructive,
            if hovered {
                t().destructive
            } else {
                over(t().destructive, t().card)
            },
        ),
    }
}

/// Convenience build for a shared button with its press handler.
pub(in crate::view) fn button(
    state: &State,
    spec: ButtonSpec<'_>,
    press: impl Fn(&mut State) + 'static,
) -> El {
    Button::new(spec).on_press(press).build(state)
}

/// Icon-button tones.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::view) enum IconButtonTone {
    #[default]
    Ghost,
    Subtle,
    Accent,
    Danger,
}

/// Description of one icon-only button (`Ghost`/`Subtle`/`Accent`/`Danger`, 24/28/32 targets).
#[derive(Clone, Debug)]
pub(in crate::view) struct IconButtonSpec<'a> {
    pub key: &'a str,
    pub label: &'a str,
    pub svg: &'static str,
    pub tone: IconButtonTone,
    pub size: f32,
    pub enabled: bool,
    pub active: bool,
}

impl<'a> IconButtonSpec<'a> {
    pub(in crate::view) fn new(key: &'a str, label: &'a str, svg: &'static str) -> Self {
        Self {
            key,
            label,
            svg,
            tone: IconButtonTone::Ghost,
            size: 24.0,
            enabled: true,
            active: false,
        }
    }

    pub(in crate::view) fn tone(mut self, tone: IconButtonTone) -> Self {
        self.tone = tone;
        self
    }

    pub(in crate::view) fn size(mut self, size: f32) -> Self {
        self.size = size.clamp(24.0, 32.0);
        self
    }

    pub(in crate::view) fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub(in crate::view) fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }
}

/// Build one icon button from `spec`.
pub(in crate::view) fn icon_button(
    state: &State,
    spec: IconButtonSpec<'_>,
    press: impl Fn(&mut State) + 'static,
) -> El {
    let hovered = is_hovered(state, spec.key) && spec.enabled;
    let size = spec.size;
    let (fill, icon_color) = match spec.tone {
        IconButtonTone::Ghost => (
            if hovered {
                fg_u8(ALPHA_HOVER)
            } else {
                Color::TRANSPARENT
            },
            if hovered || spec.active {
                fg_text()
            } else {
                muted()
            },
        ),
        IconButtonTone::Subtle => (if hovered { t().accent } else { t().secondary }, fg_text()),
        IconButtonTone::Accent => (
            if spec.active || hovered {
                t().accent
            } else {
                Color::TRANSPARENT
            },
            if spec.active || hovered {
                t().accent_foreground
            } else {
                fg_text()
            },
        ),
        IconButtonTone::Danger => (
            if hovered {
                Color::rgba(t().destructive.r, t().destructive.g, t().destructive.b, 26)
            } else {
                Color::TRANSPARENT
            },
            if spec.enabled { t().destructive } else { dim() },
        ),
    };
    let icon_color = if spec.enabled { icon_color } else { dim() };
    let icon_size = (size * 0.58).ceil();
    let access = lumen_framework::AccessInfo::default()
        .with_disabled(!spec.enabled)
        .with_pressed(spec.active);
    let mut el = row()
        .button(spec.key, spec.label)
        .access(access)
        .focusable(spec.enabled)
        .size(Size::Fixed(size), Size::Fixed(size))
        .fill(fill)
        .fade_fill()
        .radius(RADIUS_MD)
        .center()
        .child(El::icon(spec.svg, icon_size, icon_color));
    if spec.enabled {
        el = el.on_press(press);
    }
    el
}

/// A dialog footer button: shared `Button` with the reference `snap4` width and 32px height.
pub(in crate::view) struct DialogButton<'a> {
    key: &'a str,
    label: &'a str,
    variant: ButtonVariant,
    font: f32,
    enabled: bool,
    focused: bool,
    press: Option<Box<dyn Fn(&mut State) + 'static>>,
}

impl<'a> DialogButton<'a> {
    pub(in crate::view) fn new(key: &'a str, label: &'a str, variant: ButtonVariant) -> Self {
        Self {
            key,
            label,
            variant,
            font: FS_SMALL,
            enabled: true,
            focused: false,
            press: None,
        }
    }

    pub(in crate::view) fn font(mut self, font: f32) -> Self {
        self.font = font;
        self
    }

    pub(in crate::view) fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub(in crate::view) fn focused(mut self, focused: bool) -> Self {
        self.focused = focused;
        self
    }

    pub(in crate::view) fn on_press(mut self, press: impl Fn(&mut State) + 'static) -> Self {
        self.press = Some(Box::new(press));
        self
    }

    pub(in crate::view) fn build(self, state: &State) -> El {
        let text_w =
            text_width_px_weight(self.label, self.font, lumen_framework::FontWeight::Medium);
        let width = ((text_w + 24.0).max(52.0) / 4.0).ceil() * 4.0;
        let mut spec = ButtonSpec::new(self.key, self.label)
            .variant(self.variant)
            .size(ButtonSize::Md32)
            .height(32.0)
            .width(width)
            .font(self.font)
            .enabled(self.enabled)
            .radius(RADIUS_MD)
            .border(if self.focused {
                t().ring
            } else {
                Color::TRANSPARENT
            });
        // Ghost dialog buttons keep their transparent fill even when focused.
        if self.focused && self.variant == ButtonVariant::Ghost {
            spec = spec.border(t().ring);
        }
        let mut b = Button::new(spec);
        if let Some(press) = self.press {
            b = b.on_press(move |s: &mut State| press(s));
        }
        b.build(state)
    }
}

/// A right-aligned dialog footer row with the shared 32px action height.
pub(in crate::view) struct DialogFooter {
    width: f32,
    buttons: Vec<El>,
}

impl DialogFooter {
    pub(in crate::view) fn new(width: f32) -> Self {
        Self {
            width,
            buttons: Vec::new(),
        }
    }

    /// Grow to the available width (the shell dialog footer's original layout).
    pub(in crate::view) fn grow() -> Self {
        Self {
            width: 0.0,
            buttons: Vec::new(),
        }
    }

    pub(in crate::view) fn button(mut self, button: El) -> Self {
        self.buttons.push(button);
        self
    }

    pub(in crate::view) fn buttons(mut self, buttons: Vec<El>) -> Self {
        self.buttons.extend(buttons);
        self
    }

    pub(in crate::view) fn build(self) -> (El, f32) {
        let width = if self.width <= 0.0 {
            Size::Grow(1.0)
        } else {
            Size::Fixed(self.width)
        };
        let mut row_el = row()
            .size(width, Size::Fixed(32.0))
            .gap(8.0)
            .align(Align::Center)
            .child(crate::view::widgets::spacer());
        for button in self.buttons {
            row_el = row_el.child(button);
        }
        (row_el, 32.0)
    }
}

/// Build a right-aligned dialog footer row from its button list.
pub(in crate::view) fn dialog_footer(width: f32, buttons: Vec<El>) -> (El, f32) {
    DialogFooter::new(width).buttons(buttons).build()
}

/// Compatibility build for dialog buttons used by product overlays: `(state, key, label, tone,
/// focused, press)` with the shared 32px `DialogButton`.
pub(in crate::view) fn dialog_button(
    state: &State,
    key: &str,
    label: &str,
    tone: ButtonVariant,
    focused: bool,
    press: impl Fn(&mut State) + 'static,
) -> El {
    DialogButton::new(key, label, tone)
        .focused(focused)
        .on_press(press)
        .build(state)
}

/// [`dialog_button`] at a custom font size.
pub(in crate::view) fn dialog_button_sized(
    state: &State,
    key: &str,
    label: &str,
    tone: ButtonVariant,
    focused: bool,
    font: f32,
    press: impl Fn(&mut State) + 'static,
) -> El {
    DialogButton::new(key, label, tone)
        .font(font)
        .focused(focused)
        .on_press(press)
        .build(state)
}
