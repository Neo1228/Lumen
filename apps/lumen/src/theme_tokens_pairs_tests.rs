//! Every text, icon and boundary pair the token set defines, in both themes, against WCAG 2.2:
//! 4.5:1 for text, 3:1 for icons and for what a control is recognised by (SC 1.4.3, 1.4.11).
//! `docs/design/colour.md` prints the same table.

use super::*;
use std::path::Path;

macro_rules! fields {
    ($($name:ident),* $(,)?) => {
        &[$((stringify!($name), (|t: &ThemeTokens| t.$name) as fn(&ThemeTokens) -> Color)),*]
    };
}

type Field = (&'static str, fn(&ThemeTokens) -> Color);

const FIELDS: &[Field] = fields![
    surface,
    surface_raised,
    surface_side,
    surface_frame,
    fill,
    selected,
    hover,
    wash,
    border,
    border_raised,
    border_strong,
    ring,
    text,
    text_body,
    text_muted,
    text_subtle,
    accent,
    on_accent,
    danger,
    on_danger,
    success,
    warning,
    info,
    important,
    diff_added,
    diff_removed,
    code_keyword,
    code_string,
    code_number,
    code_comment,
    code_function,
    code_control,
    code_variable,
    code_constant,
    code_type,
];

/// Opaque surfaces text and controls are painted on.
const SURFACES: &[&str] = &[
    "surface",
    "surface_raised",
    "surface_side",
    "surface_frame",
    "fill",
    "selected",
];
const TEXT: &[&str] = &["text", "text_body", "text_muted", "text_subtle"];
const STATES: &[&str] = &["danger", "success", "warning", "info", "important"];
const CODE: &[&str] = &[
    "code_keyword",
    "code_string",
    "code_number",
    "code_comment",
    "code_function",
    "code_control",
    "code_variable",
    "code_constant",
    "code_type",
];
/// Lines that only decorate: the control beside them is named by its label (SC 1.4.11 exempts
/// them).
const DECORATION: &[&str] = &["border", "border_raised"];

fn field(theme: &ThemeTokens, name: &str) -> Color {
    let (_, get) = FIELDS.iter().find(|(field, _)| *field == name).unwrap();
    get(theme)
}

/// `(what, ink, backdrop, floor)` for every pair of one theme.
fn pairs(theme: &ThemeTokens) -> Vec<(String, Color, Color, f32)> {
    let mut out = Vec::new();
    let c = |name: &str| field(theme, name);
    let on = |wash: Color, base: Color| over(wash, base);
    for surface in SURFACES {
        let bg = c(surface);
        for ink in TEXT.iter().chain(STATES) {
            out.push((format!("{ink} on {surface}"), c(ink), bg, 4.5));
        }
        for ink in TEXT {
            out.push((
                format!("{ink} on {surface} under hover"),
                c(ink),
                on(c("hover"), bg),
                4.5,
            ));
        }
        for (name, floor) in [("border_strong", 3.0), ("ring", 3.0), ("accent", 3.0)] {
            out.push((format!("{name} beside {surface}"), c(name), bg, floor));
        }
    }
    for base in ["surface", "surface_raised", "surface_side"] {
        let field_fill = on(c("wash"), c(base));
        for ink in ["text", "text_muted"] {
            out.push((
                format!("{ink} on wash over {base}"),
                c(ink),
                field_fill,
                4.5,
            ));
        }
        for ink in STATES {
            let tint = Color::rgba(c(ink).r, c(ink).g, c(ink).b, 38);
            out.push((
                format!("{ink} on its tint over {base}"),
                c(ink),
                on(tint, c(base)),
                4.5,
            ));
        }
        for (diff, inks) in [
            ("diff_added", ["text", "text_body", "success"]),
            ("diff_removed", ["text", "text_body", "danger"]),
        ] {
            let bg = on(c(diff), c(base));
            for ink in inks.iter().chain(CODE) {
                out.push((format!("{ink} on {diff} over {base}"), c(ink), bg, 4.5));
            }
        }
    }
    for base in ["surface", "surface_raised", "surface_side", "fill"] {
        for ink in CODE {
            out.push((format!("{ink} on {base}"), c(ink), c(base), 4.5));
        }
    }
    out.push((
        "on_accent on accent".into(),
        c("on_accent"),
        c("accent"),
        4.5,
    ));
    out.push((
        "on_danger on danger".into(),
        c("on_danger"),
        c("danger"),
        4.5,
    ));
    out.push((
        "ring beside border_strong".into(),
        c("ring"),
        c("border_strong"),
        3.0,
    ));
    out.push((
        "off switch thumb on border_strong".into(),
        c("surface"),
        c("border_strong"),
        3.0,
    ));
    for fill in STATES {
        let ink = readable_ink(c(fill), &[c("surface"), c("text")]);
        out.push((format!("ink on a {fill} fill"), ink, c(fill), 4.5));
    }
    out
}

#[test]
fn every_text_icon_and_boundary_pair_meets_its_limit() {
    let mut failed = Vec::new();
    for (label, theme) in [
        ("dark", ThemeTokens::dark()),
        ("light", ThemeTokens::light()),
    ] {
        for (what, ink, backdrop, floor) in pairs(&theme) {
            let ratio = contrast(ink, backdrop);
            if ratio < floor {
                failed.push(format!("{label}: {what} is {ratio:.2}:1, below {floor}:1"));
            }
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

/// A new token has to be listed above and take part in a pair or be named as decoration.
#[test]
fn the_pair_table_covers_the_whole_token_set() {
    let source = include_str!("theme_tokens.rs");
    let body = source
        .split("pub(crate) struct ThemeTokens {")
        .nth(1)
        .and_then(|rest| rest.split("\n}").next())
        .unwrap_or_default();
    let declared: Vec<&str> = body
        .lines()
        .filter_map(|line| line.trim().strip_prefix("pub ")?.strip_suffix(": Color,"))
        .collect();
    let listed: Vec<&str> = FIELDS.iter().map(|(name, _)| *name).collect();
    assert_eq!(declared, listed);
    let mut covered: Vec<&str> = [SURFACES, TEXT, STATES, CODE, DECORATION].concat();
    covered.extend([
        "hover",
        "wash",
        "border_strong",
        "ring",
        "accent",
        "on_accent",
        "on_danger",
        "diff_added",
        "diff_removed",
    ]);
    for name in listed {
        assert!(covered.contains(&name), "{name} takes part in no pair");
    }
}

/// `.name` as a field access somewhere under `dir`, outside the files that define the tokens.
fn used(sources: &[String], name: &str) -> bool {
    let needle = format!(".{name}");
    sources.iter().any(|source| {
        source.match_indices(&needle).any(|(at, _)| {
            let after = source[at + needle.len()..].chars().next();
            !after.is_some_and(|c| c == '(' || c == '_' || c.is_ascii_alphanumeric())
        })
    })
}

fn read_sources(dir: &Path, out: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if path.is_dir() {
            if name != "tests" {
                read_sources(&path, out);
            }
        } else if name.ends_with(".rs")
            && (!name.starts_with("theme_tokens") || name == "theme_tokens_scale.rs")
            && let Ok(text) = std::fs::read_to_string(&path)
        {
            out.push(text);
        }
    }
}

#[test]
fn every_token_is_used() {
    let mut sources = Vec::new();
    read_sources(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut sources,
    );
    let unused: Vec<&str> = FIELDS
        .iter()
        .map(|(name, _)| *name)
        .filter(|name| !used(&sources, name))
        .collect();
    assert!(unused.is_empty(), "tokens nothing draws with: {unused:?}");
}

/// The framework widgets and the terminal draw with the same values as the app.
#[test]
fn the_framework_theme_and_the_terminal_chrome_match_the_tokens() {
    for (theme, tokens) in [
        (lumen_framework::Theme::dark(), ThemeTokens::dark()),
        (lumen_framework::Theme::light(), ThemeTokens::light()),
    ] {
        assert_eq!(theme.bg, tokens.surface);
        assert_eq!(theme.surface, tokens.surface_raised);
        assert_eq!(theme.border, tokens.border);
        assert_eq!(theme.text, tokens.text);
        assert_eq!(theme.muted, tokens.text_muted);
        assert_eq!(theme.control_off, tokens.border_strong);
        assert_eq!(theme.ring, tokens.ring);
    }
    let rgb = |c: Color| (c.r, c.g, c.b);
    for (chrome, tokens) in [
        (
            lumen_terminal::terminal::APP_CHROME_DARK,
            ThemeTokens::dark(),
        ),
        (
            lumen_terminal::terminal::APP_CHROME_LIGHT,
            ThemeTokens::light(),
        ),
    ] {
        assert_eq!(chrome, (rgb(tokens.text), rgb(tokens.surface)));
    }
}
