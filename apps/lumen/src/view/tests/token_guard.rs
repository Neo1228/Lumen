//! Design-token ratchet: view code must reach colours, radii, type sizes, icon sizes, hover
//! alphas, spacing, motion, elevation and buttons through the token layer and the shared widget
//! kit, not through literals or private copies of shared widgets.
//!
//! Each rule counts occurrences per file in non-test view code. `token_ratchet.txt` records the
//! current count per `path<TAB>rule`; a count may only fall. A rise, or a new file with a
//! non-zero count, fails the test. A line carrying `// token-ignore: <reason>` is not counted.
//!
//! Regenerate the baseline after migrating call sites with
//! `UPDATE_TOKEN_RATCHET=1 cargo test -p lumen token_guard`. `TOKEN_RATCHET_STRICT=1` (set by
//! `scripts/ci/ui_guards.sh`) also fails when a count fell without the baseline being lowered.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

const BASELINE: &str = include_str!("token_ratchet.txt");

/// Files that legitimately own raw values: the token layer, the shared kit and native chrome.
const EXEMPT: [&str; 4] = [
    "theme.rs",
    "brand.rs",
    "shell/window_controls.rs",
    "i18n.rs",
];

/// Component function-name prefixes that only the shared kit may define.
const DUPLICATE_FNS: [&str; 6] = [
    "dialog_button",
    "keycap",
    "checkbox",
    "menu_row",
    "empty_state",
    "separator",
];

/// Prefixes of the newer shared widgets (`ListRow`, `Banner`, `Chip`, `InlineEdit`, ...).
const WIDGET_FNS: [&str; 10] = [
    "list_row",
    "inline_empty",
    "inline_edit",
    "confirm_button",
    "danger_button",
    "error_box",
    "error_block",
    "banner",
    "popover_surface",
    "chip",
];

fn view_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src/view")
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

fn exempt(rel: &str) -> bool {
    rel.starts_with("widgets/")
        || rel.starts_with("tests/")
        || rel.ends_with("_tests.rs")
        || EXEMPT.contains(&rel)
}

/// Non-test, non-comment, non-ignored source lines of a file.
fn active_lines(source: &str) -> Vec<&str> {
    let mut lines = Vec::new();
    // Indentation of the `#[cfg(test)]` item being skipped, if any.
    let mut skipping: Option<usize> = None;
    for line in source.lines() {
        let trimmed = line.trim_start();
        let indent = line.len() - trimmed.len();
        if let Some(level) = skipping {
            // The item ends at its closing brace, or at `;` for a braceless item.
            if indent <= level
                && (trimmed.starts_with('}') || trimmed.ends_with(';') || trimmed.ends_with("{}"))
            {
                skipping = None;
            }
            continue;
        }
        if trimmed.starts_with("#[cfg(test)]") {
            skipping = Some(indent);
            continue;
        }
        if trimmed.starts_with("//") || line.contains("// token-ignore:") {
            continue;
        }
        lines.push(line);
    }
    lines
}

fn starts_numeric(text: &str) -> bool {
    text.trim_start()
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_digit())
}

/// True when `text` is the argument list opening of a call whose second argument is a number
/// (`El::text(label, 12.0, ..)`); the first argument may contain nested brackets.
fn second_arg_numeric(text: &str) -> bool {
    let mut depth = 0i32;
    for (i, c) in text.char_indices() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => {
                if depth == 0 {
                    return false;
                }
                depth -= 1;
            }
            ',' if depth == 0 => return starts_numeric(&text[i + 1..]),
            _ => {}
        }
    }
    false
}

/// True for the wash form `Color::rgba(base.r, base.g, base.b, n)` that `theme::wash` replaces.
fn is_wash_form(args: &str) -> bool {
    let head: String = args.chars().take_while(|c| *c != ',').collect();
    head.trim_end().ends_with(".r")
}

fn count_pattern(lines: &[&str], pattern: &str, accept: impl Fn(&str) -> bool) -> usize {
    let mut count = 0;
    for (index, line) in lines.iter().enumerate() {
        let mut rest = *line;
        while let Some(at) = rest.find(pattern) {
            let after = &rest[at + pattern.len()..];
            // A call that wraps right after the open paren continues on the next line.
            let joined;
            let args = if after.trim().is_empty() {
                joined = lines.get(index + 1).copied().unwrap_or("").to_owned();
                joined.as_str()
            } else {
                after
            };
            if accept(args) {
                count += 1;
            }
            rest = after;
        }
    }
    count
}

/// The arguments of a call whose opening paren precedes `text`: split at top-level commas, up to
/// the closing paren (or the end of the text).
fn top_level_args(text: &str) -> Vec<&str> {
    let mut args = Vec::new();
    let (mut depth, mut start) = (0i32, 0usize);
    for (i, c) in text.char_indices() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' if depth == 0 => {
                args.push(&text[start..i]);
                return args;
            }
            ')' | ']' | '}' => depth -= 1,
            ',' if depth == 0 => {
                args.push(&text[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    args.push(&text[start..]);
    args
}

/// A numeric literal other than zero: `0.0` insets state "none", not a spacing choice.
fn is_nonzero_literal(arg: &str) -> bool {
    let number: String = arg
        .trim()
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.' || *c == '_')
        .collect();
    number
        .replace('_', "")
        .parse::<f32>()
        .is_ok_and(|value| value != 0.0)
}

fn count_spacing(lines: &[&str]) -> usize {
    let gap = count_pattern(lines, ".gap(", |args| {
        top_level_args(args)
            .first()
            .is_some_and(|arg| is_nonzero_literal(arg))
    });
    let insets: usize = ["edges(", "Edges::all(", "Edges::xy("]
        .iter()
        .map(|pattern| {
            count_pattern(lines, pattern, |args| {
                top_level_args(args)
                    .iter()
                    .any(|arg| is_nonzero_literal(arg))
            })
        })
        .sum();
    gap + insets
}

fn count_duplicate_fns(lines: &[&str]) -> usize {
    count_fns(lines, &DUPLICATE_FNS)
}

fn count_fns(lines: &[&str], prefixes: &[&str]) -> usize {
    lines
        .iter()
        .filter(|line| {
            let trimmed = line.trim_start();
            let body = trimmed
                .strip_prefix("pub(in crate::view) ")
                .or_else(|| trimmed.strip_prefix("pub(super) "))
                .or_else(|| trimmed.strip_prefix("pub(crate) "))
                .or_else(|| trimmed.strip_prefix("pub "))
                .unwrap_or(trimmed);
            body.strip_prefix("fn ")
                .is_some_and(|name| prefixes.iter().any(|prefix| name.starts_with(prefix)))
        })
        .count()
}

/// Rule name and count for one file.
fn file_counts(source: &str) -> Vec<(&'static str, usize)> {
    let lines = active_lines(source);
    let colour = count_pattern(&lines, "Color::rgb(", starts_numeric)
        + count_pattern(&lines, "Color::rgba(", |args| {
            starts_numeric(args) || is_wash_form(args)
        });
    vec![
        ("raw-colour", colour),
        (
            "radius-literal",
            count_pattern(&lines, ".radius(", starts_numeric),
        ),
        (
            "font-literal",
            count_pattern(&lines, "El::text(", second_arg_numeric),
        ),
        (
            "icon-literal",
            count_pattern(&lines, "El::icon(", second_arg_numeric),
        ),
        (
            "alpha-literal",
            count_pattern(&lines, "fg_u8(", starts_numeric),
        ),
        ("raw-button", count_pattern(&lines, ".button(", |_| true)),
        ("dup-component", count_duplicate_fns(&lines)),
        ("private-widget", count_fns(&lines, &WIDGET_FNS)),
        ("spacing-literal", count_spacing(&lines)),
        (
            "motion-literal",
            ["Transition::new(", "Easing::", "Flash::new("]
                .iter()
                .map(|pattern| count_pattern(&lines, pattern, |_| true))
                .sum(),
        ),
        (
            "elevation-literal",
            ["drop_shadow(", "ShadowLayer::new(", "Shadow::"]
                .iter()
                .map(|pattern| count_pattern(&lines, pattern, |_| true))
                .sum(),
        ),
    ]
}

fn measure() -> BTreeMap<(String, &'static str), usize> {
    let root = view_root();
    let mut files = Vec::new();
    collect(&root, &mut files);
    let mut counts = BTreeMap::new();
    for path in files {
        let rel = path
            .strip_prefix(&root)
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_default();
        if exempt(&rel) {
            continue;
        }
        let Ok(source) = fs::read_to_string(&path) else {
            continue;
        };
        for (rule, count) in file_counts(&source) {
            if count > 0 {
                counts.insert((rel.clone(), rule), count);
            }
        }
    }
    counts
}

fn parse_baseline(text: &str) -> BTreeMap<(String, String), usize> {
    let mut map = BTreeMap::new();
    for line in text
        .lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
    {
        let mut parts = line.split('\t');
        if let (Some(path), Some(rule), Some(count)) = (parts.next(), parts.next(), parts.next())
            && let Ok(count) = count.trim().parse::<usize>()
        {
            map.insert((path.to_owned(), rule.to_owned()), count);
        }
    }
    map
}

fn render_baseline(counts: &BTreeMap<(String, &'static str), usize>) -> String {
    let mut out = String::from(
        "# Token ratchet baseline: path<TAB>rule<TAB>count. Counts may only fall; see token_guard.rs.\n",
    );
    for ((path, rule), count) in counts {
        out.push_str(&format!("{path}\t{rule}\t{count}\n"));
    }
    out
}

#[test]
fn token_guard_ratchet_never_rises() {
    let counts = measure();
    if lumen_common::proc::login_env::var_os("UPDATE_TOKEN_RATCHET").is_some() {
        let target = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/view/tests/token_ratchet.txt");
        fs::write(target, render_baseline(&counts)).expect("write token ratchet baseline");
        return;
    }
    let baseline = parse_baseline(BASELINE);
    let strict = lumen_common::proc::login_env::var_os("TOKEN_RATCHET_STRICT").is_some();
    let mut failures = Vec::new();
    for ((path, rule), count) in &counts {
        let allowed = baseline
            .get(&(path.clone(), (*rule).to_owned()))
            .copied()
            .unwrap_or(0);
        if *count > allowed {
            failures.push(format!(
                "{path}: {rule} rose from {allowed} to {count}; use a token or shared widget, or add `// token-ignore: <reason>`"
            ));
        }
    }
    if strict {
        for ((path, rule), allowed) in &baseline {
            let now = counts
                .iter()
                .find(|((p, r), _)| p == path && *r == rule)
                .map_or(0, |(_, c)| *c);
            if now < *allowed {
                failures.push(format!(
                    "{path}: {rule} fell from {allowed} to {now}; lower token_ratchet.txt (UPDATE_TOKEN_RATCHET=1)"
                ));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "token ratchet:\n{}",
        failures.join("\n")
    );
}

#[test]
fn token_guard_counts_known_shapes() {
    let source = "let a = Color::rgb(1, 2, 3);\nlet b = Color::rgba(c.r, c.g, c.b, 9);\n\
        let c = Color::rgb(\n    0x10, 0, 0);\nEl::text(fmt(a, b), 12.0, ink);\nEl::text(s, FS_BODY, ink);\n\
        El::icon(svg(x), 14.0, ink);\nlet d = fg_u8(18);\nlet e = fg_u8(ALPHA_HOVER);\n\
        x.radius(4.0).radius(RADIUS_SM);\nlet f = Color::rgb(9, 9, 9); // token-ignore: logo\n\
        // Color::rgb(1, 1, 1)\nfn keycap_row() {}\n#[cfg(test)]\nColor::rgb(1, 1, 1)\n";
    let counts: BTreeMap<_, _> = file_counts(source).into_iter().collect();
    assert_eq!(counts["raw-colour"], 3);
    assert_eq!(counts["font-literal"], 1);
    assert_eq!(counts["icon-literal"], 1);
    assert_eq!(counts["alpha-literal"], 1);
    assert_eq!(counts["radius-literal"], 1);
    assert_eq!(counts["dup-component"], 1);
}

#[test]
fn token_guard_counts_spacing_motion_elevation_and_private_widgets() {
    let source = "x.gap(8.0).gap(0.0).gap(SPACE_MD).gap(if a { 1.0 } else { 2.0 });\n\
                  x.padding(Edges::xy(8.0, 0.0)).padding(edges(0.0, 0.0, 0.0, 0.0));\n\
                  x.padding(Edges::all(SPACE_MD)).padding(edges(SPACE_MD, 2.0, 0.0, 0.0));\n\
                  let t = Transition::new(0.2, Easing::Ease);\n\
                  x.shadow(lumen_framework::Shadow::sm()); drop_shadow(0.0);\n\
                  fn list_row_item() {}\nfn confirm_button() {}\n";
    let counts: BTreeMap<_, _> = file_counts(source).into_iter().collect();
    assert_eq!(counts["spacing-literal"], 3);
    assert_eq!(counts["motion-literal"], 2);
    assert_eq!(counts["elevation-literal"], 2);
    assert_eq!(counts["private-widget"], 2);
}

/// Calls that take a glyph or icon box size, with the position of that argument.
const SIZE_ARGS: [(&str, usize); 10] = [
    ("El::icon(", 1),
    (".icon_size(", 0),
    ("loading_spinner(", 0),
    ("working_spinner(", 0),
    ("shield_icon(", 1),
    ("agent_glyph(", 1),
    ("disclosure_chevron(", 2),
    ("glyph_button(", 4),
    ("icon_button(", 4),
    ("icon_pill_button(", 4),
];

/// Words that mark an `f32` constant as an icon size.
const SIZE_NAMES: [&str; 6] = ["ICON", "GLYPH", "SPINNER", "CHEVRON", "MARK_W", "MARK_PX"];

/// Icon sizes stated as numbers: a call's size argument, or a constant named after an icon.
fn icon_size_literals(source: &str) -> Vec<String> {
    let text = active_lines(source).join("\n");
    let mut found = Vec::new();
    for (call, position) in SIZE_ARGS {
        for (at, _) in text.match_indices(call) {
            let args = top_level_args(&text[at + call.len()..]);
            if let Some(arg) = args.get(position)
                && is_nonzero_literal(arg)
            {
                found.push(format!("{call}{}", arg.trim()));
            }
        }
    }
    for (at, _) in text.match_indices("const ") {
        let declaration = &text[at + "const ".len()..];
        let Some((name, rest)) = declaration.split_once(": f32 =") else {
            continue;
        };
        if name.chars().all(|c| c.is_ascii_uppercase() || c == '_')
            && SIZE_NAMES.iter().any(|word| name.contains(word))
            && is_nonzero_literal(rest)
        {
            found.push(name.to_owned());
        }
    }
    found
}

/// Icon sizes come from the `ICON_*` tokens everywhere in the views, the shared kit included.
/// There is no baseline: the count is zero and stays zero.
#[test]
fn token_guard_views_state_no_icon_size_literal() {
    let root = view_root();
    let mut files = Vec::new();
    collect(&root, &mut files);
    let mut found = Vec::new();
    for path in files {
        let rel = path
            .strip_prefix(&root)
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_default();
        if rel.starts_with("tests/") || rel.ends_with("_tests.rs") || rel == "theme.rs" {
            continue;
        }
        let Ok(source) = fs::read_to_string(&path) else {
            continue;
        };
        found.extend(
            icon_size_literals(&source)
                .into_iter()
                .map(|literal| format!("{rel}: {literal}")),
        );
    }
    assert!(
        found.is_empty(),
        "use an ICON_* token:\n{}",
        found.join("\n")
    );
}

#[test]
fn token_guard_sees_wrapped_and_named_icon_sizes() {
    let source = "const CHEVRON_PX: f32 = 12.0;\nfn a() {\n    El::icon(\n        svg(x),\n        14.0,\n        ink,\n    );\n    loading_spinner(ICON_MD, ink);\n}\n";
    assert_eq!(icon_size_literals(source), ["El::icon(14.0", "CHEVRON_PX"]);
}

/// Every height of the scale: lines, controls, rows and the small marks inside them
/// (`docs/design/scale.md`).
const HEIGHTS: [f32; 13] = [
    0.0, 1.0, 2.0, 4.0, 6.0, 8.0, 12.0, 14.0, 16.0, 20.0, 24.0, 28.0, 32.0,
];
/// Heights above the two-line row (44 px) hold several lines; they only keep the 4 px grid.
const COMPOSED_FROM: f32 = 44.0;
/// Files that draw a picture out of boxes, not an interface.
const DRAWINGS: [&str; 2] = ["settings/surface_tiles.rs", "shell/pet.rs"];
/// Endings of the constants that name a height, a space or a type size.
const SCALE_NAMES: [&str; 13] = [
    "_H", "_H_PX", "_HEIGHT", "_LH", "GAP", "GAP_PX", "PAD", "PAD_X", "PAD_Y", "INSET", "FONT",
    "FS_PX", "LINE",
];

fn off_scale(number: &str) -> bool {
    number.trim().parse::<f32>().is_ok_and(|value| {
        let on_scale = HEIGHTS.iter().any(|step| (step - value).abs() < 1e-3);
        let composed = value >= COMPOSED_FROM && (value % 4.0).abs() < 1e-3;
        !on_scale && !composed
    })
}

/// Sizes stated as a number outside the scale: the height of an element, a line height handed to
/// a label, or a constant named after one.
fn size_literals(source: &str) -> Vec<String> {
    let text = active_lines(source).join("\n");
    let fixed = |arg: &str| {
        let arg = arg.trim();
        arg.strip_prefix("Size::Fixed(")
            .and_then(|inner| inner.strip_suffix(')'))
            .unwrap_or(arg)
            .trim()
            .to_owned()
    };
    let mut found = Vec::new();
    for (call, position) in [
        (".size(", 1),
        (".size_px(", 1),
        (".height(", 0),
        (".font(", 0),
        ("fixed_label(", 3),
        ("fixed_label_medium(", 3),
        ("fixed_label_semibold(", 3),
        ("sized_label(", 3),
    ] {
        for (at, _) in text.match_indices(call) {
            let args = top_level_args(&text[at + call.len()..]);
            if let Some(number) = args.get(position).map(|arg| fixed(arg))
                && off_scale(&number)
            {
                found.push(format!("{call}{number}"));
            }
        }
    }
    for (at, _) in text.match_indices("const ") {
        let declaration = &text[at + "const ".len()..];
        let Some((name, rest)) = declaration.split_once(": f32 = ") else {
            continue;
        };
        let value = rest.split(';').next().unwrap_or_default();
        if name.chars().all(|c| c.is_ascii_uppercase() || c == '_')
            && SCALE_NAMES.iter().any(|end| name.ends_with(end))
            && off_scale(value)
        {
            found.push(format!("{name} = {value}"));
        }
    }
    found
}

/// Heights, line heights and spaces come from the scale everywhere in the views, the shared kit
/// included. There is no baseline: an exception carries `// token-ignore: <reason>` on its line
/// and is listed in `docs/design/scale.md`.
#[test]
fn token_guard_views_state_no_size_outside_the_scale() {
    let root = view_root();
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
        let Ok(source) = fs::read_to_string(&path) else {
            continue;
        };
        found.extend(
            size_literals(&source)
                .into_iter()
                .map(|literal| format!("{rel}: {literal}")),
        );
    }
    assert!(
        found.is_empty(),
        "use a step of docs/design/scale.md:\n{}",
        found.join("\n")
    );
}

#[test]
fn token_guard_sees_sizes_outside_the_scale() {
    let source = "const ROW_H: f32 = 30.0;\nconst CARD_H: f32 = 72.0;\nconst PANEL_W: f32 = 301.0;\n\
        x.size(Size::Grow(1.0), Size::Fixed(26.0)).height(Size::Fixed(CONTROL));\n\
        x.size(\n    Size::Fixed(w),\n    Size::Fixed(17.0),\n);\n\
        fixed_label(&a(b, c), FS_SMALL, ink, 18.0);\n\
        y.size(Size::Fixed(3.0), Size::Fixed(3.0)); // token-ignore: a dot of the grid glyph\n";
    assert_eq!(
        size_literals(source),
        [
            ".size(26.0",
            ".size(17.0",
            "fixed_label(18.0",
            "ROW_H = 30.0"
        ]
    );
}
