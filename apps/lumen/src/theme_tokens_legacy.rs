//! Colour keys of stored theme files. A file without `"version": 2` was written with the token
//! names of Lumen before the palette of its own; its keys are read as the tokens that took over
//! their role, so a theme somebody made keeps its colours.

use crate::state::ThemeFile;

/// `(old key, token)`, in the order they apply: when several old keys joined one token, the one
/// further down wins when a file sets both.
const FORMER_KEYS: &[(&str, &str)] = &[
    ("background", "surface"),
    ("editor_surface", "surface"),
    ("chat_sheet", "surface"),
    ("chat_canvas", "surface"),
    ("panel_surface", "surface_raised"),
    ("dialog_surface", "surface_raised"),
    ("popover", "surface_raised"),
    ("chat_composer_surface", "surface_raised"),
    ("card", "surface_raised"),
    ("chat_code_surface", "surface_side"),
    ("sidebar", "surface_side"),
    ("shell_frame", "surface_frame"),
    ("worktree_sidebar", "surface_frame"),
    ("sidebar_accent", "fill"),
    ("explorer_hover", "fill"),
    ("chat_inline_code_surface", "fill"),
    ("chat_user_surface", "fill"),
    ("secondary", "fill"),
    ("chat_selection", "selected"),
    ("explorer_selected", "selected"),
    ("worktree_sidebar_accent", "selected"),
    ("accent", "selected"),
    ("tab_hover", "hover"),
    ("input", "wash"),
    ("chat_user_border", "border"),
    ("chat_code_border", "border"),
    ("chat_inline_code_border", "border"),
    ("menu_separator", "border"),
    ("sidebar_border", "border"),
    ("worktree_sidebar_border", "border"),
    ("border", "border"),
    ("tab_strip_divider", "border_raised"),
    ("worktree_sidebar_section_divider", "border_raised"),
    ("floating_border", "border_raised"),
    ("menu_border", "border_raised"),
    ("panel_border", "border_raised"),
    ("control_off", "border_strong"),
    ("split_divider", "border_strong"),
    ("chat_composer_border", "border_strong"),
    ("input", "border_strong"),
    ("split_divider_hover", "ring"),
    ("sidebar_ring", "ring"),
    ("worktree_sidebar_ring", "ring"),
    ("chat_focus_ring", "ring"),
    ("ring", "ring"),
    ("popover_foreground", "text"),
    ("secondary_foreground", "text"),
    ("accent_foreground", "text"),
    ("sidebar_foreground", "text"),
    ("worktree_sidebar_foreground", "text"),
    ("worktree_sidebar_accent_foreground", "text"),
    ("tab_active_foreground", "text"),
    ("terminal_foreground", "text"),
    ("chat_foreground_strong", "text"),
    ("foreground", "text"),
    ("chat_code_foreground", "text_body"),
    ("chat_foreground", "text_body"),
    ("tab_inactive_foreground", "text_muted"),
    ("muted_foreground", "text_muted"),
    ("chat_hint", "text_subtle"),
    ("chat_foreground_faint", "text_subtle"),
    ("primary", "accent"),
    ("primary_foreground", "on_accent"),
    ("destructive", "danger"),
    ("destructive_foreground", "on_danger"),
    ("warning_text", "warning"),
    ("chat_unread", "info"),
    ("callout_note", "info"),
    ("callout_important", "important"),
    ("diff_added_background", "diff_added"),
    ("diff_removed_background", "diff_removed"),
];

/// The `(token, value)` pairs a theme file sets, in the order they apply.
pub(super) fn theme_keys(theme: &ThemeFile) -> Vec<(&str, &str)> {
    let current = theme
        .colors
        .iter()
        .map(|(key, value)| (key.as_str(), value.as_str()));
    if theme.version.is_some_and(|version| version >= 2) {
        return current.collect();
    }
    let mut pairs: Vec<(&str, &str)> = FORMER_KEYS
        .iter()
        .filter_map(|(old, token)| theme.colors.get(*old).map(|value| (*token, value.as_str())))
        .collect();
    // A token name in an old file is taken as it says, except `accent`: it meant the selected
    // fill, which the table above has already given it.
    pairs.extend(current.filter(|(key, _)| !FORMER_KEYS.iter().any(|(old, _)| old == key)));
    pairs
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(json: &str) -> Vec<(String, String)> {
        let theme = ThemeFile::parse(json).unwrap();
        theme_keys(&theme)
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value.to_owned()))
            .collect()
    }

    fn pair(key: &str, value: &str) -> (String, String) {
        (key.to_owned(), value.to_owned())
    }

    #[test]
    fn a_stored_theme_with_the_former_names_keeps_its_colours() {
        let got = keys(
            r##"{"name":"Old","colors":{"accent":"#112233","card":"#445566",
                "panel_surface":"#010101","muted_foreground":"#778899"}}"##,
        );
        // `accent` meant the selected fill, and `card` wins over the other card grey.
        assert_eq!(
            got,
            [
                pair("surface_raised", "#010101"),
                pair("surface_raised", "#445566"),
                pair("selected", "#112233"),
                pair("text_muted", "#778899"),
            ]
        );
    }

    #[test]
    fn a_versioned_theme_uses_the_token_names() {
        let got = keys(r##"{"name":"New","version":2,"colors":{"accent":"#112233"}}"##);
        assert_eq!(got, [pair("accent", "#112233")]);
    }
}
