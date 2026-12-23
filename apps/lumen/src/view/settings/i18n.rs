//! Interface language of the Settings page: English source strings looked up in the catalog.
//!
//! The page is built single-threaded on every frame, so the language is set once at the top of
//! `settings_page` and every row builder asks [`tr`] without carrying it around. A string with no
//! catalog entry stays English (what the user typed, paths, counts and tool output).

use crate::state::Language;

/// Set the language the following [`tr`] calls translate to.
pub(in crate::view) fn set_lang(lang: Language) {
    crate::view::i18n::set_lang(lang);
}

pub(in crate::view) fn lang() -> Language {
    crate::view::i18n::lang()
}

/// `text` (a catalog id or an English source from state metadata) in the page language.
pub(in crate::view) fn tr(text: &str) -> String {
    if lumen_state::i18n::lookup(text).is_some() {
        return crate::view::i18n::tr(text);
    }
    // A lowercase single token is user data (branch or remote name), never interface copy:
    // the source "main" must not rewrite the branch `main`.
    let token = text.starts_with(char::is_lowercase) && !text.contains(char::is_whitespace);
    if lang() == Language::En || token {
        return text.to_owned();
    }
    lumen_state::i18n::tr_source(text)
}

/// The Korean text for a source string, if the catalog has one.
#[cfg(test)]
pub(in crate::view) fn ko(text: &str) -> Option<&'static str> {
    lumen_state::i18n::catalog()
        .iter()
        .find(|message| message.source == text)
        .and_then(|message| Language::Ko.translation(message.id))
}
