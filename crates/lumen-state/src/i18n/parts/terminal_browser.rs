//! TerminalBrowser: new localised messages. See [`super`] for the entry format and the rules.
//!
//! Only the TerminalBrowser owner edits this file. Keep entries sorted by id and prefix every id with
//! `terminal_browser.`.

#[allow(
    unused_imports,
    reason = "`msg` is unused while the owner has not added a message yet"
)]
use super::{PartMessage, msg};

pub(super) static MESSAGES: &[PartMessage] = &[
    // msg!("terminal_browser.area.name",
    //     en: "Source", ko: "원문", zh: "原文", zh_hant: "原文", ja: "原文", es: "Original",
    //     fr: "Source", pt: "Original", ru: "Оригинал", tr: "Kaynak", de: "Quelle"),
];
