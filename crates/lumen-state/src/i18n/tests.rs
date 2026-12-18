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
