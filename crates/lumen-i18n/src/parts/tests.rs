//! Gates for the message parts: uniqueness across files, sort order inside a part,
//! full locale coverage, placeholder parity and no literal escapes.

use std::collections::HashSet;

use super::super::{Arg, argument_names, plural_selectors, render};
use super::{BASE, Language, PARTS, PartMessage};

fn locales() -> impl Iterator<Item = Language> {
    Language::ALL.into_iter()
}

fn all_part_messages() -> impl Iterator<Item = (&'static str, &'static PartMessage)> {
    PARTS
        .iter()
        .flat_map(|(area, part)| part.iter().map(move |entry| (*area, entry)))
}

fn sorted_args(template: &str) -> Vec<String> {
    let mut names = argument_names(template).unwrap_or_default();
    names.sort();
    names.dedup();
    names
}

#[test]
fn part_areas_are_unique_and_each_part_is_sorted() {
    let mut areas = HashSet::new();
    for (area, part) in PARTS {
        assert!(areas.insert(*area), "area {area} is listed twice");
        let mut previous = "";
        for entry in *part {
            assert!(
                entry.id > previous,
                "{area}: part is not sorted by id or repeats an id at {:?} (after {previous:?})",
                entry.id
            );
            previous = entry.id;
        }
    }
    assert_eq!(PARTS.len(), 12, "the area list is fixed");
}

#[test]
fn ids_are_unique_across_the_base_catalog_and_every_part() {
    let mut seen: HashSet<&str> = BASE.iter().map(|message| message.id).collect();
    assert_eq!(seen.len(), BASE.len(), "the base catalog repeats an id");
    for (area, entry) in all_part_messages() {
        assert!(!entry.id.is_empty(), "{area}: an entry has an empty id");
        assert!(
            seen.insert(entry.id),
            "{area}: id {:?} already exists in the base catalog or another part",
            entry.id
        );
    }
}

#[test]
fn part_messages_cover_every_locale_with_matching_placeholders() {
    for (area, entry) in all_part_messages() {
        let source = entry.text(Language::En);
        assert!(
            !source.trim().is_empty(),
            "{area} {}: empty English source",
            entry.id
        );
        assert!(
            argument_names(source).is_ok(),
            "{area} {}: malformed English template",
            entry.id
        );
        let expected = sorted_args(source);
        for language in locales() {
            let template = entry.text(language);
            assert!(
                !template.trim().is_empty(),
                "{area} {}: empty {} text",
                entry.id,
                language.code()
            );
            assert!(
                argument_names(template).is_ok(),
                "{area} {} {}: malformed template {template:?}",
                entry.id,
                language.code()
            );
            assert_eq!(
                sorted_args(template),
                expected,
                "{area} {} {}: placeholder mismatch ({template:?})",
                entry.id,
                language.code()
            );
            let args: Vec<(&str, Arg<'_>)> = expected
                .iter()
                .map(|name| (name.as_str(), Arg::Usize(2)))
                .collect();
            assert!(
                render(language, template, &args).is_ok(),
                "{area} {} {} does not render",
                entry.id,
                language.code()
            );
        }
    }
}

#[test]
fn part_messages_hold_no_literal_escapes() {
    for (area, entry) in all_part_messages() {
        for language in locales() {
            let template = entry.text(language);
            assert!(
                !template.contains("\\u{") && !template.contains("\\\\"),
                "{area} {} {}: literal escape sequence in {template:?}",
                entry.id,
                language.code()
            );
        }
    }
}

#[test]
fn part_plurals_cover_every_cldr_category() {
    for (area, entry) in all_part_messages() {
        for language in locales() {
            if language == Language::En {
                continue;
            }
            let template = entry.text(language);
            let blocks = plural_selectors(template)
                .unwrap_or_else(|err| panic!("{area} {} {}: {err}", entry.id, language.code()));
            for selectors in blocks {
                assert!(selectors.iter().any(|selector| selector == "other"));
                for category in language.plural_rule().categories() {
                    assert!(
                        selectors.iter().any(|selector| selector == category),
                        "{area} {} {}: plural is missing `{category}` ({template:?})",
                        entry.id,
                        language.code()
                    );
                }
            }
        }
    }
}

#[test]
fn part_messages_resolve_through_the_merged_catalog() {
    for (area, entry) in all_part_messages() {
        let message = super::super::lookup(entry.id)
            .unwrap_or_else(|| panic!("{area}: {} is missing from the merged catalog", entry.id));
        assert_eq!(message.source, entry.text(Language::En));
        for language in locales() {
            assert_eq!(
                message.template(language),
                entry.text(language),
                "{area} {} {}",
                entry.id,
                language.code()
            );
        }
    }
    let merged = super::merged();
    let mut previous = "";
    for message in &merged.messages {
        assert!(message.id > previous, "merged catalog is not sorted");
        previous = message.id;
    }
    let part_count: usize = PARTS.iter().map(|(_, part)| part.len()).sum();
    assert_eq!(merged.messages.len(), BASE.len() + part_count);
}

/// The base catalog and the ten overlays are frozen at the size they had when the area parts
/// were introduced. A new message goes into `parts/<area>.rs`; growing the base files again would
/// bring back the merge conflicts the parts exist to avoid.
#[test]
fn the_base_catalog_and_overlays_stay_frozen() {
    const FROZEN: usize = 4830;
    assert_eq!(
        BASE.len(),
        FROZEN,
        "add new messages to i18n/parts/<area>.rs, not to catalog.rs"
    );
    for language in locales().filter(|language| *language != Language::En) {
        assert_eq!(
            language.spec().overlay.len(),
            FROZEN,
            "add new {} texts to the part entry, not to lang_<code>.rs",
            language.code()
        );
    }
}

/// Each `a11y_i18n.plural.<old id>` message replaces a base message that printed `1 files`: the
/// call site only swaps the id, so it must need no argument the old call does not already pass,
/// and every language must render it for each plural class without a stray brace.
#[test]
fn plural_upgrades_keep_the_old_arguments_and_render_every_class() {
    const PREFIX: &str = "a11y_i18n.plural.";
    let mut checked = 0;
    for entry in super::plurals::MESSAGES {
        let Some(old_id) = entry.id.strip_prefix(PREFIX) else {
            continue;
        };
        let old = BASE
            .iter()
            .find(|message| message.id == old_id)
            .unwrap_or_else(|| panic!("{} replaces no base message", entry.id));
        let old_args = sorted_args(old.source);
        for language in locales() {
            let template = entry.text(language);
            let names = sorted_args(template);
            assert!(
                names.iter().all(|name| old_args.contains(name)),
                "{} {}: asks for an argument the old call does not pass ({names:?} vs {old_args:?})",
                entry.id,
                language.code()
            );
            for count in [0_usize, 1, 2, 5, 21] {
                let args: Vec<(&str, Arg<'_>)> = names
                    .iter()
                    .map(|name| (name.as_str(), Arg::Usize(count)))
                    .collect();
                let text = render(language, template, &args)
                    .unwrap_or_else(|err| panic!("{} {}: {err}", entry.id, language.code()));
                assert!(
                    !text.contains(['{', '}']),
                    "{} {} count {count}: {text:?}",
                    entry.id,
                    language.code()
                );
            }
        }
        checked += 1;
    }
    assert!(checked >= 90, "only {checked} plural upgrades");
}
