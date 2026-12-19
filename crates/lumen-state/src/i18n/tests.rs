use super::*;

#[test]
fn catalog_is_sorted_unique_and_complete() {
    let mut previous = "";
    for message in CATALOG {
        assert!(!message.id.is_empty(), "an entry has an empty id");
        assert!(
            message.id > previous,
            "catalog is not sorted or has a duplicate id: {:?}",
            message.id
        );
        previous = message.id;
        assert!(
            !message.source.trim().is_empty(),
            "{} has no English source",
            message.id
        );
        assert!(
            !message.ko.trim().is_empty(),
            "{} has no Korean translation",
            message.id
        );
        assert!(
            argument_names(message.source).is_ok(),
            "{} has a malformed English template",
            message.id
        );
        assert!(
            argument_names(message.ko).is_ok(),
            "{} has a malformed Korean template",
            message.id
        );
        let names = template_arguments(message);
        let values: Vec<Arg<'_>> = names.iter().map(|_| Arg::Usize(2)).collect();
        let args: Vec<(&str, Arg<'_>)> = names.iter().map(String::as_str).zip(values).collect();
        for language in Language::ALL {
            assert!(
                render(language, message.template(language), &args).is_ok(),
                "{} does not render in {language:?}",
                message.id
            );
        }
    }
}

/// Argument names from both templates so every template renders.
fn template_arguments(message: &Message) -> Vec<String> {
    let mut names: Vec<String> = argument_names(message.source).unwrap_or_default();
    if let Ok(ko) = argument_names(message.ko) {
        for name in ko {
            if !names.contains(&name) {
                names.push(name);
            }
        }
    }
    names
}

#[test]
fn source_and_korean_use_the_same_arguments() {
    for message in CATALOG {
        let source = argument_names(message.source)
            .unwrap_or_else(|err| panic!("{} source: {err}", message.id));
        let korean =
            argument_names(message.ko).unwrap_or_else(|err| panic!("{} korean: {err}", message.id));
        let source_sorted = sorted(&source);
        let korean_sorted = sorted(&korean);
        assert_eq!(
            source_sorted, korean_sorted,
            "{} argument mismatch between source and Korean",
            message.id
        );
    }
}

fn sorted(names: &[String]) -> Vec<String> {
    let mut out = names.to_vec();
    out.sort();
    out.dedup();
    out
}

#[test]
fn formatter_handles_arguments_and_plurals() {
    let args = [("n", Arg::Usize(1)), ("name", Arg::Str("Lumen"))];
    assert_eq!(
        render(Language::En, "{name} has {n} open file", &args).expect("render"),
        "Lumen has 1 open file"
    );
    let args = [("n", Arg::Usize(3))];
    assert_eq!(
        render(
            Language::En,
            "{n, plural, one {1 file} other {# files}}",
            &args
        )
        .expect("render"),
        "3 files"
    );
    assert_eq!(
        render(
            Language::En,
            "{n, plural, one {1 file} other {# files}}",
            &[("n", Arg::Usize(1))]
        )
        .expect("render"),
        "1 file"
    );
    assert_eq!(
        render(
            Language::Ko,
            "{n, plural, one {1 file} other {# files}}",
            &args
        )
        .expect("render"),
        "3 files"
    );
    assert_eq!(
        render(Language::En, "{n} files", &[("n", Arg::I64(1200))]).expect("render"),
        "1,200 files"
    );
}

#[test]
fn josa_attaches_the_particle_for_the_ending() {
    let pair = |template: &str, value: &str| {
        render(Language::Ko, template, &[("name", Arg::Str(value))]).expect("render")
    };
    // Hangul: final consonant takes the first particle, a vowel the second.
    assert_eq!(pair("{name, josa, 을, 를}", "파일"), "파일을");
    assert_eq!(pair("{name, josa, 을, 를}", "폴더"), "폴더를");
    assert_eq!(pair("{name, josa, 이, 가}", "폴더"), "폴더가");
    assert_eq!(pair("{name, josa, 은, 는}", "파일"), "파일은");
    assert_eq!(pair("{name, josa, 은, 는}", "폴더"), "폴더는");
    // ㄹ takes 로, other consonants take 으로, vowels take 로.
    assert_eq!(pair("{name, josa, 으로, 로}", "파일"), "파일로");
    assert_eq!(pair("{name, josa, 으로, 로}", "폴더"), "폴더로");
    assert_eq!(pair("{name, josa, 으로, 로}", "저장소"), "저장소로");
    assert_eq!(pair("{name, josa, 으로, 로}", "문서함"), "문서함으로");
    // Latin letters, digits and trailing punctuation.
    assert_eq!(pair("{name, josa, 을, 를}", "Lumen"), "Lumen을");
    assert_eq!(pair("{name, josa, 을, 를}", "cargo"), "cargo를");
    assert_eq!(
        pair("{name, josa, 은, 는}", "pull request"),
        "pull request는"
    );
    assert_eq!(pair("{name, josa, 이, 가}", "1"), "1이");
    assert_eq!(pair("{name, josa, 이, 가}", "2"), "2가");
    assert_eq!(pair("{name, josa, 이, 가}", "3"), "3이");
    assert_eq!(pair("{name, josa, 이, 가}", "4"), "4가");
    assert_eq!(pair("{name, josa, 이, 가}", "10"), "10이");
    assert_eq!(pair("{name, josa, 을, 를}", "파일)"), "파일)을");
    assert_eq!(pair("{name, josa, 으로, 로}", "1"), "1로");
    assert_eq!(pair("{name, josa, 으로, 로}", "2"), "2로");
    assert_eq!(pair("{name, josa, 으로, 로}", "3"), "3으로");
    // The formatter counts as one argument name and a number argument renders grouped.
    assert_eq!(
        argument_names("승인 #{id, josa, 은, 는}").expect("names"),
        vec!["id".to_owned()]
    );
    assert_eq!(
        render(
            Language::Ko,
            "{n, josa, 이, 가}",
            &[("n", Arg::Usize(1200))]
        )
        .expect("render"),
        "1,200이"
    );
}

#[test]
fn josa_reports_malformed_selectors() {
    assert!(render(Language::Ko, "{name, josa, 을}", &[("name", Arg::Str("a"))]).is_err());
    assert!(
        render(
            Language::Ko,
            "{name, josa, , 를}",
            &[("name", Arg::Str("a"))]
        )
        .is_err()
    );
    assert!(
        render(
            Language::Ko,
            "{name, josa, 을, 를",
            &[("name", Arg::Str("a"))]
        )
        .is_err()
    );
    assert_eq!(
        render(Language::Ko, "{name, josa, 을, 를}", &[]),
        Err(FormatError::MissingArgument("name".to_owned()))
    );
    assert_eq!(
        render(Language::Ko, "{name, nope, x}", &[("name", Arg::Str("a"))]),
        Err(FormatError::Malformed(
            "unknown formatter \"nope\"".to_owned()
        ))
    );
}

/// Dynamic names carry real particles rather than the ambiguous `을(를)` form.
#[test]
fn korean_templates_use_the_josa_formatter_instead_of_parentheses() {
    for message in CATALOG {
        for legacy in ["을(를)", "이(가)", "은(는)", "과(와)", "와(과)", "(으)로"] {
            assert!(
                !message.ko.contains(legacy),
                "{} still uses {legacy}: {}",
                message.id,
                message.ko
            );
        }
    }
}

#[test]
fn formatter_reports_missing_and_malformed_arguments() {
    assert_eq!(
        render(Language::En, "Hello {name}", &[]),
        Err(FormatError::MissingArgument("name".to_owned()))
    );
    assert_eq!(
        render(
            Language::En,
            "{n, plural, one {a} other {# b}}",
            &[("n", Arg::Str("many"))]
        ),
        Err(FormatError::NotANumber("n".to_owned()))
    );
    assert!(render(Language::En, "open {", &[]).is_err());
    assert!(render(Language::En, "close }", &[]).is_err());
    assert_eq!(
        render(
            Language::En,
            "{n, plural, one {a}}",
            &[("n", Arg::Usize(1))]
        ),
        Err(FormatError::MissingOther("n".to_owned()))
    );
}

#[test]
fn numbers_follow_the_language_grouping() {
    assert_eq!(format_number(Language::En, 1_234_567), "1,234,567");
    assert_eq!(format_number(Language::Ko, -1234), "-1,234");
    assert_eq!(format_number(Language::En, 0), "0");
    assert_eq!(format_float(Language::En, 1234.5, 2), "1,234.50");
    assert_eq!(format_float(Language::Ko, -12.345, 1), "-12.3");
}

#[test]
fn dates_and_times_are_localized() {
    // 2026-12-19 14:05:00 UTC
    let stamp = 1_797_689_100;
    assert_eq!(format_date(Language::En, stamp), "Dec 19, 2026");
    assert_eq!(format_date(Language::Ko, stamp), "2026년 12월 19일");
    assert_eq!(format_datetime(Language::En, stamp), "Dec 19, 2026 · 14:05");
    assert_eq!(
        format_datetime(Language::Ko, stamp),
        "2026년 12월 19일 14:05"
    );
    assert_eq!(format_time(stamp), "14:05");
    assert_eq!(format_date(Language::En, 0), "Jan 1, 1970");
}

#[test]
fn relative_time_pluralizes_and_translates() {
    let now = 1_000_000;
    assert_eq!(relative_time(Language::En, now - 10, now), "just now");
    assert_eq!(relative_time(Language::Ko, now - 10, now), "방금 전");
    assert_eq!(relative_time(Language::En, now - 60, now), "1 minute ago");
    assert_eq!(relative_time(Language::En, now - 120, now), "2 minutes ago");
    assert_eq!(relative_time(Language::Ko, now - 180, now), "3분 전");
    assert_eq!(relative_time(Language::En, now - 7200, now), "2 hours ago");
    assert_eq!(relative_time(Language::Ko, now - 7200, now), "2시간 전");
    assert_eq!(relative_time(Language::Ko, now - 3 * 86_400, now), "3일 전");
    assert_eq!(relative_time(Language::En, now + 7200, now), "in 2 hours");
}

#[test]
fn locale_tags_and_preferences_resolve() {
    assert_eq!(Language::from_tag("ko_KR.UTF-8"), Some(Language::Ko));
    assert_eq!(Language::from_tag("en-US"), Some(Language::En));
    assert_eq!(Language::from_tag("C"), None);
    assert_eq!(resolve(Lang::En), Language::En);
    assert_eq!(resolve(Lang::Ko), Language::Ko);
    set_current(Language::Ko);
    assert_eq!(current(), Language::Ko);
    assert_eq!(tr("time.just_now"), "방금 전");
    set_current(Language::En);
    assert_eq!(tr("time.just_now"), "just now");
    assert_eq!(tr("time.unknown_key"), "time.unknown_key");
}

#[test]
fn plural_messages_well_formed_and_render_both_forms() {
    for message in CATALOG {
        if !message.source.contains("plural") {
            continue;
        }
        assert!(
            message.source.contains("one {") && message.source.contains("other {"),
            "{} English plural needs one and other selectors",
            message.id
        );
        let all = argument_names(message.source).expect("names");
        let make_args = |count: usize| -> Vec<(&str, Arg<'static>)> {
            all.iter()
                .map(|name| (name.as_str(), Arg::Usize(count)))
                .collect()
        };
        let args_one = make_args(1);
        let args_many = make_args(2);
        let one = render(Language::En, message.source, &args_one).expect("renders one");
        let many = render(Language::En, message.source, &args_many).expect("renders many");
        assert!(
            !one.contains('{') && !one.contains('}'),
            "{} one: {one}",
            message.id
        );
        assert!(
            !many.contains('{') && !many.contains('}'),
            "{} many: {many}",
            message.id
        );
        let ko_names = argument_names(message.ko).expect("ko names");
        let ko_args: Vec<(&str, Arg<'static>)> = ko_names
            .iter()
            .map(|name| (name.as_str(), Arg::Usize(2)))
            .collect();
        let ko = render(Language::Ko, message.ko, &ko_args).expect("renders Korean");
        assert!(
            !ko.contains('{') && !ko.contains('}'),
            "{} ko: {ko}",
            message.id
        );
    }
}

/// Scaffold for a third language: adding one is three edits — add the variant to [`Language`]
/// and to [`Language::ALL`], add its column to [`Message`] and [`Message::template`], and fill
/// the column for every entry. This test runs that same completeness/argument check on a local
/// table with a hypothetical third column, so the steps stay proven without shipping a language.
#[test]
fn third_language_scaffold_shows_how_a_language_is_added() {
    #[derive(Clone, Copy)]
    enum ScaffoldLanguage {
        Source,
        Korean,
        Third,
    }
    struct ScaffoldMessage {
        id: &'static str,
        source: &'static str,
        ko: &'static str,
        third: &'static str,
    }
    impl ScaffoldMessage {
        fn template(&self, language: ScaffoldLanguage) -> &'static str {
            match language {
                ScaffoldLanguage::Source => self.source,
                ScaffoldLanguage::Korean => self.ko,
                ScaffoldLanguage::Third => self.third,
            }
        }
    }
    let entries = [
        ScaffoldMessage {
            id: "scaffold.greeting",
            source: "Hello {name}",
            ko: "안녕하세요 {name}",
            third: "Bonjour {name}",
        },
        ScaffoldMessage {
            id: "scaffold.files",
            source: "{n, plural, one {# file} other {# files}}",
            ko: "{n}개 파일",
            third: "{n, plural, one {# fichier} other {# fichiers}}",
        },
    ];
    for message in entries {
        assert!(!message.id.is_empty());
        let source_args = argument_names(message.source).expect("source parses");
        for language in [
            ScaffoldLanguage::Source,
            ScaffoldLanguage::Korean,
            ScaffoldLanguage::Third,
        ] {
            let template = message.template(language);
            assert!(
                !template.trim().is_empty(),
                "{} column is empty",
                message.id
            );
            let names = argument_names(template).expect("column parses");
            let mut a = source_args.clone();
            let mut b = names;
            a.sort();
            b.sort();
            assert_eq!(a, b, "{} argument mismatch", message.id);
            let values: Vec<Arg<'_>> = a.iter().map(|_| Arg::Usize(2)).collect();
            let args: Vec<(&str, Arg<'_>)> = a.iter().map(String::as_str).zip(values).collect();
            assert!(render(Language::En, template, &args).is_ok());
        }
    }
}

#[test]
fn message_time_reads_like_a_chat_timestamp() {
    // 2026-12-20 15:42 UTC.
    let now = 1_797_781_320;
    let at = |secs: i64| message_time(Language::En, now - secs, now);
    assert_eq!(at(10 * 60), "3:32 PM");
    assert_eq!(at(15 * 3_600 + 42 * 60), "12:00 AM");
    assert_eq!(at(24 * 3_600), "Yesterday 3:42 PM");
    assert_eq!(at(3 * 86_400), "Dec 17, 3:42 PM");
    assert_eq!(at(400 * 86_400), "Nov 15, 2025, 3:42 PM");
    assert_eq!(message_time(Language::Ko, now - 3_600, now), "오후 2:42");
    assert_eq!(
        message_time(Language::Ko, now - 24 * 3_600, now),
        "어제 오후 3:42"
    );
}
