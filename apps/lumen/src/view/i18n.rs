//! View-side access to the localisation catalog.
//!
//! The view is built single-threaded on every frame. [`view`](crate::view::view) sets the
//! language once from the state, and every view module renders catalog messages through
//! [`tr`] and [`tr_args`] without carrying the language around.

use std::cell::Cell;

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

/// A catalog message in the current frame's language.
pub(in crate::view) fn tr(id: &str) -> String {
    i18n::text(lang(), id)
}

/// A catalog message with arguments in the current frame's language.
pub(in crate::view) fn tr_args(id: &str, args: &[(&str, Arg<'_>)]) -> String {
    i18n::text_args(lang(), id, args)
}

#[cfg(test)]
mod tests {
    use lumen_state::i18n::lookup;

    /// View modules whose user-facing strings live in the catalog. New user-facing text in
    /// these files must use a catalog id; the test below fails on a raw literal.
    const MODULES: &[(&str, &str)] = &[
        ("shell/status.rs", include_str!("shell/status.rs")),
        ("shell/sidebar.rs", include_str!("shell/sidebar.rs")),
        ("shell/workspaces.rs", include_str!("shell/workspaces.rs")),
        ("shell/dialogs.rs", include_str!("shell/dialogs.rs")),
        ("shell/tabs.rs", include_str!("shell/tabs.rs")),
        (
            "shell/session_tabs.rs",
            include_str!("shell/session_tabs.rs"),
        ),
        ("shell/agents.rs", include_str!("shell/agents.rs")),
        ("shell/rail.rs", include_str!("shell/rail.rs")),
        ("shell/header.rs", include_str!("shell/header.rs")),
        ("shell/popovers.rs", include_str!("shell/popovers.rs")),
        ("shell/dock.rs", include_str!("shell/dock.rs")),
        ("shell/panes.rs", include_str!("shell/panes.rs")),
        (
            "shell/window_controls.rs",
            include_str!("shell/window_controls.rs"),
        ),
        ("pickers/mod.rs", include_str!("pickers/mod.rs")),
        ("pickers/rows.rs", include_str!("pickers/rows.rs")),
        ("chat/mod.rs", include_str!("chat/mod.rs")),
        ("chat/messages.rs", include_str!("chat/messages.rs")),
        ("chat/find_bar.rs", include_str!("chat/find_bar.rs")),
        ("composer.rs", include_str!("composer.rs")),
        ("worker.rs", include_str!("worker.rs")),
        ("approval.rs", include_str!("approval.rs")),
        ("onboarding.rs", include_str!("onboarding.rs")),
        (
            "inspector/source_control.rs",
            include_str!("inspector/source_control.rs"),
        ),
        (
            "inspector/source_control_list.rs",
            include_str!("inspector/source_control_list.rs"),
        ),
        (
            "inspector/source_control_menus.rs",
            include_str!("inspector/source_control_menus.rs"),
        ),
        (
            "inspector/source_control_field.rs",
            include_str!("inspector/source_control_field.rs"),
        ),
    ];

    /// Non-catalog literals that are data, keycaps or format scaffolding rather than English
    /// prose: key names, a status keyword from the state layer, and separator templates.
    const ALLOWED: &[&str] = &[
        "{name} {count}",
        "Failed",
        "{tokens_text} · {cost}",
        "Enter",
        "Esc",
        "{}: {name}",
        "{version} · {}",
        "Ctrl+Shift+",
        "L",
        "{tag}{base} · {body}",
        "{keep}…",
    ];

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

    fn letters(literal: &str) -> bool {
        literal.chars().any(|c| c.is_alphabetic())
    }

    /// Every string literal on one line, with the text before it on that line.
    fn literals(line: &str) -> Vec<(String, String)> {
        let mut out = Vec::new();
        let chars: Vec<char> = line.chars().collect();
        let mut code = String::new();
        let mut index = 0;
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

    #[test]
    fn migrated_view_modules_use_catalog_ids() {
        let mut failures = Vec::new();
        for (name, source) in MODULES {
            for (line_number, line) in source.lines().enumerate() {
                if line.contains("#[allow(") || line.contains("reason =") {
                    continue;
                }
                for (literal, before) in literals(line) {
                    let trimmed = before.trim_end();
                    let is_call = ["tr(", "tr_args(", "tr_count("].iter().any(|name| {
                        trimmed.strip_suffix(name).is_some_and(|head| {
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
                                line_number + 1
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
                        line_number + 1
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
}
