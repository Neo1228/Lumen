//! Shared button controls: `ButtonSpec`/`Button`, `IconButtonSpec`, `DialogButton` and
//! `DialogFooter`. Variants mirror the reference button set; sizes and semantics are explicit so
//! call sites keep their existing pixels while sharing the state/hover/a11y logic.
#![allow(clippy::type_complexity, reason = "boxed press handlers")]

use crate::icons::{self, AppIcon};
use crate::theme_tokens::fg_u8;
use crate::view::prelude::*;
use crate::view::text::{fit_text_weight, text_width_px, text_width_px_weight};
use crate::view::theme::{
    ALPHA_HOVER, CONTROL_LG, CONTROL_SM, CONTROL_XL, CONTROL_XS, FS_BODY, FS_MD, FS_SMALL, FS_TINY,
    RADIUS_MD, control_border, dim, disabled, fg_text, muted, over, readable_ink, state_selected,
    wash,
};
use crate::view::widgets::{ElExt, is_hovered, loading_spinner};

/// Visual variants of the shared button.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[allow(dead_code, reason = "reference variant set, adopted per call site")]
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
    /// A settings control: the faint input fill and rim, the accent wash and ring on hover.
    Control,
}

/// Reference button sizes (20, 24, 32 and 36 px high).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[allow(dead_code, reason = "reference variant set, adopted per call site")]
pub(in crate::view) enum ButtonSize {
    /// Inline actions inside a dense row.
    Xs20,
    Sm24,
    #[default]
    Md32,
    Lg36,
}

impl ButtonSize {
    pub(in crate::view) const fn height(self) -> f32 {
        match self {
            Self::Xs20 => CONTROL_XS,
            Self::Sm24 => CONTROL_SM,
            Self::Md32 => CONTROL_LG,
            Self::Lg36 => CONTROL_XL,
        }
    }

    pub(in crate::view) const fn font(self) -> f32 {
        match self {
            Self::Xs20 => FS_TINY,
            Self::Sm24 => FS_SMALL,
            Self::Md32 | Self::Lg36 => FS_MD,
        }
    }
}

/// The one dialog spec: every modal uses this padding, block gap and title box. Body text is
/// `FS_BODY` and the footer is a right-aligned row of [`DialogButton`]s: Cancel (`Outline`), then
/// the confirming action (`Primary`, or `Danger` when it destroys something).
pub(in crate::view) const DIALOG_PAD: f32 = 24.0;
pub(in crate::view) const DIALOG_GAP: f32 = 16.0;
pub(in crate::view) const DIALOG_TITLE_PX: f32 = crate::view::theme::FS_XL;
pub(in crate::view) const DIALOG_TITLE_LINE: f32 = 24.0;

/// What pressing the button means for accessibility.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[allow(dead_code, reason = "reference variant set, adopted per call site")]
pub(in crate::view) enum ButtonSemantics {
    #[default]
    Action,
    Toggle,
    Disclosure,
    Menu,
    Selected,
    /// One of a set of filter chips, or an on/off mode switch.
    Checked,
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
    /// Work started by this button is still running: spinner, no press.
    pub busy: bool,
    /// Marks the control invalid: destructive border and `aria-invalid`.
    pub invalid: bool,
    /// Accessible name, when it says more than the visible label.
    pub name: Option<&'a str>,
    pub icon_size: Option<f32>,
    /// A glyph outside [`AppIcon`], in place of `icon`.
    pub svg: Option<&'static str>,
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
            invalid: false,
            busy: false,
            name: None,
            icon_size: None,
            svg: None,
        }
    }

    pub(in crate::view) fn svg(mut self, svg: &'static str) -> Self {
        self.svg = Some(svg);
        self
    }

    pub(in crate::view) fn name(mut self, name: &'a str) -> Self {
        self.name = Some(name);
        self
    }

    pub(in crate::view) fn semantics(mut self, semantics: ButtonSemantics, active: bool) -> Self {
        self.semantics = semantics;
        self.active = active;
        self
    }

    pub(in crate::view) fn icon_size(mut self, icon_size: f32) -> Self {
        self.icon_size = Some(icon_size);
        self
    }

    /// One of a set that is chosen now: the selected fill, announced as selected.
    #[cfg_attr(not(test), allow(dead_code, reason = "adopted as filter rows migrate"))]
    pub(in crate::view) fn selected(self, selected: bool) -> Self {
        let spec = self.semantics(ButtonSemantics::Selected, selected);
        if selected {
            spec.fill(state_selected()).ink(fg_text())
        } else {
            spec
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

    #[allow(
        dead_code,
        reason = "kit state; dialogs adopt it as they gain in-flight flags"
    )]
    pub(in crate::view) fn busy(mut self, busy: bool) -> Self {
        self.busy = busy;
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
        let enabled = spec.enabled && !spec.busy;
        let hovered = is_hovered(state, spec.key) && enabled;
        let height = spec.height.unwrap_or_else(|| spec.size.height());
        let font = spec.font.unwrap_or_else(|| spec.size.font());
        let radius = spec.radius.unwrap_or(RADIUS_MD);
        let (default_fill, default_ink, default_border) = variant_colors(spec.variant, hovered);
        let mut fill = spec.fill_override.unwrap_or(default_fill);
        let mut ink = spec.ink_override.unwrap_or(default_ink);
        let mut border = spec.border_override.unwrap_or(default_border);
        if spec.invalid {
            border = t().destructive;
        }
        if !enabled {
            // The whole control fades (`disabled:opacity-50`): a full-strength primary fill under
            // faded ink still read as pressable.
            fill = disabled(fill);
            border = disabled(border);
            ink = disabled(ink);
        }
        let glyph_size = spec.icon_size.unwrap_or(14.0);
        let glyph = spec.svg.or_else(|| spec.icon.map(icons::svg));
        let icon_w = if glyph.is_some() || spec.busy {
            glyph_size + 6.0
        } else {
            0.0
        };
        let hint_w = if spec.hint.is_some() { 26.0 } else { 0.0 };
        // A fixed width narrower than its label ellipsizes it instead of spilling.
        let budget = spec
            .width
            .map_or(600.0, |w| (w - 8.0 - icon_w - hint_w).max(8.0));
        let shown = fit_text_weight(
            spec.label,
            font,
            budget,
            lumen_framework::FontWeight::Medium,
        );
        let text_w = text_width_px_weight(&shown, font, lumen_framework::FontWeight::Medium) + 1.0;
        let width = spec
            .width
            .unwrap_or_else(|| (text_w + 24.0 + icon_w + hint_w).max(48.0).ceil());
        let mut access = lumen_framework::AccessInfo::default();
        if !enabled {
            access = access.with_disabled(true);
        }
        if spec.invalid {
            access = access.with_invalid(true);
        }
        if spec.busy {
            access = access.with_live(lumen_framework::Live::Polite);
        }
        match spec.semantics {
            ButtonSemantics::Toggle => access = access.with_pressed(spec.active),
            ButtonSemantics::Disclosure => access = access.with_expanded(spec.active),
            ButtonSemantics::Menu => access = access.with_menu_popup(),
            ButtonSemantics::Selected => access = access.with_selected(spec.active),
            ButtonSemantics::Action | ButtonSemantics::Checked => {}
        }
        let content_w = text_w + icon_w + hint_w;
        let pad_x = if width < content_w + 24.0 {
            (((width - content_w) / 4.0).floor() * 2.0).max(0.0)
        } else {
            12.0
        };
        let mut button = row()
            .button(spec.key, spec.name.unwrap_or(spec.label))
            .access(access)
            .focusable(enabled)
            .size(Size::Fixed(width), Size::Fixed(height))
            .fill(fill)
            .fade_fill()
            .border(border, 1.0)
            .radius(radius)
            .padding(Edges::xy(pad_x, 0.0))
            .then_if(spec.shadow_xs, |el| {
                el.shadow(crate::view::theme::Elevation::Card.shadow())
            })
            .gap(6.0)
            .center();
        if spec.busy {
            button = button.child(loading_spinner(14.0, ink));
        } else if let Some(glyph) = glyph {
            button = button.child(El::icon(glyph, glyph_size, ink));
        }
        if spec.semantics == ButtonSemantics::Checked {
            button = button.checked(spec.active);
        }
        let line_h = if font >= 14.0 { font + 6.0 } else { font + 4.0 };
        if !spec.label.is_empty() {
            button = button.child(
                El::text(shown, font, ink)
                    .medium()
                    .size(Size::Fixed(text_w), Size::Fixed(line_h)),
            );
        }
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
        ButtonVariant::Control => (
            if hovered {
                t().accent
            } else {
                crate::view::settings::fields::control_fill()
            },
            fg_text(),
            if hovered { t().ring } else { control_border() },
        ),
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
            // Ink follows the fill: dark mode lightens the fill on hover, which flips the best
            // ink from white to the destructive foreground.
            let ink = readable_ink(
                fill,
                &[Color::rgb(255, 255, 255), t().destructive_foreground],
            );
            (fill, ink, Color::TRANSPARENT)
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

/// Icon-button tones.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[allow(dead_code, reason = "reference variant set, adopted per call site")]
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
    pub busy: bool,
    /// Painted square inside the 24px pointer target, for glyph chips smaller than the target.
    pub chip: Option<f32>,
    pub icon_size: Option<f32>,
    pub radius: Option<f32>,
    pub ink_override: Option<Color>,
    pub fill_override: Option<Color>,
    /// Glyph colour while neither hovered nor active, when the tone's own does not fit.
    pub rest_ink: Option<Color>,
    /// An on/off switch reports its state.
    pub checked: Option<bool>,
    /// Glyph colour while disabled, where the default dim still reads as pressable.
    pub disabled_ink: Option<Color>,
}

impl<'a> IconButtonSpec<'a> {
    pub(in crate::view) fn tone(mut self, tone: IconButtonTone) -> Self {
        self.tone = tone;
        self
    }

    pub(in crate::view) fn rest_ink(mut self, ink: Color) -> Self {
        self.rest_ink = Some(ink);
        self
    }

    pub(in crate::view) fn disabled_ink(mut self, ink: Color) -> Self {
        self.disabled_ink = Some(ink);
        self
    }

    pub(in crate::view) fn checked(mut self, on: bool) -> Self {
        self.checked = Some(on);
        self
    }

    pub(in crate::view) fn new(key: &'a str, label: &'a str, svg: &'static str) -> Self {
        Self {
            key,
            label,
            svg,
            tone: IconButtonTone::Ghost,
            size: 24.0,
            enabled: true,
            active: false,
            busy: false,
            chip: None,
            icon_size: None,
            radius: None,
            ink_override: None,
            fill_override: None,
            rest_ink: None,
            checked: None,
            disabled_ink: None,
        }
    }

    pub(in crate::view) fn size(mut self, size: f32) -> Self {
        self.size = size.max(24.0);
        self
    }

    pub(in crate::view) fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// A toggle that is on.
    #[allow(dead_code, reason = "kit state for toolbar toggles")]
    pub(in crate::view) fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    /// Work started by this button is still running: spinner, no press.
    pub(in crate::view) fn busy(mut self, busy: bool) -> Self {
        self.busy = busy;
        self
    }

    pub(in crate::view) fn chip(mut self, chip: f32) -> Self {
        self.chip = Some(chip);
        self
    }

    pub(in crate::view) fn icon_size(mut self, icon_size: f32) -> Self {
        self.icon_size = Some(icon_size);
        self
    }

    pub(in crate::view) fn radius(mut self, radius: f32) -> Self {
        self.radius = Some(radius);
        self
    }

    /// Glyph colour at rest and on hover.
    pub(in crate::view) fn ink(mut self, ink: Color) -> Self {
        self.ink_override = Some(ink);
        self
    }

    /// The fill, hover included, when the tone's own does not fit the surface.
    pub(in crate::view) fn fill(mut self, fill: Color) -> Self {
        self.fill_override = Some(fill);
        self
    }
}

/// Build one icon button from `spec`.
pub(in crate::view) fn icon_button(
    state: &State,
    spec: IconButtonSpec<'_>,
    press: impl Fn(&mut State) + 'static,
) -> El {
    let live = spec.enabled && !spec.busy;
    let hovered = is_hovered(state, spec.key) && live;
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
    let icon_color = match spec.rest_ink {
        Some(ink) if !hovered && !spec.active => ink,
        _ => spec.ink_override.unwrap_or(icon_color),
    };
    let icon_color = if spec.enabled {
        icon_color
    } else {
        spec.disabled_ink.unwrap_or_else(dim)
    };
    let fill = spec.fill_override.unwrap_or(fill);
    let icon_size = spec.icon_size.unwrap_or_else(|| (size * 0.58).ceil());
    let mut access = lumen_framework::AccessInfo::default().with_disabled(!live);
    // Only a toggle reports a pressed state.
    if spec.active {
        access = access.with_pressed(true);
    }
    if spec.busy {
        access = access.with_live(lumen_framework::Live::Polite);
    }
    let glyph = if spec.busy {
        loading_spinner(icon_size, icon_color)
    } else {
        El::icon(spec.svg, icon_size, icon_color)
    };
    let radius = spec.radius.unwrap_or(RADIUS_MD);
    let target = row()
        .button(spec.key, spec.label)
        .access(access)
        .focusable(spec.enabled)
        .size(Size::Fixed(size), Size::Fixed(size))
        .center();
    let mut el = match spec.chip {
        Some(chip) => target.radius(radius).child(
            row()
                .size(Size::Fixed(chip), Size::Fixed(chip))
                .fill(fill)
                .fade_fill()
                .radius(radius)
                .center()
                .child(glyph),
        ),
        None => target.fill(fill).fade_fill().radius(radius).child(glyph),
    };
    if let Some(on) = spec.checked {
        el = el.checked(on);
    }
    if live {
        el = el.on_press(press);
    }
    el
}

/// Side of a row's "⋯" button: the 24px minimum target plus a margin of error.
pub(in crate::view) const OVERFLOW_W: f32 = 28.0;

/// A list row's "⋯" button: opens the row's menu (`State::context_menu_entries` for `key`),
/// which a right-click on the row and the Menu key or Shift+F10 open as well.
pub(in crate::view) fn row_overflow(state: &State, key: &str, name: &str) -> El {
    let label = crate::view::i18n::tr_args(
        "ui_polish.row_more",
        &[("name", lumen_i18n::Arg::Str(name))],
    );
    let spec = IconButtonSpec::new(key, &label, icons::svg(AppIcon::Ellipsis))
        .size(OVERFLOW_W)
        .icon_size(16.0)
        .ink(fg_text())
        .radius(RADIUS_MD);
    let menu_key = key.to_owned();
    icon_button(state, spec, move |s: &mut State| s.open_row_menu(&menu_key))
        .access(lumen_framework::AccessInfo::default().with_menu_popup())
}

/// A dialog footer button: shared `Button` with the reference `snap4` width and 32px height.
pub(in crate::view) struct DialogButton<'a> {
    busy: bool,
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
            busy: false,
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

    /// The dialog's work is running: a spinner shows and the button cannot be pressed again.
    #[cfg_attr(not(test), allow(dead_code, reason = "adopted as dialogs migrate"))]
    pub(in crate::view) fn busy(mut self, busy: bool) -> Self {
        self.busy = busy;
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
            .busy(self.busy)
            .radius(RADIUS_MD);
        if self.variant == ButtonVariant::Ghost {
            spec = spec.ink(muted());
        }
        // The focus ring replaces the variant's own border.
        if self.focused {
            spec = spec.border(t().ring);
        }
        let mut b = Button::new(spec);
        if let Some(press) = self.press {
            b = b.on_press(move |s: &mut State| press(s));
        }
        b.build(state)
    }
}

/// The 32px `sm` action of a dialog or card footer: [`DialogButton`] with its enabled state.
pub(in crate::view) fn footer_button(
    state: &State,
    key: &str,
    label: &str,
    variant: ButtonVariant,
    enabled: bool,
    press: impl Fn(&mut State) + 'static,
) -> El {
    DialogButton::new(key, label, variant)
        .enabled(enabled)
        .on_press(press)
        .build(state)
}

/// A right-aligned dialog footer row with the shared 32px action height.
pub(in crate::view) struct DialogFooter {
    width: f32,
    buttons: Vec<El>,
}

impl DialogFooter {
    /// Grow to the available width (the shell dialog footer's original layout).
    pub(in crate::view) fn grow() -> Self {
        Self {
            width: 0.0,
            buttons: Vec::new(),
        }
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

/// A destructive action that asks twice: it reads `confirm` in the destructive tone once
/// `armed`, and the second press does the work. State owns the armed flag and disarms it on
/// other input. Loss of data that cannot be undone uses a dialog instead.
pub(in crate::view) struct ConfirmButton<'a> {
    pub key: &'a str,
    pub label: &'a str,
    /// The words of the armed button.
    pub confirm: &'a str,
    pub armed: bool,
    pub height: f32,
}

impl ConfirmButton<'_> {
    pub(in crate::view) fn build(&self, state: &State, press: impl Fn(&mut State) + 'static) -> El {
        self.button(state, None, press)
    }

    /// [`ConfirmButton::build`] with a spoken name that says more than the visible words, such
    /// as what gets removed. Pass the armed wording while `armed`.
    #[cfg_attr(
        not(test),
        allow(dead_code, reason = "adopted as confirm rows migrate")
    )]
    pub(in crate::view) fn build_named(
        &self,
        state: &State,
        access_label: &str,
        press: impl Fn(&mut State) + 'static,
    ) -> El {
        self.button(state, Some(access_label), press)
    }

    fn button(
        &self,
        state: &State,
        access_label: Option<&str>,
        press: impl Fn(&mut State) + 'static,
    ) -> El {
        let shown = if self.armed { self.confirm } else { self.label };
        let width = (text_width_px(shown, FS_BODY, true) + 26.0)
            .ceil()
            .max(48.0);
        let hovered = is_hovered(state, self.key);
        let tint = t().destructive;
        let hot = self.armed || hovered;
        let fill = if self.armed {
            wash(tint, 40)
        } else if hovered {
            wash(tint, 24)
        } else {
            Color::TRANSPARENT
        };
        let spec = ButtonSpec::new(self.key, shown)
            .variant(ButtonVariant::DangerOutline)
            .size(ButtonSize::Md32)
            .height(self.height)
            .width(width)
            .font(FS_BODY)
            .radius(RADIUS_MD)
            .ink(if hot { tint } else { muted() })
            .fill(fill)
            .border(if hot { tint } else { control_border() });
        let spec = match access_label {
            Some(name) => spec.name(name),
            None => spec,
        };
        Button::new(spec).on_press(press).build(state)
    }
}

/// The close X in a dialog's top-right corner: one size, ink and hover wash for every dialog.
pub(in crate::view) fn dialog_close(
    state: &State,
    key: &str,
    label: &str,
    press: impl Fn(&mut State) + 'static,
) -> El {
    let spec = IconButtonSpec::new(key, label, icons::svg(AppIcon::Close))
        .size(28.0)
        .icon_size(16.0)
        .ink(muted())
        .radius(RADIUS_MD);
    icon_button(state, spec, press)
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

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> State {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-widgets", "controls");
        State::new_with_data_dir(dir.to_path_buf())
    }

    #[test]
    fn a_selected_button_is_filled_and_announced_as_selected() {
        let state = state();
        let chosen = Button::new(ButtonSpec::new("b.one", "One").selected(true)).build(&state);
        assert_eq!(chosen.style.fill, Some(state_selected()));
        assert_eq!(
            chosen.access.as_deref().and_then(|access| access.selected),
            Some(true)
        );
        let other = Button::new(ButtonSpec::new("b.two", "Two").selected(false)).build(&state);
        assert_ne!(other.style.fill, Some(state_selected()));
    }

    #[test]
    fn a_busy_dialog_button_is_disabled_and_shows_a_spinner() {
        let state = state();
        let button = DialogButton::new("d.ok", "Save", ButtonVariant::Primary)
            .busy(true)
            .on_press(|_| {})
            .build(&state);
        assert!(!button.focusable);
        assert!(
            button
                .access
                .as_deref()
                .is_some_and(|access| access.disabled)
        );
        assert_eq!(button.children.len(), 2, "spinner and label");
    }

    #[test]
    fn a_confirm_button_speaks_its_visible_words_unless_named() {
        let state = state();
        let confirm = ConfirmButton {
            key: "c.remove",
            label: "Remove",
            confirm: "Press again",
            armed: false,
            height: 32.0,
        };
        let plain = confirm.build(&state, |_| {});
        assert_eq!(plain.label.as_deref(), Some("Remove"));
        let named = confirm.build_named(&state, "Remove project", |_| {});
        assert_eq!(named.label.as_deref(), Some("Remove project"));
        assert_eq!(named.style.width, plain.style.width);
    }

    #[test]
    fn button_heights_follow_the_control_scale() {
        for (size, height) in [
            (ButtonSize::Xs20, 20.0),
            (ButtonSize::Sm24, 24.0),
            (ButtonSize::Md32, 32.0),
            (ButtonSize::Lg36, 36.0),
        ] {
            assert_eq!(size.height(), height);
        }
    }
}
