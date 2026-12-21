//! View-side access to the localisation catalog.
//!
//! The view is built single-threaded on every frame. [`view`](crate::view::view) sets the
//! language once from the state, and every view module renders catalog messages through
//! [`tr`] and [`tr_args`] without carrying the language around.

use std::cell::Cell;

use lumen_framework::Align;

use crate::state::i18n::{self, Arg, Language};

thread_local! {
    static LANG: Cell<Language> = const { Cell::new(Language::En) };
}

/// Set the language the following [`tr`] calls translate to.
pub(in crate::view) fn set_lang(lang: Language) {
    LANG.with(|cell| cell.set(lang));
}

/// The language of the current frame.
pub(in crate::view) fn lang() -> Language {
    LANG.with(Cell::get)
}

/// True when the current frame's language reads right to left. The shell mirrors its columns
/// and the layout helpers pick the reading-start edge; none of the shipped languages is RTL,
/// so this is false until an RTL language is added to the language table.
pub(in crate::view) fn is_rtl() -> bool {
    lang().is_rtl()
}

/// The reading-start horizontal alignment for the current language (`Start` for LTR, `End` for
/// RTL). Use this instead of a hard-coded `Align::Start` for text that should follow reading
/// direction.
pub(in crate::view) fn align_start() -> Align {
    if is_rtl() { Align::End } else { Align::Start }
}

/// A catalog message in the current frame's language.
pub(in crate::view) fn tr(id: &str) -> String {
    i18n::text(lang(), id)
}

/// A catalog message with arguments in the current frame's language.
pub(in crate::view) fn tr_args(id: &str, args: &[(&str, Arg<'_>)]) -> String {
    i18n::text_args(lang(), id, args)
}

/// A catalog message whose plural block counts `n`.
pub(in crate::view) fn tr_count(id: &str, n: usize) -> String {
    i18n::text_args(lang(), id, &[("n", Arg::Usize(n))])
}

#[cfg(test)]
mod tests {
    use lumen_state::i18n::{argument_names, lookup};

    /// View modules whose user-facing strings live in the catalog. New user-facing text in
    /// these files must use a catalog id; the test below fails on a raw literal.
    const MODULES: &[(&str, &str)] = &[
        ("about_dialog.rs", include_str!("about_dialog.rs")),
        ("access.rs", include_str!("access.rs")),
        ("agents_catalog.rs", include_str!("agents_catalog.rs")),
        ("app_menu.rs", include_str!("app_menu.rs")),
        ("approval.rs", include_str!("approval.rs")),
        ("artifacts.rs", include_str!("artifacts.rs")),
        ("automations.rs", include_str!("automations.rs")),
        ("browser.rs", include_str!("browser.rs")),
        ("chat/blocks.rs", include_str!("chat/blocks.rs")),
        ("chat/code.rs", include_str!("chat/code.rs")),
        ("chat/code_block.rs", include_str!("chat/code_block.rs")),
        ("chat/estimate.rs", include_str!("chat/estimate.rs")),
        ("chat/find_bar.rs", include_str!("chat/find_bar.rs")),
        ("chat/inline.rs", include_str!("chat/inline.rs")),
        ("chat/layout.rs", include_str!("chat/layout.rs")),
        ("chat/messages.rs", include_str!("chat/messages.rs")),
        ("chat/mod.rs", include_str!("chat/mod.rs")),
        ("chat/select.rs", include_str!("chat/select.rs")),
        ("chat/table.rs", include_str!("chat/table.rs")),
        ("chat/tool_card.rs", include_str!("chat/tool_card.rs")),
        ("chat/tools.rs", include_str!("chat/tools.rs")),
        ("composer.rs", include_str!("composer.rs")),
        ("context_menu.rs", include_str!("context_menu.rs")),
        ("dashboard.rs", include_str!("dashboard.rs")),
        ("forge_checks.rs", include_str!("forge_checks.rs")),
        ("forge_pages.rs", include_str!("forge_pages.rs")),
        ("history.rs", include_str!("history.rs")),
        ("inbox.rs", include_str!("inbox.rs")),
        ("inspector/debug.rs", include_str!("inspector/debug.rs")),
        ("inspector/diff.rs", include_str!("inspector/diff.rs")),
        (
            "inspector/diff_conflict.rs",
            include_str!("inspector/diff_conflict.rs"),
        ),
        (
            "inspector/diff_preview.rs",
            include_str!("inspector/diff_preview.rs"),
        ),
        ("inspector/files.rs", include_str!("inspector/files.rs")),
        ("inspector/notes.rs", include_str!("inspector/notes.rs")),
        ("inspector/search.rs", include_str!("inspector/search.rs")),
        (
            "inspector/source_control.rs",
            include_str!("inspector/source_control.rs"),
        ),
        (
            "inspector/source_control_field.rs",
            include_str!("inspector/source_control_field.rs"),
        ),
        (
            "inspector/source_control_list.rs",
            include_str!("inspector/source_control_list.rs"),
        ),
        (
            "inspector/source_control_menus.rs",
            include_str!("inspector/source_control_menus.rs"),
        ),
        ("inspector/viewer.rs", include_str!("inspector/viewer.rs")),
        (
            "inspector/viewer_editor.rs",
            include_str!("inspector/viewer_editor.rs"),
        ),
        (
            "inspector/viewer_editor_lsp.rs",
            include_str!("inspector/viewer_editor_lsp.rs"),
        ),
        (
            "inspector/viewer_header.rs",
            include_str!("inspector/viewer_header.rs"),
        ),
        (
            "inspector/viewer_markdown.rs",
            include_str!("inspector/viewer_markdown.rs"),
        ),
        (
            "inspector/viewer_table.rs",
            include_str!("inspector/viewer_table.rs"),
        ),
        (
            "inspector/viewer_tabs.rs",
            include_str!("inspector/viewer_tabs.rs"),
        ),
        ("mod.rs", include_str!("mod.rs")),
        ("onboarding.rs", include_str!("onboarding.rs")),
        ("overlays.rs", include_str!("overlays.rs")),
        ("pages.rs", include_str!("pages.rs")),
        ("pickers/context.rs", include_str!("pickers/context.rs")),
        ("pickers/mod.rs", include_str!("pickers/mod.rs")),
        ("pickers/rows.rs", include_str!("pickers/rows.rs")),
        ("settings/about.rs", include_str!("settings/about.rs")),
        ("settings/accounts.rs", include_str!("settings/accounts.rs")),
        ("settings/agent.rs", include_str!("settings/agent.rs")),
        (
            "settings/extensions.rs",
            include_str!("settings/extensions.rs"),
        ),
        ("settings/fields.rs", include_str!("settings/fields.rs")),
        ("settings/general.rs", include_str!("settings/general.rs")),
        ("settings/mcp.rs", include_str!("settings/mcp.rs")),
        ("settings/mobile.rs", include_str!("settings/mobile.rs")),
        ("settings/mod.rs", include_str!("settings/mod.rs")),
        ("settings/nav.rs", include_str!("settings/nav.rs")),
        ("settings/qr.rs", include_str!("settings/qr.rs")),
        ("settings/repo.rs", include_str!("settings/repo.rs")),
        ("settings/rows.rs", include_str!("settings/rows.rs")),
        (
            "settings/shortcuts.rs",
            include_str!("settings/shortcuts.rs"),
        ),
        (
            "settings/shortcuts_pane.rs",
            include_str!("settings/shortcuts_pane.rs"),
        ),
        ("settings/system.rs", include_str!("settings/system.rs")),
        ("shell/agents.rs", include_str!("shell/agents.rs")),
        ("shell/board.rs", include_str!("shell/board.rs")),
        ("shell/dialogs.rs", include_str!("shell/dialogs.rs")),
        ("shell/dock.rs", include_str!("shell/dock.rs")),
        ("shell/header.rs", include_str!("shell/header.rs")),
        ("shell/nav_icons.rs", include_str!("shell/nav_icons.rs")),
        ("shell/panes.rs", include_str!("shell/panes.rs")),
        ("shell/pet.rs", include_str!("shell/pet.rs")),
        ("shell/popovers.rs", include_str!("shell/popovers.rs")),
        ("shell/rail.rs", include_str!("shell/rail.rs")),
        (
            "shell/session_tabs.rs",
            include_str!("shell/session_tabs.rs"),
        ),
        ("shell/sidebar.rs", include_str!("shell/sidebar.rs")),
        ("shell/status.rs", include_str!("shell/status.rs")),
        ("shell/tabs.rs", include_str!("shell/tabs.rs")),
        (
            "shell/window_controls.rs",
            include_str!("shell/window_controls.rs"),
        ),
        ("shell/workspaces.rs", include_str!("shell/workspaces.rs")),
        ("skills.rs", include_str!("skills.rs")),
        ("stats.rs", include_str!("stats.rs")),
        ("terminal.rs", include_str!("terminal.rs")),
        ("text.rs", include_str!("text.rs")),
        ("toasts.rs", include_str!("toasts.rs")),
        ("image_lightbox.rs", include_str!("image_lightbox.rs")),
        ("mention_popup.rs", include_str!("mention_popup.rs")),
        ("queue_panel.rs", include_str!("queue_panel.rs")),
        ("todo_panel.rs", include_str!("todo_panel.rs")),
        ("widgets/overlay.rs", include_str!("widgets/overlay.rs")),
        ("worker.rs", include_str!("worker.rs")),
    ];

    /// Non-catalog literals that are data, keycaps or format scaffolding rather than English
    /// prose: key names, a status keyword from the state layer, and separator templates.
    /// Lines that carry a data table may end with `// i18n-ignore`.
    const ALLOWED: &[&str] = &[
        "{name} {count}",
        "Failed",
        "{tokens_text} · {cost}",
        "Enter",
        "Esc",
        "{}: {name}",
        "{version} · {}",
        "Ctrl+Shift+",
        "Ctrl+",
        "⌘{letter}",
        "L",
        "R",
        "{tag}{base} · {body}",
        "{keep}…",
        "Created",
        "All",
        "Aa",
        "W",
        "data directory",
        "M",
        "{SETTINGS_GROUP_MARKER}{title}",
        "git diff",
        "diff ",
        "UTF-8",
        "LF",
        "now",
        "CARGO_PKG_VERSION",
        " · {failure}",
        "{} {} (#{id})",
        "{at} / {n}",
        "{n:>digits$}",
        "+{added} −{removed}",
        r"\x89PNG\r\n\x1a\n",
        "{image_note} · {}",
        " · {encoding} · {eol}",
        " · {d}",
        "Ctrl+{letter}",
        "B",
        "N",
        "I",
        "F",
        "{branch} · {}",
        "{branch} · {} · {}",
        "{place} · {source}",
        "{:.1} MB",
        "{:.1} KB",
        "{size} B",
        "#L",
        "{minutes}m {secs}s",
        "{}h {}m {secs}s",
        "{:.1}M",
        "{:.1}K",
        "index ",
        "Tab",
        "{label} {count}",
        "{label} {n}",
        "{name} {n}",
        "{label} {title_text}",
        " is already used by ",
        "Ctrl, Alt, Shift",
        " · {extension}",
        r"{recorders}\n{local}\n{endpoint}",
        "\\\"url\\\"",
        "') else {",
        "Claude",
        r"{trimmed}\u{2026}",
    ];

    /// [`MODULES`] plus every file the owners add under `view/<owner>_parts/` and
    /// `view/<owner>_parts.rs`: those are scanned automatically, so adding a view module needs no
    /// edit to the list above.
    fn all_modules() -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = MODULES
            .iter()
            .map(|(name, source)| ((*name).to_owned(), (*source).to_owned()))
            .collect();
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/view");
        let mut stack = vec![root.clone()];
        let mut found: Vec<std::path::PathBuf> = Vec::new();
        while let Some(dir) = stack.pop() {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                let rel = path.strip_prefix(&root).unwrap_or(&path).to_path_buf();
                let top = rel
                    .components()
                    .next()
                    .and_then(|part| part.as_os_str().to_str())
                    .unwrap_or("");
                let in_part = top.ends_with("_parts") || top.ends_with("_parts.rs");
                if path.is_dir() {
                    if in_part {
                        stack.push(path);
                    }
                } else if in_part && path.extension().is_some_and(|ext| ext == "rs") {
                    found.push(path);
                }
            }
        }
        found.sort();
        for path in found {
            if let Ok(source) = std::fs::read_to_string(&path) {
                let name = path
                    .strip_prefix(&root)
                    .unwrap_or(&path)
                    .display()
                    .to_string();
                out.push((name, source));
            }
        }
        out
    }

    fn technical(literal: &str) -> bool {
        literal.chars().all(|c| {
            c.is_ascii_lowercase()
                || c.is_ascii_digit()
                || matches!(
                    c,
                    '.' | '_' | '-' | ':' | '/' | '#' | '|' | '{' | '}' | '?' | '+' | '*'
                )
        })
    }

    /// Remove escapes such as `\u{00d7}` so glyph-only literals are not treated as prose.
    fn visible(literal: &str) -> String {
        let mut out = String::new();
        let mut chars = literal.chars().peekable();
        while let Some(c) = chars.next() {
            if c == '\\' {
                match chars.next() {
                    Some('u') => {
                        if chars.peek() == Some(&'{') {
                            chars.next();
                            for inner in chars.by_ref() {
                                if inner == '}' {
                                    break;
                                }
                            }
                        }
                    }
                    Some(_) => out.push(' '),
                    None => {}
                }
            } else {
                out.push(c);
            }
        }
        out
    }

    fn letters(literal: &str) -> bool {
        visible(literal).chars().any(|c| c.is_alphabetic())
    }

    /// Every string literal on one line, with the text before it on that line.
    fn literals(line: &str) -> Vec<(String, String)> {
        let mut out = Vec::new();
        let chars: Vec<char> = line.chars().collect();
        let mut code = String::new();
        let mut index = 0;
        if line.contains("r#\"") {
            return out;
        }
        while index < chars.len() {
            let ch = chars[index];
            if ch == '"' {
                let start = code.chars().count();
                let mut literal = String::new();
                code.push('"');
                index += 1;
                while index < chars.len() {
                    let inner = chars[index];
                    if inner == '\\' && index + 1 < chars.len() {
                        literal.push(inner);
                        literal.push(chars[index + 1]);
                        code.push(inner);
                        code.push(chars[index + 1]);
                        index += 2;
                        continue;
                    }
                    code.push(inner);
                    index += 1;
                    if inner == '"' {
                        break;
                    }
                    literal.push(inner);
                }
                let before: String = code.chars().take(start).collect();
                out.push((literal, before));
                continue;
            }
            if ch == '/' && index + 1 < chars.len() && chars[index + 1] == '/' {
                break;
            }
            code.push(ch);
            index += 1;
        }
        out
    }

    /// Lines of a module outside `#[cfg(test)]` modules (tests assert English strings).
    fn active_lines(source: &str) -> Vec<(usize, &str)> {
        let mut out = Vec::new();
        let mut in_tests = false;
        let mut depth = 0i32;
        for (number, line) in source.lines().enumerate() {
            if in_tests {
                depth += line.matches('{').count() as i32;
                depth -= line.matches('}').count() as i32;
                if depth <= 0 && line.contains('}') {
                    in_tests = false;
                }
                continue;
            }
            if line.trim_start().starts_with("#[cfg(test)]") {
                in_tests = true;
                depth = 0;
                continue;
            }
            out.push((number + 1, line));
        }
        out
    }

    #[test]
    fn migrated_view_modules_use_catalog_ids() {
        let mut failures = Vec::new();
        for (name, source) in all_modules() {
            for (line_number, line) in active_lines(&source) {
                if line.contains("#[allow(")
                    || line.contains("reason =")
                    || line.contains("// i18n-ignore")
                {
                    continue;
                }
                for (literal, before) in literals(line) {
                    let trimmed = before.trim_end();
                    let is_call = ["tr(", "tr_args(", "tr_count("].iter().any(|call| {
                        trimmed.strip_suffix(call).is_some_and(|head| {
                            !head
                                .chars()
                                .next_back()
                                .is_some_and(|c| c.is_alphanumeric() || c == '_')
                        })
                    });
                    if is_call {
                        if lookup(&literal).is_none() {
                            failures.push(format!(
                                "{name}:{}: unknown catalog id {literal:?}",
                                line_number
                            ));
                        }
                        continue;
                    }
                    if literal.is_empty()
                        || technical(&literal)
                        || !letters(&literal)
                        || ALLOWED.contains(&literal.as_str())
                    {
                        continue;
                    }
                    failures.push(format!(
                        "{name}:{}: raw user-facing literal {literal:?}; use a catalog id",
                        line_number
                    ));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "localisation lint failed:\n{}",
            failures.join("\n")
        );
    }

    /// Every `tr_args("id", &[...])` and `tr_count("id", ...)` literal call passes the
    /// arguments its catalog message reads; a plural message is used through `tr_count`.
    #[test]
    fn catalog_calls_pass_their_arguments_and_plurals() {
        let mut failures = Vec::new();
        for (name, source) in all_modules() {
            let active: String = active_lines(&source)
                .into_iter()
                .map(|(_, line)| format!("{line}\n"))
                .collect();
            let bytes = active.as_bytes();
            let mut cursor = 0;
            loop {
                let next = ["tr_args(", "tr_count("]
                    .iter()
                    .filter_map(|pat| active[cursor..].find(pat))
                    .min();
                let Some(offset) = next else { break };
                let start = cursor + offset;
                let (call, end) = if active[start..].starts_with("tr_args(") {
                    ("tr_args", start + "tr_args(".len())
                } else {
                    ("tr_count", start + "tr_count(".len())
                };
                cursor = end;
                if !active[end..].starts_with('"') {
                    continue;
                }
                let id_end = active[end + 1..].find('"').map(|i| end + 1 + i);
                let Some(id_end) = id_end else { continue };
                let id = &active[end + 1..id_end];
                if lookup(id).is_none() {
                    continue;
                }
                // Take the balanced call body.
                let mut depth = 1i32;
                let mut close = id_end;
                for (index, ch) in active[id_end + 1..].char_indices() {
                    match ch {
                        '(' => depth += 1,
                        ')' => {
                            depth -= 1;
                            if depth == 0 {
                                close = id_end + 1 + index;
                                break;
                            }
                        }
                        _ => {}
                    }
                }
                let body = &active[id_end..close.min(bytes.len())];
                let Some(message) = lookup(id) else { continue };
                let needed = argument_names(message.source).unwrap_or_default();
                let is_plural = message.source.contains("plural");
                if call == "tr_count" {
                    if !is_plural || needed != vec!["n".to_owned()] {
                        failures.push(format!(
                            "{name}: tr_count id {id:?} is not a simple {{n}} plural"
                        ));
                    }
                    continue;
                }
                if is_plural {
                    let has_n = body.contains("(\"n\"");
                    if !has_n {
                        failures.push(format!("{name}: plural id {id:?} needs an n argument"));
                    }
                }
                for arg in needed {
                    let needle = format!("(\"{arg}\"");
                    if !body.contains(&needle) {
                        failures.push(format!("{name}: call to {id:?} misses argument {arg:?}"));
                    }
                }
            }
        }
        assert!(
            failures.is_empty(),
            "catalog argument check failed:\n{}",
            failures.join("\n")
        );
    }

    #[test]
    fn layout_direction_defaults_to_left_to_right() {
        use super::{align_start, is_rtl, set_lang};
        use lumen_state::i18n::Language;
        set_lang(Language::En);
        assert!(!is_rtl());
        assert_eq!(align_start(), lumen_framework::Align::Start);
        set_lang(Language::Ja);
        assert!(!is_rtl());
        assert_eq!(align_start(), lumen_framework::Align::Start);
        set_lang(Language::En);
    }
}
