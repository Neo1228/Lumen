//! Fixup: new localised messages. See [`super`] for the entry format and the rules.
//!
//! Only the Fixup owner edits this file. Keep entries sorted by id and prefix every id with
//! `fixup.`.

#[allow(
    unused_imports,
    reason = "`msg` is unused while the owner has not added a message yet"
)]
use super::{PartMessage, msg};

pub(super) static MESSAGES: &[PartMessage] = &[
    msg!("fixup.settings.experimental_description",
        en: "New features that are still taking shape. Give them a try.", ko: "아직 다듬는 중인 새 기능입니다. 한번 사용해 보세요.", zh: "仍在成形中的新功能，欢迎试用。", zh_hant: "仍在成形中的新功能，歡迎試用。",
        ja: "まだ形になりつつある新機能です。ぜひお試しください。", es: "Funciones nuevas que aún están tomando forma. Pruébalas.", fr: "Nouvelles fonctionnalités encore en cours de définition. Essayez-les.", pt: "Novos recursos que ainda estão tomando forma. Experimente.", ru: "Новые функции, которые ещё дорабатываются. Попробуйте их.", tr: "Hâlâ şekillenmekte olan yeni özellikler. Bir deneyin.", de: "Neue Funktionen, die noch Gestalt annehmen. Probier sie aus."),
    // msg!("fixup.area.name",
    //     en: "Source", ko: "원문", zh: "原文", zh_hant: "原文", ja: "原文", es: "Original",
    //     fr: "Source", pt: "Original", ru: "Оригинал", tr: "Kaynak", de: "Quelle"),
];
