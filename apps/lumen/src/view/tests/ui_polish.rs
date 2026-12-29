//! Contrast and geometry rules of the UI/UX polish fixes: one test per rule, so a regression names
//! the rule it breaks.

use super::*;
use crate::state::Lang;
use crate::theme_tokens::{contrast_ratio, set_dark, tokens};
use crate::view::theme::sidebar_surface;
use lumen_framework::Color;
use lumen_provider::HarnessMode;

fn scene(name: &str, size: (f32, f32)) -> (TempDir, Runtime<State>) {
    let dir = temp_dir(name);
    let state = State::desktop_in(dir.join("data"), Some(dir.to_path_buf()), true);
    // The window size is part of the state, so the scene is rendered as `--snap` renders it.
    let runtime = lumen_framework::render_scene(&crate::app_spec(), state, Some(name), size, 1.0)
        .unwrap_or_else(|err| panic!("scene {name}: {err}"));
    (dir, runtime)
}

const WINDOW: (f32, f32) = (1920.0, 1080.0);

/// `top` at its own alpha over the opaque `base`.
fn composite(top: Color, base: Color) -> Color {
    let a = f32::from(top.a) / 255.0;
    let mix = |t: u8, b: u8| (f32::from(t) * a + f32::from(b) * (1.0 - a)).round() as u8;
    Color::rgb(mix(top.r, base.r), mix(top.g, base.g), mix(top.b, base.b))
}

fn overlaps(a: (f32, f32, f32, f32), b: (f32, f32, f32, f32)) -> bool {
    a.0 < b.0 + b.2 && b.0 < a.0 + a.2 && a.1 < b.1 + b.3 && b.1 < a.1 + a.3
}

#[test]
fn the_control_that_stops_a_run_is_labelled_and_apart_from_the_answers() {
    for name in ["approval", "approval-diff", "agent-question"] {
        let (_dir, runtime) = scene(name, WINDOW);
        let text = runtime.tree_text();
        let stop = tree_rect(text, "key=approval.cancel ");
        assert!(stop.2 >= 24.0 && stop.3 >= 24.0, "{name}: target {stop:?}");
        assert!(text.contains("\"Stop run\""), "{name}: no label");
        for line in text.lines().filter(|line| {
            line.contains("key=approval.approve.") || line.contains("key=approval.deny.")
        }) {
            let answer = tree_rect(line, "key=");
            assert!(!overlaps(stop, answer), "{name}: {stop:?} over {answer:?}");
        }
    }
}

#[test]
fn accept_edits_has_a_glyph_of_its_own() {
    let glyph = crate::view::composer_chrome::mode_glyph;
    let check = crate::icons::svg(crate::icons::AppIcon::Check);
    let modes = [
        HarnessMode::Plan,
        HarnessMode::Build,
        HarnessMode::AcceptEdits,
        HarnessMode::Full,
    ];
    for (index, &mode) in modes.iter().enumerate() {
        assert_ne!(glyph(mode), check, "a check mark means selected");
        for &other in &modes[index + 1..] {
            assert_ne!(glyph(mode), glyph(other));
        }
    }
}

#[test]
fn session_ages_are_in_the_interface_language() {
    let (_dir, mut runtime) = scene("approval", WINDOW);
    runtime.state_mut().set_language(Lang::Ko);
    runtime.frame(0.0);
    let text = runtime.tree_text();
    assert!(text.contains("\"방금\""), "{text}");
    assert!(!text.contains("\"now\""), "{text}");
}

#[test]
fn find_marks_leave_the_text_readable_in_both_themes() {
    for dark in [true, false] {
        set_dark(dark);
        for active in [true, false] {
            let fill = crate::view::chat::select::find_fill(active);
            assert!(fill.a <= 0x40, "the highlighter paints over the glyphs");
            // The highlighter covers the glyphs and their background alike.
            let ink = composite(fill, tokens().foreground);
            let paper = composite(fill, tokens().background);
            let ratio = contrast_ratio(ink, paper);
            assert!(ratio >= 4.5, "dark={dark} active={active}: {ratio}");
        }
    }
    set_dark(true);
}

#[test]
fn an_unchecked_box_and_the_sidebar_labels_meet_their_contrast() {
    for dark in [true, false] {
        set_dark(dark);
        let t = tokens();
        let edge = composite(
            crate::view::theme::wash(t.muted_foreground, 194),
            t.background,
        );
        let ratio = contrast_ratio(edge, t.background);
        assert!(ratio >= 3.0, "checkbox edge, dark={dark}: {ratio}");
        let label = contrast_ratio(t.muted_foreground, sidebar_surface());
        assert!(label >= 4.5, "sidebar label, dark={dark}: {label}");
    }
    set_dark(true);
}

#[test]
fn every_page_starts_its_first_control_the_same_distance_under_the_header() {
    let mut tops = Vec::new();
    for (name, first) in [
        ("automations", "key=automations.tab.automations "),
        ("skills", "key=skills.tab.all "),
        ("stats", "key=stats.range.7d "),
        ("evidence", "key=evidence.save_skill "),
        ("dashboard", "key=dashboard.search "),
        ("history", "key=history.mode.chats "),
        ("artifacts", "key=artifacts.field.search "),
    ] {
        let (_dir, runtime) = scene(name, WINDOW);
        let text = runtime.tree_text();
        let body = tree_rect(text, "key=page.body ");
        let control = tree_rect(text, first);
        tops.push((name, control.1 - body.1));
    }
    for (name, top) in &tops {
        assert!((top - 16.0).abs() <= 1.0, "{name}: {tops:?}");
    }
}

#[test]
fn every_page_can_be_closed() {
    for name in ["skills", "history"] {
        let (_dir, runtime) = scene(name, WINDOW);
        let text = runtime.tree_text();
        assert!(text.contains("key=page.close."), "{name}");
    }
}

#[test]
fn destructive_row_actions_stand_apart_from_the_others() {
    for (name, prefix) in [("history", "history.more."), ("skills", "skills.more.")] {
        let (_dir, runtime) = scene(name, WINDOW);
        let keys: Vec<&str> = runtime
            .tree_text()
            .split_whitespace()
            .filter_map(|token| token.strip_prefix("key="))
            .filter(|key| key.starts_with(prefix))
            .collect();
        let menus: Vec<_> = keys
            .iter()
            .map(|key| runtime.state().context_menu_entries(key))
            .filter(|rows| rows.iter().any(|row| row.destructive))
            .collect();
        assert!(!menus.is_empty(), "{name}: no row can be removed");
        for rows in menus {
            let last = rows.last().expect("rows");
            assert!(
                last.destructive && last.separator_before,
                "{name}: {rows:?}"
            );
            assert_eq!(
                rows.iter().filter(|row| row.destructive).count(),
                1,
                "{name}"
            );
        }
    }
}

#[test]
fn dialogs_share_padding_and_put_the_confirming_button_last() {
    for (name, cancel, confirm) in [
        (
            "confirm-delete",
            "key=confirm.cancel ",
            "key=confirm.accept ",
        ),
        (
            "confirm-rename",
            "key=confirm.cancel ",
            "key=confirm.accept ",
        ),
    ] {
        let (_dir, runtime) = scene(name, WINDOW);
        let text = runtime.tree_text();
        let panel = tree_rect(text, "key=confirm.dialog ");
        let cancel = tree_rect(text, cancel);
        let confirm = tree_rect(text, confirm);
        assert_eq!(cancel.3, 32.0, "{name}");
        assert_eq!(confirm.3, 32.0, "{name}");
        assert!(
            cancel.0 + cancel.2 <= confirm.0,
            "{name}: Cancel comes first"
        );
        let inset = panel.0 + panel.2 - (confirm.0 + confirm.2);
        // 24px of padding inside the panel's 1px border.
        assert!(
            (24.0..=26.0).contains(&inset),
            "{name}: right inset {inset}"
        );
    }
}

#[test]
fn settings_navigation_fades_where_more_rows_wait_below() {
    let (_dir, runtime) = scene("settings", (1280.0, 720.0));
    let text = runtime.tree_text();
    // Six 4px bands at the foot of the list.
    let bands = text
        .lines()
        .filter(|line| line.trim_end().ends_with("x4]"))
        .count();
    assert!(bands >= 6, "{bands} fade bands");
}

#[test]
fn the_context_table_reads_in_two_columns_without_navigation_hints() {
    let (_dir, runtime) = scene("context-panel", WINDOW);
    let text = runtime.tree_text();
    assert!(text.contains("Esc close"), "{text}");
    assert!(!text.contains("↑↓ select"), "{text}");
}

#[test]
fn a_picker_in_the_smallest_window_stays_above_the_composer() {
    let (_dir, runtime) = scene("context-panel", (600.0, 400.0));
    let text = runtime.tree_text();
    let panel = tree_rect(text, "key=picker.panel ");
    let composer = tree_rect(text, "key=composer ");
    assert!(
        panel.1 + panel.3 <= composer.1,
        "picker {panel:?} covers the composer {composer:?}"
    );
}

#[test]
fn every_control_of_a_filter_row_is_the_same_height() {
    for (name, keys) in [
        (
            "history",
            [
                "key=history.filter.workspace ",
                "key=history.filter.errors ",
            ],
        ),
        ("skills", ["key=skills.filter ", "key=skills.filter "]),
    ] {
        let (_dir, runtime) = scene(name, WINDOW);
        for key in keys {
            let rect = tree_rect(runtime.tree_text(), key);
            assert_eq!(rect.3, 26.0, "{name} {key}: {rect:?}");
        }
    }
}

#[test]
fn a_wait_is_shown_in_its_largest_unit() {
    let (_dir, runtime) = scene("dashboard", WINDOW);
    let text = runtime.tree_text();
    assert!(!text.contains("m 0s"), "{text}");
}

#[test]
fn a_dialog_names_its_tool_in_words() {
    let (_dir, runtime) = scene("approval", WINDOW);
    let text = runtime.tree_text();
    assert!(text.contains("Runs a command"), "{text}");
    assert!(
        !text.contains("run_command") && !text.contains("Run command?"),
        "{text}"
    );
}

#[test]
fn sidebar_trailing_text_ends_on_one_edge() {
    let (_dir, runtime) = scene("home", WINDOW);
    let text = runtime.tree_text();
    let right = |needle: &str| {
        let (x, _, w, _) = tree_rect(text, needle);
        x + w
    };
    let edges = [
        right("Text \"Hide\""),
        // Section counts stay flush with the row edge (`section_count_is_flush_right`).
        right("Text \"Add project\""),
        right("Text \"now\""),
    ];
    for edge in edges {
        assert!((edge - edges[2]).abs() <= 1.0, "{edges:?}");
    }
}

#[test]
fn dialog_answers_stay_reachable_at_the_smallest_window() {
    for (name, keys) in [
        (
            "crash-dialog",
            &["crash.delete", "crash.dismiss", "crash.issue"][..],
        ),
        ("confirm-delete", &["confirm.cancel", "confirm.accept"][..]),
        ("export-dialog", &["export.cancel", "export.accept"][..]),
        ("notification-setup", &["notify.close", "notify.test"][..]),
    ] {
        let (_dir, runtime) = scene(name, (600.0, 400.0));
        let text = runtime.tree_text();
        for key in keys {
            let (x, y, w, h) = tree_rect(text, &format!("key={key} "));
            assert!(
                x >= 0.0 && y >= 0.0 && x + w <= 600.0 && y + h <= 400.0,
                "{name} {key}: {x},{y} {w}x{h}"
            );
        }
    }
}

#[test]
fn new_labels_are_whole_in_german_korean_and_russian() {
    for lang in [Lang::De, Lang::Ko, Lang::Ru] {
        for size in [WINDOW, (600.0, 400.0)] {
            for (name, id) in [
                ("approval", "ui_polish.stop_run"),
                ("approval", "ui_polish.outcome.command"),
                ("terminal-empty", "ui_polish.start_terminal"),
                ("crash-dialog", "ui_polish.data_folder"),
            ] {
                let (_dir, mut runtime) = scene(name, size);
                runtime.state_mut().set_language(lang);
                runtime.frame(0.0);
                let shown = crate::view::i18n::tr(id);
                let text = runtime.tree_text();
                assert!(
                    text.contains(&shown),
                    "{lang:?} {size:?}: {id} is cut: {shown}"
                );
            }
        }
    }
    // The interface language is process-wide for `tr`: leave it as other tests expect.
    let (_dir, mut runtime) = scene("home", WINDOW);
    runtime.state_mut().set_language(Lang::En);
}

#[test]
fn artifact_rows_name_tools_in_words() {
    let (_dir, runtime) = scene("artifacts", WINDOW);
    let text = runtime.tree_text();
    for id in ["\"write_file\"", "\"replace_in_file\""] {
        assert!(!text.contains(id), "{id} reached the screen");
    }
}

#[test]
fn an_approval_card_says_what_happens_and_offers_ways_to_steer() {
    // Wide enough for the badge, and narrow enough that it moves into the context line.
    for size in [WINDOW, (700.0, 640.0)] {
        let (_dir, runtime) = scene("approval-delete", size);
        let text = runtime.tree_text();
        assert!(
            text.contains("Runs a command that deletes files"),
            "{size:?}: {text}"
        );
        assert!(text.contains("Can't be undone"), "{size:?}");
        assert!(text.contains("Skip this step"), "{size:?}");
        assert!(text.contains("\"Deny: skip this step\""), "{size:?}");
        let card = text
            .lines()
            .find(|line| line.contains("key=approval.card."))
            .expect("card");
        let key = runtime.state().shortcut_label("approval.deny");
        assert!(card.contains(&format!("Deny: {key}")), "{size:?}: {card}");
        for key in [
            "approval.deny.",
            "approval.other.",
            "approval.approve.",
            "approval.cancel ",
        ] {
            assert!(text.contains(&format!("key={key}")), "{size:?}: {key}");
        }
    }
    let (_dir, runtime) = scene("approval-diff", WINDOW);
    let text = runtime.tree_text();
    assert!(
        text.contains("Edits 2 files in crates/provider/src/native/"),
        "{text}"
    );
    assert!(text.contains("Can be undone"));
    assert!(text.contains("Asks because you chose to approve changes first."));
}

#[test]
fn a_quiet_turn_offers_steer_and_stop() {
    let (_dir, runtime) = scene("turn-stalled", WINDOW);
    let text = runtime.tree_text();
    assert!(text.contains("Stalled? No activity for 1m 40s"), "{text}");
    assert_eq!(
        text.lines()
            .find(|line| line.contains("key=chat.turn.activity "))
            .map(|line| line.contains("label=\"Stalled? No recent activity\"")),
        Some(true)
    );
    for key in ["chat.turn.steer", "chat.turn.stop"] {
        assert!(text.contains(&format!("key={key} ")), "{key}");
    }
}

#[test]
fn a_failed_reply_keeps_the_provider_text_behind_details() {
    let (_dir, mut runtime) = scene("chat-signed-out", WINDOW);
    let text = runtime.tree_text().to_owned();
    assert!(text.contains("OpenGateway could not sign in."), "{text}");
    assert!(!text.contains("authentication_error"), "{text}");
    assert!(text.contains("key=msg.retry "), "{text}");
    let details = text
        .split_whitespace()
        .find_map(|word| word.strip_prefix("key=msg.error.details."))
        .map(|rest| format!("msg.error.details.{rest}"))
        .expect("details toggle");
    click(&mut runtime, &details);
    assert!(runtime.tree_text().contains("authentication_error"));
}

#[test]
fn the_turn_card_undoes_the_turn_after_listing_its_files() {
    let (_dir, runtime) = scene("chat-undo", WINDOW);
    let text = runtime.tree_text();
    for words in [
        "Undo changes",
        "Confirm undo",
        "Brings back src/backoff.rs",
        "Undo this turn's changes?",
    ] {
        assert!(text.contains(words), "{words}: {text}");
    }
}

#[test]
fn the_first_chat_offers_starting_tasks_until_one_is_sent() {
    let (_dir, mut runtime) = scene("chat-starters", WINDOW);
    let text = runtime.tree_text();
    for key in [
        "chat.starter.explain",
        "chat.starter.fix",
        "chat.starter.feature",
    ] {
        assert!(text.contains(&format!("key={key} ")), "{key}: {text}");
    }
    click(&mut runtime, "chat.starter.explain");
    // Sent, or left ready to send where no provider can take it: never lost.
    let text = runtime.tree_text();
    assert!(
        text.contains("Explain this project in plain words"),
        "{text}"
    );
}

#[test]
fn actions_approved_without_asking_are_listed_with_their_reason() {
    let (_dir, runtime) = scene("chat-auto-approved", WINDOW);
    let text = runtime.tree_text();
    assert!(text.contains("2 actions approved automatically"), "{text}");
    assert!(
        text.contains("Saved rule · run_command cargo test"),
        "{text}"
    );
    assert!(text.contains("Accept edits · replace_in_file"), "{text}");
}
