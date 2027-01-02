//! Sizes in the views come from the scale (`docs/design/scale.md`), the shared kit included.
//!
//! Each kind of size is checked against its own list: a text size against the type scale, a radius
//! against the radii. A value is followed through simple sums of numbers and tokens, through the
//! constants and `let` values of its file, and into struct fields named after a size. There is no
//! baseline: an exception carries `// token-ignore: <reason>` on its line and is listed in the
//! document. What the scanner cannot evaluate (a measured width, a call) it leaves alone.

use super::token_guard::{SIZE_ARGS, active_lines, collect, top_level_args, view_root};
use std::collections::BTreeMap;
use std::fs;

/// Files that draw a picture out of boxes, not an interface.
const DRAWINGS: [&str; 2] = ["settings/surface_tiles.rs", "shell/pet.rs"];
/// Heights from the two-line row (44 px) up hold several lines; they only keep the 4 px grid.
const COMPOSED_FROM: f32 = 44.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Text,
    Line,
    Space,
    Radius,
    Icon,
    Height,
}

impl Kind {
    fn steps(self) -> &'static [f32] {
        match self {
            Self::Text => &[11.0, 12.0, 13.0, 14.0, 18.0, 24.0],
            Self::Line => &[16.0, 18.0, 20.0, 24.0, 32.0],
            Self::Space => &[0.0, 1.0, 2.0, 4.0, 6.0, 8.0, 12.0, 16.0, 20.0, 24.0, 32.0],
            Self::Radius => &[0.0, 4.0, 6.0, 8.0, 12.0, 999.0],
            Self::Icon => &[12.0, 14.0, 16.0, 20.0],
            // Controls and lines, and the dots, bars and rules inside them.
            Self::Height => &[
                0.0, 1.0, 2.0, 4.0, 6.0, 8.0, 12.0, 14.0, 16.0, 20.0, 24.0, 28.0, 32.0,
            ],
        }
    }

    fn allows(self, value: f32) -> bool {
        let composed = self == Self::Height && value >= COMPOSED_FROM && (value % 4.0).abs() < 1e-3;
        composed || self.steps().iter().any(|step| (step - value).abs() < 1e-3)
    }
}

/// Calls that take sizes, with the position and the kind of each.
const CALLS: [(&str, &[(usize, Kind)]); 22] = [
    (".size(", &[(1, Kind::Height)]),
    (".size_px(", &[(1, Kind::Height)]),
    (".height(", &[(0, Kind::Height)]),
    (".font(", &[(0, Kind::Text)]),
    (".gap(", &[(0, Kind::Space)]),
    (".radius(", &[(0, Kind::Radius)]),
    (".icon_size(", &[(0, Kind::Icon)]),
    ("Edges::all(", &[(0, Kind::Space)]),
    ("Edges::xy(", &[(0, Kind::Space), (1, Kind::Space)]),
    (
        "edges(",
        &[
            (0, Kind::Space),
            (1, Kind::Space),
            (2, Kind::Space),
            (3, Kind::Space),
        ],
    ),
    ("El::text(", &[(1, Kind::Text)]),
    ("El::mono(", &[(1, Kind::Text)]),
    ("fixed_label(", &[(1, Kind::Text), (3, Kind::Line)]),
    ("fixed_label_medium(", &[(1, Kind::Text), (3, Kind::Line)]),
    ("fixed_label_semibold(", &[(1, Kind::Text), (3, Kind::Line)]),
    ("sized_label(", &[(1, Kind::Text), (3, Kind::Line)]),
    ("line_label(", &[(1, Kind::Text)]),
    ("line_label_medium(", &[(1, Kind::Text)]),
    ("line_label_semibold(", &[(1, Kind::Text)]),
    ("paragraph(", &[(1, Kind::Text), (4, Kind::Line)]),
    ("text_line(", &[(1, Kind::Text)]),
    ("search_field(", &[(5, Kind::Height)]),
];

/// Struct fields that hold a size.
const FIELDS: [(&str, Kind); 13] = [
    ("height", Kind::Height),
    ("font", Kind::Text),
    ("font_size", Kind::Text),
    ("line_h", Kind::Line),
    ("radius", Kind::Radius),
    ("pad", Kind::Space),
    ("pad_x", Kind::Space),
    ("pad_y", Kind::Space),
    ("padding", Kind::Space),
    ("gap", Kind::Space),
    ("icon", Kind::Icon),
    ("icon_size", Kind::Icon),
    ("icon_px", Kind::Icon),
];

/// What the name of a constant says it is. A constant with another name is checked where a call
/// uses it.
fn kind_of_constant(name: &str) -> Option<Kind> {
    let has = |words: &[&str]| words.iter().any(|word| name.contains(word));
    let ends = |words: &[&str]| words.iter().any(|word| name.ends_with(word));
    if ends(&["_RATIO"]) {
        None
    } else if has(&["RADIUS"]) {
        Some(Kind::Radius)
    } else if name.starts_with("FS_") || has(&["_FS", "FONT"]) {
        Some(Kind::Text)
    } else if has(&["ICON", "GLYPH", "SPINNER", "CHEVRON"])
        && !has(&["BTN", "BUTTON"])
        && !ends(&["_W", "_GAP", "_PAD"])
    {
        Some(Kind::Icon)
    } else if has(&["LINE_H"]) || ends(&["_LH"]) {
        Some(Kind::Line)
    } else if has(&["GAP", "PAD", "INSET"]) {
        Some(Kind::Space)
    } else if ends(&["_H", "_H_PX", "_HEIGHT"]) {
        Some(Kind::Height)
    } else {
        None
    }
}

/// An evaluated expression.
#[derive(Clone, Copy, Debug)]
struct Value {
    px: f32,
    /// A bare number, or a sum with one in it. A sum of tokens alone is a composition and may be
    /// any height or space.
    literal: bool,
    /// More than one term.
    sum: bool,
}

/// Names and what they stand for, by the offset where they are defined.
struct Names<'a> {
    text: &'a str,
    scale: &'a BTreeMap<String, f32>,
}

impl Names<'_> {
    /// The value of `name` as seen at `at`: the last definition above it, a constant anywhere in
    /// the file, or a token of the scale.
    fn value(&self, name: &str, at: usize, depth: usize) -> Option<Value> {
        if depth > 6 {
            return None;
        }
        let assigned = |from: usize, lead: &str| {
            let rest = &self.text[from + lead.len()..];
            let rest = rest.strip_prefix(name)?;
            let rest = rest.strip_prefix(": f32").unwrap_or(rest);
            rest.strip_prefix(" = ")?.split(';').next()
        };
        let local = self.text[..at]
            .rmatch_indices("let ")
            .take_while(|(from, _)| !self.text[*from..at].contains("\n}\n"))
            .find_map(|(from, lead)| assigned(from, lead).map(|expr| (from, expr)));
        let constant = || {
            self.text
                .match_indices("const ")
                .find_map(|(from, lead)| assigned(from, lead).map(|expr| (from, expr)))
        };
        if let Some((from, expr)) = local.or_else(constant) {
            let mut value = self.evaluate(expr, from, depth + 1)?;
            // A name for a step of the scale is as good as a token.
            value.literal &= !Kind::Height.allows(value.px) && !Kind::Space.allows(value.px);
            return Some(value);
        }
        // A token made of tokens (`TEXT_PAIR_H`) is a composition, like the same sum in place.
        let px = *self.scale.get(name)?;
        Some(Value {
            px,
            literal: false,
            sum: true,
        })
    }

    fn evaluate(&self, expr: &str, at: usize, depth: usize) -> Option<Value> {
        let mut parser = Parser {
            rest: expr.trim(),
            names: self,
            at,
            depth,
        };
        let value = parser.sum()?;
        parser.rest.trim().is_empty().then_some(value)
    }
}

/// Sums and products of numbers, names and brackets.
struct Parser<'a> {
    rest: &'a str,
    names: &'a Names<'a>,
    at: usize,
    depth: usize,
}

impl Parser<'_> {
    fn eat(&mut self, symbols: &[char]) -> Option<char> {
        let rest = self.rest.trim_start();
        let first = rest.chars().next().filter(|c| symbols.contains(c))?;
        self.rest = &rest[first.len_utf8()..];
        Some(first)
    }

    fn sum(&mut self) -> Option<Value> {
        let mut total = self.product()?;
        while let Some(sign) = self.eat(&['+', '-']) {
            let term = self.product()?;
            total = Value {
                px: if sign == '+' {
                    total.px + term.px
                } else {
                    total.px - term.px
                },
                literal: total.literal || term.literal,
                sum: true,
            };
        }
        Some(total)
    }

    fn product(&mut self) -> Option<Value> {
        let mut total = self.atom()?;
        while let Some(sign) = self.eat(&['*', '/']) {
            let factor = self.atom()?;
            total = Value {
                px: if sign == '*' {
                    total.px * factor.px
                } else {
                    total.px / factor.px
                },
                // Twice a token is a composition; twice a number is a number.
                literal: (total.literal && factor.literal) || (total.sum && total.literal),
                sum: true,
            };
        }
        Some(total)
    }

    fn atom(&mut self) -> Option<Value> {
        if self.eat(&['(']).is_some() {
            let inner = self.sum()?;
            self.eat(&[')'])?;
            return Some(inner);
        }
        if self.eat(&['-']).is_some() {
            let inner = self.atom()?;
            return Some(Value {
                px: -inner.px,
                ..inner
            });
        }
        let rest = self.rest.trim_start();
        let end = rest
            .find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | ':')))
            .unwrap_or(rest.len());
        let word = &rest[..end];
        self.rest = &rest[end..];
        if self.rest.starts_with(['(', '{', '[', '!', '?']) {
            return None;
        }
        if word.starts_with(|c: char| c.is_ascii_digit()) {
            let px = word
                .trim_end_matches("_f32")
                .replace('_', "")
                .parse()
                .ok()?;
            return Some(Value {
                px,
                literal: true,
                sum: false,
            });
        }
        let name = word.rsplit("::").next().filter(|name| !name.is_empty())?;
        self.names.value(name, self.at, self.depth)
    }
}

/// The expressions `arg` can take: both arms of an `if`, or itself. `Size::Fixed(..)` is unwrapped.
fn branches(arg: &str) -> Vec<&str> {
    let arg = arg.trim();
    let arg = arg
        .strip_prefix("Size::Fixed(")
        .and_then(|inner| inner.strip_suffix(')'))
        .unwrap_or(arg)
        .trim();
    if let Some(rest) = arg.strip_prefix("if ") {
        let mut arms = Vec::new();
        for (from, _) in rest.match_indices('{') {
            if let Some(arm) = top_level_args(&rest[from + 1..]).first() {
                arms.extend(branches(arm));
            }
        }
        return arms;
    }
    vec![arg.trim().trim_end_matches(',')]
}

/// Sizes outside the scale, as `where: expression = value`.
fn off_scale(source: &str, scale: &BTreeMap<String, f32>) -> Vec<String> {
    let text = active_lines(source).join("\n");
    let names = Names { text: &text, scale };
    let mut found = Vec::new();
    let mut check = |place: &str, arg: &str, at: usize, kind: Kind| {
        for expr in branches(arg) {
            let Some(value) = names.evaluate(expr, at, 0) else {
                continue;
            };
            let composition =
                value.sum && !value.literal && matches!(kind, Kind::Height | Kind::Space);
            // A negative value moves an element; it is no size.
            if value.px >= 0.0 && !composition && !kind.allows(value.px) {
                let expr = expr.split_whitespace().collect::<Vec<_>>().join(" ");
                found.push(format!("{place}{expr} = {} ({kind:?})", value.px));
            }
        }
    };
    let starts_word =
        |at: usize| !text[..at].ends_with(|c: char| c.is_ascii_alphanumeric() || c == '_');
    let icons = SIZE_ARGS.iter().map(|(call, position)| (*call, *position));
    for (call, position) in icons.filter(|(call, _)| *call != ".icon_size(") {
        for (at, _) in text.match_indices(call).filter(|(at, _)| starts_word(*at)) {
            let args = top_level_args(&text[at + call.len()..]);
            if let Some(arg) = args.get(position) {
                check(call, arg, at, Kind::Icon);
            }
        }
    }
    for (call, sizes) in CALLS {
        for (at, _) in text.match_indices(call) {
            if !call.starts_with('.') && !starts_word(at) {
                continue;
            }
            let args = top_level_args(&text[at + call.len()..]);
            if call == ".size(" && args.len() == 1 {
                // The side of a square icon button.
                check(call, args[0], at, Kind::Height);
            }
            for (position, kind) in sizes {
                if let Some(arg) = args.get(*position) {
                    check(call, arg, at, *kind);
                }
            }
        }
    }
    for (field, kind) in FIELDS {
        let lead = format!("{field}: ");
        for (at, _) in text.match_indices(lead.as_str()) {
            if starts_word(at)
                && let Some(arg) = top_level_args(&text[at + lead.len()..]).first()
            {
                check(&lead, arg, at, kind);
            }
        }
    }
    for (at, lead) in text.match_indices("const ") {
        let Some((name, rest)) = text[at + lead.len()..].split_once(": f32 = ") else {
            continue;
        };
        if let Some(kind) = kind_of_constant(name)
            && name
                .chars()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
            && let Some(expr) = rest.split(';').next()
        {
            check(&format!("{name} = "), expr, at, kind);
        }
    }
    found
}

/// The tokens by name, read from the scale itself.
fn scale() -> BTreeMap<String, f32> {
    let source = include_str!("../../../../../crates/ui/src/scale.rs");
    let mut scale = BTreeMap::new();
    // Twice, for the tokens that are made of tokens.
    for _ in 0..2 {
        for declaration in source.split("pub const ").skip(1) {
            let Some((name, rest)) = declaration.split_once(": f32 = ") else {
                continue;
            };
            let names = Names {
                text: "",
                scale: &scale,
            };
            let value = rest
                .split(';')
                .next()
                .and_then(|expr| names.evaluate(expr, 0, 0));
            if let Some(value) = value {
                scale.insert(name.to_owned(), value.px);
            }
        }
    }
    scale
}

#[test]
fn token_sizes_views_state_no_size_outside_the_scale() {
    let root = view_root();
    let scale = scale();
    let mut files = Vec::new();
    collect(&root, &mut files);
    let mut found = Vec::new();
    for path in files {
        let rel = path
            .strip_prefix(&root)
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_default();
        if rel.starts_with("tests/")
            || rel.ends_with("_tests.rs")
            || DRAWINGS.contains(&rel.as_str())
        {
            continue;
        }
        if let Ok(source) = fs::read_to_string(&path) {
            let sizes = off_scale(&source, &scale);
            found.extend(sizes.into_iter().map(|size| format!("{rel}: {size}")));
        }
    }
    assert!(
        found.is_empty(),
        "{} size(s) outside docs/design/scale.md:\n{}",
        found.len(),
        found.join("\n")
    );
}

/// What `off_scale` says about `source`, without the kind.
fn found(source: &str) -> Vec<String> {
    off_scale(source, &scale())
}

#[test]
fn token_sizes_check_each_kind_against_its_own_list() {
    let source = "x.font(16.0).font(20.0).font(28.0).font(FS_BODY);\n\
                  x.radius(16.0).radius(8.0);\n\
                  El::text(a, 20.0, ink);\n\
                  fixed_label(&a(b, c), FS_SMALL, ink, 14.0);\n\
                  El::icon(svg(x), 24.0, ink);\n\
                  x.size(Size::Grow(1.0), Size::Fixed(16.0)).gap(20.0);\n";
    assert_eq!(
        found(source),
        [
            "El::icon(24.0 = 24 (Icon)",
            ".font(16.0 = 16 (Text)",
            ".font(20.0 = 20 (Text)",
            ".font(28.0 = 28 (Text)",
            ".radius(16.0 = 16 (Radius)",
            "El::text(20.0 = 20 (Text)",
            "fixed_label(14.0 = 14 (Line)",
        ]
    );
}

#[test]
fn token_sizes_add_up_tokens_and_numbers() {
    let source = "x.gap(SPACE_MD + 1.0).gap(SPACE_MD + SPACE_XS).gap(2.0 * SPACE_MD);\n\
                  x.height(Size::Fixed((CONTROL - 2.0) / 2.0));\n\
                  x.size(\n  Size::Fixed(w),\n  Size::Fixed(if a { 30.0 } else { CONTROL }),\n);\n";
    assert_eq!(
        found(source),
        [
            ".size(30.0 = 30 (Height)",
            ".height((CONTROL - 2.0) / 2.0 = 13 (Height)",
            ".gap(SPACE_MD + 1.0 = 9 (Space)",
        ]
    );
}

#[test]
fn token_sizes_follow_constants_lets_and_fields() {
    let source = "const ROW_H: f32 = CONTROL + 3.0;\nconst BOX: f32 = 13.0;\nconst THUMB: f32 = 22.0;\n\
                  const TAB_RADIUS: f32 = 5.0;\nconst PANEL_W: f32 = 301.0;\nconst CARD_H: f32 = 72.0;\n\
                  fn a() {\n    x.size(Size::Fixed(BOX), Size::Fixed(BOX));\n    let cell = 26.0_f32;\n    \
                  x.size_px(w, cell);\n    y.size_px(THUMB, THUMB);\n}\n\
                  fn b() {\n    let cell = CONTROL;\n    x.size_px(w, cell);\n    \
                  K {\n        height: 21.0,\n        pad_x: 7.5,\n        font: FS_SMALL,\n    }\n}\n";
    assert_eq!(
        found(source),
        [
            ".size(BOX = 13 (Height)",
            ".size_px(cell = 26 (Height)",
            ".size_px(THUMB = 22 (Height)",
            "height: 21.0 = 21 (Height)",
            "pad_x: 7.5 = 7.5 (Space)",
            "ROW_H = CONTROL + 3.0 = 31 (Height)",
            "TAB_RADIUS = 5.0 = 5 (Radius)",
        ]
    );
}

#[test]
fn token_sizes_leave_marked_lines_and_measured_values_alone() {
    let source = "const LOGO: f32 = 80.0; // token-ignore: the logo\n\
                  El::icon(MARK, LOGO, ink);\n\
                  x.size(Size::Grow(1.0), Size::Fixed(text_h(&line) + 3.0));\n\
                  x.size_px(3.0, 3.0); // token-ignore: a dot of the grid glyph\n";
    assert!(found(source).is_empty(), "{:?}", found(source));
}
