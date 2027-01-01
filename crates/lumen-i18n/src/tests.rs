use super::*;

/// The template of `id` in `language`, rendered without arguments.
fn text(language: Language, id: &str) -> String {
    let message = lookup(id).unwrap_or_else(|| panic!("unknown message id {id}"));
    render(language, message.template(language), &[]).unwrap_or_else(|err| panic!("{id}: {err}"))
}

#[test]
fn a_source_is_answered_with_the_first_id_that_carries_it() {
    for message in catalog() {
        let first = catalog().iter().find(|m| m.source == message.source);
        assert_eq!(id_for_source(message.source), first.map(|m| m.id));
    }
    assert_eq!(id_for_source("no message has this source"), None);
}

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
fn published_coverage_table_is_current() {
    // Percentages only: raw counts would make every new message a doc edit.
    let mut table = String::from("| Language | Tag | Coverage |\n| --- | --- | --- |\n");
    for entry in coverage() {
        table.push_str(&format!(
            "| {} | `{}` | {}% |\n",
            entry.native_name, entry.code, entry.percent
        ));
    }
    let published: String = include_str!("../../../docs/development/i18n-coverage.md")
        .lines()
        .filter(|line| line.starts_with('|'))
        .map(|line| format!("{line}\n"))
        .collect();
    assert_eq!(
        published, table,
        "docs/development/i18n-coverage.md is stale; replace its table with:\n\n{table}"
    );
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
    assert_eq!(
        format_datetime_at(Language::En, stamp, 0),
        "Dec 19, 2026 · 2:05 PM"
    );
    assert_eq!(
        format_datetime_at(Language::Ko, stamp, 0),
        "2026년 12월 19일 오후 2:05"
    );
    assert_eq!(
        format_datetime_at(Language::De, stamp, 0),
        "19. Dez. 2026 · 14:05"
    );
    assert_eq!(format_time(stamp), "14:05");
    assert_eq!(format_date(Language::En, 0), "Jan 1, 1970");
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

/// A permission mode is one name, wherever it is shown.
#[test]
fn permission_modes_read_the_same_in_the_composer_the_picker_and_settings() {
    let names = [
        ("picker.mode.plan", "settings.plan"),
        ("picker.mode.plan", "chat.composer.plan"),
        ("picker.mode.build", "settings.build"),
        ("picker.mode.full", "settings.full"),
        ("permission.value.full", "picker.mode.full"),
        ("permission.value.full", "settings.full"),
    ];
    for language in Language::ALL {
        for (mode, other) in names {
            assert_eq!(
                text(language, other),
                text(language, mode),
                "{}",
                language.code()
            );
        }
    }
}

/// The sentence of each permission stands alone in Settings and in `/permission`: in every
/// language it names what runs unasked, what still asks, and how far Full access reaches.
#[test]
fn the_wide_permissions_say_that_things_run_without_asking() {
    let words = |code: &str| match code {
        "en" => ("without asking", "still ask", "outside the project"),
        "ko" => ("묻지 않고", "계속 묻", "프로젝트 밖"),
        "zh" => ("无需询问", "仍会询问", "项目之外"),
        "zh-Hant" => ("免詢問", "仍會詢問", "專案以外"),
        "ja" => ("確認せずに", "確認し", "プロジェクトの外"),
        "es" => ("sin preguntar", "siguen preguntando", "fuera del proyecto"),
        "fr" => ("sans demander", "demandent encore", "hors du projet"),
        "pt" => ("sem perguntar", "ainda perguntam", "fora do projeto"),
        "ru" => ("без вопросов", "по-прежнему спрашивает", "вне проекта"),
        "tr" => ("sormadan", "yine sorul", "proje dışında"),
        "de" => (
            "ohne Rückfrage",
            "fragen weiterhin",
            "außerhalb des Projekts",
        ),
        other => panic!("say what the sentences of {other} have to name"),
    };
    for language in Language::ALL {
        let (unasked, asks, outside) = words(language.code());
        let auto = text(language, "permission.value.auto_desc");
        let full = text(language, "permission.value.full_desc");
        for said in [&auto, &full] {
            assert!(
                said.contains(unasked) && said.contains(asks),
                "{}: {said}",
                language.code()
            );
        }
        assert!(full.contains(outside), "{}: {full}", language.code());
        assert!(!auto.contains(outside), "{}: {auto}", language.code());
        // Plan names the agents it does not hold.
        let plan = text(language, "permission.value.plan_desc");
        assert!(plan.contains("ACP"), "{}: {plan}", language.code());
    }
}

#[test]
fn locale_tags_resolve() {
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
    for language in Language::ALL {
        assert_eq!(Language::from_tag(language.code()), Some(language));
    }
}

/// One Korean word per thing: a pane is 패널 and 창 is a window (or an input box).
#[test]
fn korean_calls_a_pane_a_panel_and_a_window_a_window() {
    let words = |text: &str| -> Vec<String> {
        text.split(|c: char| !c.is_alphabetic())
            .map(str::to_ascii_lowercase)
            .collect()
    };
    for message in catalog() {
        let source = words(message.source);
        if !source.iter().any(|word| word == "pane" || word == "panes")
            || source
                .iter()
                .any(|word| word == "window" || word == "windows")
        {
            continue;
        }
        let korean = message
            .template(Language::Ko)
            .replace("입력창", "")
            .replace("주소창", "");
        assert!(
            !korean.contains('창'),
            "{}: {:?} calls a pane 창: {korean}",
            message.id,
            message.source
        );
    }
}
