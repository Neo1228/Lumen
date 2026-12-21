//! A11yI18n: this owner's state tests. Declare test modules here (`mod name;` is
//! `a11y_i18n_parts/name.rs`); only the A11yI18n owner edits this file.

use crate::i18n::Language;

#[test]
fn apple_languages_dump_picks_first_supported_tag() {
    let cases = [
        ("(\n    \"ko-KR\",\n    \"en-KR\"\n)", Some(Language::Ko)),
        (
            "(\n    \"xx-YY\",\n    \"zh-Hant-TW\"\n)",
            Some(Language::ZhHant),
        ),
        ("(\n    \"zh-Hans-CN\"\n)", Some(Language::Zh)),
        ("(\n    ko\n)", None),
        ("", None),
    ];
    for (dump, want) in cases {
        assert_eq!(
            crate::i18n::first_supported_quoted_tag(dump),
            want,
            "{dump:?}"
        );
    }
}

#[test]
fn cjk_chat_timestamps_join_with_a_space() {
    let stamp = 1_766_000_000 - 3 * 86_400;
    let now = 1_766_000_000;
    for (language, joined) in [
        (Language::Ja, true),
        (Language::Zh, true),
        (Language::En, false),
    ] {
        let text = crate::i18n::message_time(language, stamp, now);
        assert_eq!(text.contains(", "), !joined, "{language:?}: {text}");
    }
}

#[test]
fn relative_time_uses_weeks_between_a_week_and_a_month() {
    let now = 10_000_000;
    let cases = [
        (3 * 86_400, Language::En, "3 days ago"),
        (7 * 86_400, Language::En, "1 week ago"),
        (15 * 86_400, Language::En, "2 weeks ago"),
        (15 * 86_400, Language::Ko, "2주 전"),
        (15 * 86_400, Language::Ru, "2 недели назад"),
        (45 * 86_400, Language::En, "1 month ago"),
    ];
    for (age, language, want) in cases {
        assert_eq!(
            crate::i18n::relative_time(language, now - age, now),
            want,
            "{language:?} {age}"
        );
    }
}
