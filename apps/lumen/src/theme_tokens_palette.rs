//! The stock dark and light palettes, derived in OKLCH. `docs/design/colour.md` states the method.
//!
//! Neutrals sit on one hue with a slight chroma, at fixed lightness steps. The accent is the ink
//! of the Lumen mark. Lightness of the steps that must separate from something (field borders, the
//! focus ring, secondary text, state and syntax colours) is the first value in 0.001 steps that
//! meets the contrast ratio named beside it; the token tests recompute every pair.

use super::ThemeTokens;
use lumen_framework::Color;

/// Hue of the neutrals, in OKLCH degrees: the grey of the project's own site, set to match the
/// mark (`website/src/styles/custom.css`).
const HUE: f32 = 286.0;
/// Chroma of the neutrals: a tint that is visible beside a pure grey but names no colour.
const CHROMA: f32 = 0.006;

/// Lightness of the neutral steps of one theme.
struct Steps {
    canvas: f32,
    raised: f32,
    side: f32,
    frame: f32,
    fill: f32,
    selected: f32,
    /// 3:1 against every step above: the edge of a field or an off switch.
    strong: f32,
    /// 4.5:1 against a selected row under the pointer: the faintest text.
    subtle: f32,
    /// 5.4:1 against a selected row under the pointer: secondary text.
    muted: f32,
    body: f32,
    text: f32,
}

const DARK_STEPS: Steps = Steps {
    canvas: 0.145,
    raised: 0.205,
    side: 0.205,
    frame: 0.260,
    fill: 0.240,
    selected: 0.310,
    strong: 0.580,
    subtle: 0.725,
    muted: 0.770,
    body: 0.885,
    text: 0.955,
};

const LIGHT_STEPS: Steps = Steps {
    canvas: 1.000,
    raised: 1.000,
    side: 0.985,
    frame: 0.970,
    fill: 0.970,
    selected: 0.925,
    strong: 0.609,
    subtle: 0.484,
    muted: 0.445,
    body: 0.300,
    text: 0.180,
};

/// The two inks of the Lumen mark (`assets/lumen-mark-dark.svg`, `assets/lumen-mark.svg`).
const MARK_ON_DARK: Color = Color::rgb(0xe6, 0xe6, 0xe6);
const MARK_ON_LIGHT: Color = Color::rgb(0x30, 0x30, 0x30);

/// Hue and chroma of the colours that carry a state, and their lightness per theme. Each
/// lightness is 4.5:1 or more on every surface, on its own 15% tint, and (`success`, `danger`) on
/// the added or removed wash.
struct Hue {
    hue: f32,
    chroma: f32,
    dark: f32,
    light: f32,
}

const fn hue(hue: f32, chroma: f32, dark: f32, light: f32) -> Hue {
    Hue {
        hue,
        chroma,
        dark,
        light,
    }
}

const DANGER: Hue = hue(25.0, 0.17, 0.697, 0.517);
const SUCCESS: Hue = hue(150.0, 0.14, 0.679, 0.490);
const WARNING: Hue = hue(75.0, 0.14, 0.683, 0.513);
const INFO: Hue = hue(255.0, 0.15, 0.679, 0.511);
const IMPORTANT: Hue = hue(300.0, 0.15, 0.691, 0.525);

/// Diff washes: a blue-green for added lines and a red-orange for removed lines, apart in hue and
/// in lightness so that red-green colour blindness still tells them apart.
const ADDED: Hue = hue(180.0, 0.14, 0.800, 0.700);
const REMOVED: Hue = hue(35.0, 0.17, 0.600, 0.500);

/// Syntax hues, each 4.6:1 or more on the canvas, the panels, code fills and both diff washes.
const CODE_KEYWORD: Hue = hue(255.0, 0.13, 0.700, 0.493);
const CODE_STRING: Hue = hue(45.0, 0.11, 0.710, 0.501);
const CODE_NUMBER: Hue = hue(135.0, 0.09, 0.692, 0.482);
const CODE_COMMENT: Hue = hue(140.0, 0.05, 0.694, 0.485);
const CODE_FUNCTION: Hue = hue(95.0, 0.10, 0.700, 0.491);
const CODE_CONTROL: Hue = hue(330.0, 0.13, 0.716, 0.508);
const CODE_VARIABLE: Hue = hue(235.0, 0.09, 0.694, 0.488);
const CODE_CONSTANT: Hue = hue(250.0, 0.13, 0.698, 0.492);
const CODE_TYPE: Hue = hue(180.0, 0.10, 0.687, 0.481);

/// Linear sRGB of an OKLCH colour (Björn Ottosson's Oklab matrices).
fn oklch_linear(l: f32, c: f32, h: f32) -> [f32; 3] {
    let (a, b) = (c * h.to_radians().cos(), c * h.to_radians().sin());
    let long = (l + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let medium = (l - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let short = (l - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    [
        4.076_741_7 * long - 3.307_711_6 * medium + 0.230_969_93 * short,
        -1.268_438 * long + 2.609_757_4 * medium - 0.341_319_4 * short,
        -0.004_196_086_3 * long - 0.703_418_6 * medium + 1.707_614_7 * short,
    ]
}

/// The sRGB colour of `oklch(l c h)`; chroma drops in 0.002 steps until it fits the gamut.
fn oklch(l: f32, c: f32, h: f32) -> Color {
    let mut chroma = c;
    let linear = loop {
        let linear = oklch_linear(l, chroma, h);
        if chroma <= 0.0 || linear.iter().all(|v| (-1e-4..=1.0 + 1e-4).contains(v)) {
            break linear;
        }
        chroma -= 0.002;
    };
    let [r, g, b] = linear.map(|v| {
        let v = v.clamp(0.0, 1.0);
        let encoded = if v <= 0.003_130_8 {
            12.92 * v
        } else {
            1.055 * v.powf(1.0 / 2.4) - 0.055
        };
        (encoded * 255.0).round() as u8
    });
    Color::rgb(r, g, b)
}

impl ThemeTokens {
    pub(crate) fn dark() -> Self {
        Self::build(true, &DARK_STEPS)
    }

    pub(crate) fn light() -> Self {
        Self::build(false, &LIGHT_STEPS)
    }

    fn build(dark: bool, steps: &Steps) -> Self {
        let grey = |l: f32| oklch(l, CHROMA, HUE);
        let pick = |h: &Hue| oklch(if dark { h.dark } else { h.light }, h.chroma, h.hue);
        let text = grey(steps.text);
        let wash = |alpha: u8| Color::rgba(text.r, text.g, text.b, alpha);
        let tint = |h: &Hue, alpha: u8| {
            let c = pick(h);
            Color::rgba(c.r, c.g, c.b, alpha)
        };
        let diff_alpha = if dark { 46 } else { 41 };
        Self {
            dark,
            surface: grey(steps.canvas),
            surface_raised: grey(steps.raised),
            surface_side: grey(steps.side),
            surface_frame: grey(steps.frame),
            fill: grey(steps.fill),
            selected: grey(steps.selected),
            hover: wash(15),
            wash: wash(if dark { 38 } else { 26 }),
            border: wash(if dark { 20 } else { 26 }),
            border_raised: wash(41),
            border_strong: grey(steps.strong),
            // 3:1 on every surface and against the field border it replaces.
            ring: if dark { MARK_ON_DARK } else { MARK_ON_LIGHT },
            text,
            text_body: grey(steps.body),
            text_muted: grey(steps.muted),
            text_subtle: grey(steps.subtle),
            accent: if dark { MARK_ON_DARK } else { MARK_ON_LIGHT },
            on_accent: grey(if dark {
                steps.canvas
            } else {
                LIGHT_STEPS.canvas
            }),
            danger: pick(&DANGER),
            on_danger: grey(if dark {
                steps.canvas
            } else {
                LIGHT_STEPS.canvas
            }),
            success: pick(&SUCCESS),
            warning: pick(&WARNING),
            info: pick(&INFO),
            important: pick(&IMPORTANT),
            diff_added: tint(&ADDED, diff_alpha),
            diff_removed: tint(&REMOVED, diff_alpha),
            code_keyword: pick(&CODE_KEYWORD),
            code_string: pick(&CODE_STRING),
            code_number: pick(&CODE_NUMBER),
            code_comment: pick(&CODE_COMMENT),
            code_function: pick(&CODE_FUNCTION),
            code_control: pick(&CODE_CONTROL),
            code_variable: pick(&CODE_VARIABLE),
            code_constant: pick(&CODE_CONSTANT),
            code_type: pick(&CODE_TYPE),
        }
    }
}
