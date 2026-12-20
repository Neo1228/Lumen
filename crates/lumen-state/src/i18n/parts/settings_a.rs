//! SettingsA: new localised messages. See [`super`] for the entry format and the rules.
//!
//! Only the SettingsA owner edits this file. Keep entries sorted by id and prefix every id with
//! `settings_a.`.

#[allow(
    unused_imports,
    reason = "`msg` is unused while the owner has not added a message yet"
)]
use super::{PartMessage, msg};

pub(super) static MESSAGES: &[PartMessage] = &[
    // msg!("settings_a.area.name",
    //     en: "Source", ko: "원문", zh: "原文", zh_hant: "原文", ja: "原文", es: "Original",
    //     fr: "Source", pt: "Original", ru: "Оригинал", tr: "Kaynak", de: "Quelle"),
];
