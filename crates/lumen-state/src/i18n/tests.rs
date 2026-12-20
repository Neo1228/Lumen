use super::*;
use crate::Lang;

#[test]
fn catalog_is_sorted_unique_and_complete() {
    let mut previous = "";
    for message in catalog() {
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
            argument_names(message.source).is_ok(),
            "{} has a malformed English template",
            message.id
        );
        assert_eq!(
            message.template(Language::En),
            message.source,
            "{}: English must always be the source",
            message.id
        );
        let names = argument_names(message.source).unwrap_or_default();
        let values: Vec<Arg<'_>> = names.iter().map(|_| Arg::Usize(2)).collect();
        let args: Vec<(&str, Arg<'_>)> = names.iter().map(String::as_str).zip(values).collect();
        for language in Language::ALL {
            let template = message.template(language);
            assert!(
                render(language, template, &args).is_ok(),
                "{} does not render in {}",
                message.id,
                language.code()
            );
        }
    }
}

#[test]
fn overlays_are_sorted_unknown_free_and_keep_arguments() {
    for language in Language::ALL {
        let mut previous = "";
        for &(id, template) in language.spec().overlay {
            assert!(
                id > previous,
                "{} overlay is not sorted or has a duplicate id: {id}",
                language.code()
            );
            previous = id;
            let message = lookup(id)
                .unwrap_or_else(|| panic!("{} overlay has unknown id {id}", language.code()));
            assert!(
                !template.trim().is_empty(),
                "{} overlay has an empty value for {id}",
                language.code()
            );
            assert!(
                argument_names(template).is_ok(),
                "{} {id}: malformed template {template:?}",
                language.code()
            );
            let mut source_args = argument_names(message.source).unwrap_or_default();
            let mut overlay_args = argument_names(template).unwrap_or_default();
            source_args.sort();
            source_args.dedup();
            overlay_args.sort();
            overlay_args.dedup();
            assert_eq!(
                source_args,
                overlay_args,
                "{} {id}: placeholder mismatch ({template:?})",
                language.code()
            );
            let args: Vec<(&str, Arg<'_>)> = overlay_args
                .iter()
                .map(|name| (name.as_str(), Arg::Usize(2)))
                .collect();
            assert!(
                render(language, template, &args).is_ok(),
                "{} {id} does not render",
                language.code()
            );
        }
    }
}

#[test]
fn overlays_hold_no_literal_unicode_escapes() {
    for language in Language::ALL {
        for &(id, template) in language.spec().overlay {
            assert!(
                !template.contains("\\u{") && !template.contains("\\\\"),
                "{} {id}: literal escape sequence in the overlay text ({template:?})",
                language.code()
            );
        }
    }
}

#[test]
fn overlay_plurals_cover_every_cldr_category() {
    for language in Language::ALL {
        if language == Language::En {
            continue;
        }
        let required = language.plural_rule().categories();
        for &(id, template) in language.spec().overlay {
            let blocks = plural_selectors(template)
                .unwrap_or_else(|err| panic!("{} {id}: {err}", language.code()));
            for selectors in blocks {
                assert!(
                    selectors.iter().any(|selector| selector == "other"),
                    "{} {id}: plural needs other",
                    language.code()
                );
                for category in required {
                    assert!(
                        selectors.iter().any(|selector| selector == category),
                        "{} {id}: plural is missing `{category}` (has {selectors:?}, template {template:?})",
                        language.code()
                    );
                }
                for selector in &selectors {
                    let known = ["zero", "one", "two", "few", "many", "other"];
                    assert!(
                        known.contains(&selector.as_str()),
                        "{} {id}: unknown plural selector {selector:?}",
                        language.code()
                    );
                }
            }
        }
    }
}

#[test]
fn missing_overlay_ids_fall_back_to_english() {
    for language in Language::ALL {
        for message in catalog() {
            let template = message.template(language);
            if language == Language::En || language.translation(message.id).is_none() {
                assert_eq!(
                    template,
                    message.source,
                    "{} {} should fall back to English",
                    language.code(),
                    message.id
                );
            } else {
                assert!(
                    !template.trim().is_empty(),
                    "{} {} has an empty overlay",
                    language.code(),
                    message.id
                );
            }
        }
        if language != Language::En {
            assert_eq!(
                template_for(language, "no.such.message.id", "fallback text"),
                "fallback text",
                "{} unknown ids fall back to the source",
                language.code()
            );
        }
    }
}

#[test]
fn locale_coverage_report_and_shipped_gate() {
    let report = coverage();
    assert_eq!(report.len(), Language::ALL.len());
    let mut text = String::from("locale coverage:\n");
    for entry in &report {
        text.push_str(&format!(
            "  {:<8} {:>5}/{:<5} {:>3}%{}\n",
            entry.code,
            entry.translated,
            entry.total,
            entry.percent,
            if entry.shipped { "  shipped" } else { "" }
        ));
    }
    println!("{text}");
    for entry in &report {
        assert!(entry.translated <= entry.total);
        assert_eq!(entry.total, catalog().len());
        if entry.shipped {
            assert!(
                entry.percent >= SHIPPED_MIN_PERCENT,
                "shipped locale {} is below {SHIPPED_MIN_PERCENT}% coverage ({text})",
                entry.code
            );
        }
    }
    let en = report.iter().find(|entry| entry.code == "en");
    assert!(en.is_some_and(|entry| entry.percent == 100 && entry.shipped));
    let ko = report.iter().find(|entry| entry.code == "ko");
    assert!(ko.is_some_and(|entry| entry.percent == 100 && entry.shipped));
    for entry in &report {
        assert_eq!(
            entry.translated, entry.total,
            "locale {} must cover every catalog id ({text})",
            entry.code
        );
    }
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
fn cldr_plural_rules_render_the_right_form() {
    let russian = "{n, plural, one {# файл} few {# файла} many {# файлов} other {# файла}}";
    let ru = |n: usize| {
        render(Language::Ru, russian, &[("n", Arg::Usize(n))]).expect("render Russian plural")
    };
    assert_eq!(ru(1), "1 файл");
    assert_eq!(ru(21), "21 файл");
    assert_eq!(ru(2), "2 файла");
    assert_eq!(ru(5), "5 файлов");
    assert_eq!(ru(11), "11 файлов");

    let french = "{n, plural, one {# fichier} other {# fichiers}}";
    assert_eq!(
        render(Language::Fr, french, &[("n", Arg::Usize(0))]).expect("render French"),
        "0 fichier"
    );
    assert_eq!(
        render(Language::Fr, french, &[("n", Arg::Usize(1))]).expect("render French"),
        "1 fichier"
    );
    assert_eq!(
        render(Language::Fr, french, &[("n", Arg::Usize(2))]).expect("render French"),
        "2 fichiers"
    );

    let japanese = "{n, plural, other {#件}}";
    assert_eq!(
        render(Language::Ja, japanese, &[("n", Arg::Usize(1))]).expect("render Japanese"),
        "1件"
    );
    assert_eq!(
        render(
            Language::ZhHant,
            "{n, plural, other {#個}}",
            &[("n", Arg::Usize(3))]
        )
        .expect("render Traditional Chinese"),
        "3個"
    );

    let german = "{n, plural, one {# Datei} other {# Dateien}}";
    assert_eq!(
        render(Language::De, german, &[("n", Arg::Usize(1))]).expect("render German"),
        "1 Datei"
    );
    assert_eq!(
        render(Language::De, german, &[("n", Arg::Usize(2))]).expect("render German"),
        "2 Dateien"
    );
}

#[test]
fn plural_selectors_lists_every_block() {
    let blocks =
        plural_selectors("{a} {n, plural, one {# file} other {# files}} {b}").expect("selectors");
    assert_eq!(blocks.len(), 1);
    assert_eq!(
        blocks.first().cloned(),
        Some(vec!["one".to_owned(), "other".to_owned()])
    );
    assert!(plural_selectors("{n, plural, one {# file}}").is_err());
    assert!(plural_selectors("text").is_ok_and(|blocks| blocks.is_empty()));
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
    for &(id, template) in Language::Ko.spec().overlay {
        for legacy in ["을(를)", "이(가)", "은(는)", "과(와)", "와(과)", "(으)로"] {
            assert!(
                !template.contains(legacy),
                "{id} still uses {legacy}: {template}"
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
    assert_eq!(format_number(Language::De, 1_234_567), "1.234.567");
    assert_eq!(
        format_number(Language::Fr, 1_234_567),
        "1\u{202f}234\u{202f}567"
    );
    assert_eq!(
        format_number(Language::Ru, 1_234_567),
        "1\u{a0}234\u{a0}567"
    );
    assert_eq!(format_number(Language::Ja, 1_234_567), "1,234,567");
    assert_eq!(format_number(Language::En, 0), "0");
    assert_eq!(format_float(Language::En, 1234.5, 2), "1,234.50");
    assert_eq!(format_float(Language::Ko, -12.345, 1), "-12.3");
    assert_eq!(format_float(Language::De, 1234.5, 2), "1.234,50");
    assert_eq!(format_float(Language::Es, 1234.5, 2), "1.234,50");
    assert_eq!(format_float(Language::Fr, 1234.5, 2), "1\u{202f}234,50");
    assert_eq!(format_float(Language::Pt, 1234.5, 2), "1.234,50");
    assert_eq!(format_float(Language::Tr, 1234.5, 2), "1.234,50");
}

#[test]
fn dates_and_times_are_localized() {
    // 2026-12-19 14:05:00 UTC
    let stamp = 1_797_689_100;
    assert_eq!(format_date(Language::En, stamp), "Dec 19, 2026");
    assert_eq!(format_date(Language::Ko, stamp), "2026년 12월 19일");
    assert_eq!(format_date(Language::De, stamp), "19. Dez. 2026");
    assert_eq!(format_date(Language::Es, stamp), "19 dic 2026");
    assert_eq!(format_date(Language::Fr, stamp), "19 déc. 2026");
    assert_eq!(format_date(Language::Pt, stamp), "19 de dez. de 2026");
    assert_eq!(format_date(Language::Ru, stamp), "19 дек. 2026");
    assert_eq!(format_date(Language::Tr, stamp), "19 Ara 2026");
    assert_eq!(format_date(Language::Ja, stamp), "2026年12月19日");
    assert_eq!(format_date(Language::Zh, stamp), "2026年12月19日");
    assert_eq!(format_date(Language::ZhHant, stamp), "2026年12月19日");
    assert_eq!(format_datetime(Language::En, stamp), "Dec 19, 2026 · 14:05");
    assert_eq!(
        format_datetime(Language::Ko, stamp),
        "2026년 12월 19일 14:05"
    );
    assert_eq!(
        format_datetime(Language::De, stamp),
        "19. Dez. 2026 · 14:05"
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
    // Missing overlays fall back to the English source, never a placeholder id.
    let missing = relative_time(Language::Tr, now - 10, now);
    assert!(
        !missing.is_empty() && !missing.starts_with("time."),
        "{missing}"
    );
}

#[test]
fn locale_tags_and_preferences_resolve() {
    assert_eq!(Language::from_tag("ko_KR.UTF-8"), Some(Language::Ko));
    assert_eq!(Language::from_tag("en-US"), Some(Language::En));
    assert_eq!(Language::from_tag("C"), None);
    assert_eq!(Language::from_tag("POSIX"), None);
    assert_eq!(Language::from_tag("zh"), Some(Language::Zh));
    assert_eq!(Language::from_tag("zh-CN"), Some(Language::Zh));
    assert_eq!(Language::from_tag("zh-Hans-SG"), Some(Language::Zh));
    assert_eq!(Language::from_tag("zh-TW"), Some(Language::ZhHant));
    assert_eq!(Language::from_tag("zh_HK.UTF-8"), Some(Language::ZhHant));
    assert_eq!(Language::from_tag("zh-MO"), Some(Language::ZhHant));
    assert_eq!(Language::from_tag("zh-Hant"), Some(Language::ZhHant));
    assert_eq!(Language::from_tag("zh_TW@hant"), Some(Language::ZhHant));
    assert_eq!(Language::from_tag("pt-BR"), Some(Language::Pt));
    assert_eq!(Language::from_tag("de_AT.UTF-8"), Some(Language::De));
    assert_eq!(Language::from_tag("ja_JP"), Some(Language::Ja));
    assert_eq!(Language::from_tag("fr-CA"), Some(Language::Fr));
    assert_eq!(Language::from_tag("es-MX"), Some(Language::Es));
    assert_eq!(Language::from_tag("ru_RU"), Some(Language::Ru));
    assert_eq!(Language::from_tag("tr_TR"), Some(Language::Tr));
    assert_eq!(normalize_tag("en_US.UTF-8"), Some("en-US".to_owned()));
    assert_eq!(normalize_tag("zh_hant_tw"), Some("zh-Hant-TW".to_owned()));
    assert_eq!(normalize_tag("zz_YY"), Some("zz-YY".to_owned()));
    assert_eq!(resolve(Lang::En), Language::En);
    assert_eq!(resolve(Lang::Ko), Language::Ko);
    for language in Language::ALL {
        assert_eq!(resolve(language.preference()), language);
        assert_eq!(Language::from_tag(language.code()), Some(language));
    }
    assert_eq!(Lang::ALL.len(), 12);
    set_current(Language::Ko);
    assert_eq!(current(), Language::Ko);
    assert_eq!(tr("time.just_now"), "방금 전");
    set_current(Language::En);
    assert_eq!(tr("time.just_now"), "just now");
    assert_eq!(tr("time.unknown_key"), "time.unknown_key");
}

#[test]
fn language_preference_serialises_lowercase_tags() {
    for lang in Lang::ALL {
        let encoded = serde_json::to_string(&lang).expect("serialise Lang");
        let decoded: Lang = serde_json::from_str(&encoded).expect("deserialise Lang");
        assert_eq!(decoded, lang, "round trip {encoded}");
    }
    assert_eq!(
        serde_json::to_string(&Lang::ZhHant).expect("serialise zh-hant"),
        "\"zh-hant\""
    );
    assert_eq!(
        serde_json::from_str::<Lang>("\"zh-hant\"").ok(),
        Some(Lang::ZhHant)
    );
}

#[test]
fn language_table_is_complete_and_ltr_for_every_shipped_locale() {
    let mut codes = Vec::new();
    let mut names = Vec::new();
    for language in Language::ALL {
        assert!(
            !codes.contains(&language.code()),
            "duplicate code {}",
            language.code()
        );
        assert!(
            !names.contains(&language.native_name()),
            "duplicate native name {}",
            language.native_name()
        );
        codes.push(language.code());
        names.push(language.native_name());
        assert!(!language.native_name().trim().is_empty());
        assert_eq!(language.direction(), Direction::Ltr);
        assert!(!language.is_rtl());
        assert_eq!(language.spec().months.len(), 12);
        assert!(!language.spec().date_pattern.is_empty());
        assert!(!language.spec().month_day_pattern.is_empty());
    }
    assert_eq!(codes.len(), 11);
    assert_eq!(
        codes,
        [
            "en", "ko", "zh", "zh-Hant", "ja", "es", "fr", "pt", "ru", "tr", "de"
        ]
    );
    assert!(Direction::Rtl.is_rtl());
    assert!(Direction::Rtl.starts_at_end());
    assert!(!Direction::Ltr.starts_at_end());
}

#[test]
fn plural_messages_well_formed_and_render_every_category() {
    for message in catalog() {
        if !message.source.contains("plural") {
            continue;
        }
        assert!(
            message.source.contains("one {") && message.source.contains("other {"),
            "{} English plural needs one and other selectors",
            message.id
        );
        for language in Language::ALL {
            let template = message.template(language);
            let names = argument_names(template).unwrap_or_default();
            let counts: &[usize] = match language.plural_rule() {
                PluralRule::Russian => &[1, 2, 5, 21, 12],
                PluralRule::French => &[0, 1, 2],
                PluralRule::OneOther => &[1, 2],
                PluralRule::OtherOnly => &[1, 2],
            };
            for &count in counts {
                let args: Vec<(&str, Arg<'static>)> = names
                    .iter()
                    .map(|name| (name.as_str(), Arg::Usize(count)))
                    .collect();
                let rendered = render(language, template, &args)
                    .unwrap_or_else(|err| panic!("{} {language:?}: {err}", message.id));
                assert!(
                    !rendered.contains('{') && !rendered.contains('}'),
                    "{} {} ({template:?}): {rendered}",
                    message.id,
                    language.code()
                );
            }
            if language.translation(message.id).is_some() {
                for selectors in plural_selectors(template).unwrap_or_default() {
                    for category in language.plural_rule().categories() {
                        assert!(
                            selectors.iter().any(|s| s == category),
                            "{} {}: plural missing {category}",
                            message.id,
                            language.code()
                        );
                    }
                }
            }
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
    // 24-hour locales format the same instant without AM/PM.
    assert_eq!(message_time(Language::De, now - 10 * 60, now), "15:32");
    assert_eq!(
        message_time(Language::Ja, now - 24 * 3_600, now),
        "昨日 15:42"
    );
    assert_eq!(
        message_time(Language::De, now - 3 * 86_400, now),
        "17. Dez., 15:42"
    );
}
