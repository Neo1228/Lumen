//! Icons for the apps in the "Open in" registry: the brand mark of the app, or a neutral tile.

macro_rules! glyph {
    ($name:ident, $body:literal) => {
        const $name: &str = concat!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="3" width="18" height="18" rx="4"/>"#,
            $body,
            "</svg>"
        );
    };
}

glyph!(TERMINAL, r#"<path d="M8 8.5h8M12 8.5v7"/>"#);
glyph!(
    CUSTOM,
    r#"<rect x="6.5" y="8" width="11" height="8" rx="1.5"/>"#
);

/// The mark of a preset, its neutral tile when no mark exists, or a plain window for a custom app.
pub(crate) fn open_in_glyph(id: &str) -> &'static str {
    match crate::view::brand_marks::mark(id) {
        Some((svg, _)) => svg,
        None if id == "terminal" => TERMINAL,
        None => CUSTOM,
    }
}
