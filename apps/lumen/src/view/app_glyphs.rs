//! Brand-neutral glyphs for the apps in the "Open in" registry.
//!
//! Each preset gets a simple rounded tile with its initial drawn as strokes: no trademarked
//! logos, only generic shapes so rows and menus read at a glance.

macro_rules! glyph {
    ($name:ident, $body:literal) => {
        const $name: &str = concat!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="3" width="18" height="18" rx="4"/>"#,
            $body,
            "</svg>"
        );
    };
}

glyph!(VSCODE, r#"<path d="M8 8.5l4 7.5 4-7.5"/>"#);
glyph!(CURSOR, r#"<path d="M15.5 9.3a4.5 4.5 0 1 0 0 5.4"/>"#);
glyph!(ZED, r#"<path d="M9 8.5h7l-7 7h7"/>"#);
glyph!(XCODE, r#"<path d="M9 8.5l6 7M15 8.5l-6 7"/>"#);
glyph!(
    SUBLIME,
    r#"<path d="M15 9.4c-1.1-.9-4.8-1.2-5.5.5-.7 1.7 2 2 3.5 2.3 1.6.3 4.2.7 3.4 2.5-.8 1.5-4.2 1.4-5.7.5"/>"#
);
glyph!(
    IDEA,
    r#"<path d="M9.5 8.5v7M14 8.5v5.2c0 1.3-.9 2-2.2 2"/>"#
);
glyph!(TERMINAL, r#"<path d="M8 8.5h8M12 8.5v7"/>"#);
glyph!(
    ITERM,
    r#"<circle cx="8.4" cy="9.2" r=".6"/><path d="M8.4 11v4.5M12.6 8.5h4M14.6 8.5v7"/>"#
);
glyph!(FINDER, r#"<path d="M9 15.5v-7h6M9 12h4.5"/>"#);
glyph!(
    CUSTOM,
    r#"<rect x="6.5" y="8" width="11" height="8" rx="1.5"/>"#
);

/// The tile glyph for a preset id, or a plain window for a custom app.
pub(crate) fn open_in_glyph(id: &str) -> &'static str {
    match id {
        "vscode" => VSCODE,
        "cursor" => CURSOR,
        "zed" => ZED,
        "xcode" => XCODE,
        "sublime" => SUBLIME,
        "idea" => IDEA,
        "terminal" => TERMINAL,
        "iterm" => ITERM,
        "finder" => FINDER,
        _ => CUSTOM,
    }
}
