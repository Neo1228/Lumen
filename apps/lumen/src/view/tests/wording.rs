//! Wording rules: what each surface says, in the interface language.

use super::rule_support::{SIZE, WINDOW, fresh_state, render, render_in, scene_sized, tree};
use super::*;
use crate::state::Lang;
use lumen_i18n::Language;

#[test]
fn session_ages_are_in_the_interface_language() {
    let (_dir, mut runtime) = scene_sized("approval", WINDOW);
    runtime.state_mut().set_language(Lang::Ko);
    runtime.frame(0.0);
    let text = runtime.tree_text();
    assert!(text.contains("\"방금\""), "{text}");
    assert!(!text.contains("\"now\""), "{text}");
}

#[test]
fn a_wait_is_shown_in_its_largest_unit() {
    let (_dir, runtime) = scene_sized("dashboard", WINDOW);
    let text = runtime.tree_text();
    assert!(!text.contains("m 0s"), "{text}");
}

#[test]
fn a_dialog_names_its_tool_in_words() {
    let (_dir, runtime) = scene_sized("approval", WINDOW);
    let text = runtime.tree_text();
    assert!(text.contains("Runs a command"), "{text}");
    assert!(
        !text.contains("run_command") && !text.contains("Run command?"),
        "{text}"
    );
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
                let (_dir, mut runtime) = scene_sized(name, size);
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
    let (_dir, mut runtime) = scene_sized("home", WINDOW);
    runtime.state_mut().set_language(Lang::En);
}

#[test]
fn artifact_rows_name_tools_in_words() {
    let (_dir, runtime) = scene_sized("artifacts", WINDOW);
    let text = runtime.tree_text();
    for id in ["\"write_file\"", "\"replace_in_file\""] {
        assert!(!text.contains(id), "{id} reached the screen");
    }
}

#[test]
fn an_approval_card_says_what_happens_and_has_one_answer_each_way() {
    // Wide enough for the badge, and narrow enough that it moves into the context line.
    for size in [WINDOW, (700.0, 640.0)] {
        let (_dir, runtime) = scene_sized("approval-delete", size);
        let text = runtime.tree_text();
        assert!(
            text.contains("Runs a command that deletes files"),
            "{size:?}: {text}"
        );
        assert!(text.contains("Can't be undone"), "{size:?}");
        for key in ["approval.deny.", "approval.approve.", "approval.cancel "] {
            assert!(text.contains(&format!("key={key}")), "{size:?}: {key}");
        }
        assert_eq!(answers(text), 2, "{size:?}: {text}");
        // Both answers wear the key that gives them.
        for action in ["approval.deny", "approval.approve"] {
            let key = runtime.state().shortcut_label(action);
            assert!(!key.is_empty() && text.contains(&key), "{size:?}: {key}");
        }
    }
    let (_dir, mut runtime) = scene_sized("approval-diff", WINDOW);
    let text = runtime.tree_text();
    assert!(
        text.contains("Edits 2 files in crates/provider/src/native/"),
        "{text}"
    );
    assert!(text.contains("Can be undone"));
    assert_eq!(answers(text), 2, "files and hunks wait behind Choose parts");
    // In the default mode every card would say why it asks; only another mode makes it news.
    let why = "Asks because you chose to approve changes first.";
    assert!(!text.contains(why), "{text}");
    runtime.state_mut().set_plan_mode(true);
    runtime.frame(0.0);
    let text = runtime.tree_text();
    assert!(text.contains(why), "{text}");
}

/// How many controls of the card answer it.
fn answers(text: &str) -> usize {
    ["deny", "approve", "always", "file", "hunk", "unseen"]
        .iter()
        .map(|kind| text.matches(&format!("key=approval.{kind}.")).count())
        .sum()
}

/// Folding the choices away changes nothing of them, and the button says what it will do.
#[test]
fn skipped_parts_stay_skipped_when_the_choices_are_folded_away() {
    let (_dir, mut runtime) = scene_sized("approval-diff", WINDOW);
    let item = runtime.state().pending_approvals().remove(0);
    let (id, hunks) = (item.id, {
        let diff = item.diff().expect("a diff");
        diff.files
            .iter()
            .flat_map(|file| &file.hunks)
            .map(|hunk| hunk.id.clone())
            .collect::<Vec<_>>()
    });
    assert_eq!(hunks.len(), 2);
    runtime.state_mut().toggle_approval_parts(id);
    runtime
        .state_mut()
        .set_approval_hunk_denied(id, &hunks[0], true);
    runtime.state_mut().toggle_approval_parts(id);
    runtime.frame(0.0);
    let text = runtime.tree_text().to_owned();
    assert!(text.contains("Allow 1 of 2 parts"), "{text}");
    assert!(text.contains("Skipped"), "{text}");
    assert!(!text.contains(".skip"), "the choices are folded away");
    assert!(runtime.state().approval_hunk_denied(id, &hunks[0]));
    assert_eq!(runtime.state().approval_parts_kept(id), (1, 2));
}

/// Only what Lumen knows is said, and only a known risk warns.
#[test]
fn a_routine_command_looks_routine_and_a_risky_one_does_not() {
    let (_dir, runtime) = scene_sized("approval-routine", WINDOW);
    let text = runtime.tree_text();
    assert!(text.contains("inside the sandbox"), "{text}");
    assert!(text.contains("Always allow this exact command in this project"));
    assert_eq!(answers(text), 3);
    // An agent whose commands Lumen neither confines nor checkpoints: it says where, no more.
    let (_dir, runtime) = scene_sized("approval", WINDOW);
    let text = runtime.tree_text();
    assert!(text.contains("Runs in"), "{text}");
    for claim in ["undone", "sandbox"] {
        assert!(!text.contains(claim), "{claim}: {text}");
    }
    // A script nothing confines or snapshots: no warning, but it does not look routine either.
    for (scene, unknown) in [("approval-unknown", true), ("approval", false)] {
        let (_dir, runtime) = scene_sized(scene, WINDOW);
        let text = runtime.tree_text();
        let says = text.contains("Lumen does not know what this command changes");
        assert_eq!(says, unknown, "{scene}: {text}");
        let id = runtime.state().pending_approvals()[0].id;
        assert_eq!(runtime.state().approval_is_unknown(id), unknown, "{scene}");
        assert!(!text.contains("undone"), "{scene}: nothing is claimed");
    }
    let (_dir, runtime) = scene_sized("approval-outside", WINDOW);
    let text = runtime.tree_text();
    assert!(text.contains("Runs outside the sandbox"), "{text}");
    assert!(!text.contains("key=approval.always."), "never remembered");
}

/// The keys of the controls on screen that stop the turn; each is reachable by Tab.
fn visible_stops(runtime: &Runtime<State>) -> Vec<String> {
    let stops: Vec<String> = runtime
        .tree_text()
        .lines()
        .filter(|line| line.contains("label=\"Stop") && line.contains("on_press"))
        .filter_map(|line| {
            line.split_whitespace()
                .find_map(|word| word.strip_prefix("key="))
        })
        .map(str::to_owned)
        .collect();
    let tab_stops = runtime.tab_stops();
    for key in &stops {
        assert!(tab_stops.contains(key), "{key} is not reachable by Tab");
    }
    stops
}

#[test]
fn a_quiet_turn_offers_steer_and_exactly_one_stop() {
    let (_dir, mut runtime) = scene_sized("turn-stalled", WINDOW);
    let text = runtime.tree_text().to_owned();
    assert!(text.contains("Stalled? No activity for 1m 40s"), "{text}");
    assert_eq!(
        text.lines()
            .find(|line| line.contains("key=chat.turn.activity "))
            .map(|line| line.contains("label=\"Stalled? No recent activity\"")),
        Some(true)
    );
    assert!(text.contains("key=chat.turn.steer "), "{text}");
    // Empty draft: the composer's round button is the Stop.
    assert_eq!(visible_stops(&runtime), ["ctrl.send"]);
    // A typed draft turns that button into Queue, and the stalled line's Stop returns.
    runtime
        .state_mut()
        .handle_key(lumen_framework::KeyInput::Text("and the tests".into()));
    runtime.frame(0.0);
    assert_eq!(visible_stops(&runtime), ["chat.turn.stop"]);
}

#[test]
fn a_failed_reply_keeps_the_provider_text_behind_details() {
    let (_dir, mut runtime) = scene_sized("chat-signed-out", WINDOW);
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
    let (_dir, runtime) = scene_sized("chat-undo", WINDOW);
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
    let (_dir, mut runtime) = scene_sized("chat-starters", WINDOW);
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
    let (_dir, runtime) = scene_sized("chat-auto-approved", WINDOW);
    let text = runtime.tree_text();
    assert!(text.contains("Ran 2 steps without asking · why"), "{text}");
    assert!(
        text.contains("Saved rule · run_command cargo test"),
        "{text}"
    );
    assert!(text.contains("Edit freely · replace_in_file"), "{text}");
}

#[test]
fn a_turn_that_ran_nothing_unprompted_has_no_audit_line() {
    let (_dir, runtime) = scene_sized("chat-working", WINDOW);
    let text = runtime.tree_text();
    assert!(!text.contains("without asking"), "{text}");
}

#[test]
fn the_running_step_says_what_the_turn_cost_only_with_a_price() {
    let (_dir, mut runtime) = scene_sized("chat-working", WINDOW);
    let text = runtime.tree_text();
    assert!(text.contains(" · $0.04 · cargo test"), "{text}");
    runtime.state_mut().scene_set_reply_cost(0.0);
    runtime.frame(0.0);
    let text = runtime.tree_text();
    // A scene's step has always run for one second.
    assert!(text.contains("Running tests · 1s · cargo test"), "{text}");
}

#[test]
fn every_permission_surface_uses_the_same_words() {
    let onboarding = tree("onboarding-approval", Language::En);
    let settings = tree("settings-agent", Language::En);
    let menu = tree("chat-mode-popover", Language::En);
    for word in ["Plan only", "Ask first", "Edit freely"] {
        assert!(onboarding.contains(word), "onboarding lacks {word}");
        assert!(menu.contains(word), "the menu lacks {word}");
    }
    // The first start does not offer to run things unasked.
    for word in ["Run without asking", "Full access"] {
        assert!(!onboarding.contains(word), "onboarding offers {word}");
        assert!(menu.contains(word), "the menu lacks {word}");
    }
    assert!(settings.contains("Ask first"), "{settings}");
    for old in [
        "Ask before tools run",
        "Run tools automatically",
        "Ask before acting",
    ] {
        assert!(
            !onboarding.contains(old) && !settings.contains(old),
            "{old}"
        );
    }
    assert!(onboarding.contains("Asks before edits and commands"));
    assert!(settings.contains("Command sandbox"));
    assert!(settings.contains("Terminal agent permissions"));
}

#[test]
fn an_upload_offers_the_file_dialog_and_types_paths_only_without_one() {
    let root = lumen_common::testutil::short_temp_dir();
    for chooser in [true, false] {
        let mut runtime = render_in(fresh_state(&root, Language::En), "browser-prompt-file");
        runtime.state_mut().scene_set_file_chooser(chooser);
        runtime.frame(0.0);
        let tree = runtime.tree_text();
        assert_eq!(tree.contains("Enter the full path"), !chooser, "{chooser}");
        assert_eq!(tree.contains("Choose files…"), chooser, "{chooser}");
    }
}

#[test]
fn tool_names_follow_the_interface_language() {
    crate::view::i18n::set_lang(Language::Ko);
    assert_eq!(crate::view::text::humanize_tool("run_command"), "명령 실행");
    assert_eq!(crate::view::text::humanize_tool("apply_patch"), "패치 적용");
    crate::view::i18n::set_lang(Language::En);
    assert_eq!(
        crate::view::text::humanize_tool("run_command"),
        "Run command"
    );
    assert_eq!(
        crate::view::text::humanize_tool("my_own_tool"),
        "My own tool"
    );
}

#[test]
fn the_image_description_says_each_thing_once() {
    let root = lumen_common::testutil::short_temp_dir();
    let state = fresh_state(&root, Language::En);
    let fixtures = root.join("ws/crates/lumen-editor/tests/fixtures");
    std::fs::create_dir_all(&fixtures).expect("fixtures dir");
    std::fs::write(
        fixtures.join("tiles.gif"),
        include_bytes!("../../../../../crates/lumen-editor/tests/fixtures/tiles.gif"),
    )
    .expect("write gif");
    let runtime = render_in(state, "viewer-image-anim");
    let note = runtime.state().viewer_image_note().expect("a note");
    assert_eq!(note.matches("animated").count(), 1, "{note}");
}

#[test]
fn a_shortcut_conflict_has_one_cancel() {
    let tree = tree("shortcuts-recording", Language::En);
    assert!(tree.contains("dismiss"), "no pending conflict in the scene");
    assert!(!tree.contains("settings.shortcut.session.new.cancel"));
}

#[test]
fn the_notification_card_names_no_backend() {
    let tree = tree("notification-setup", Language::En);
    for backend in ["osascript", "notify-send", "PowerShell toast"] {
        assert!(!tree.contains(&format!("· {backend}")), "{backend}");
    }
    assert!(!tree.contains("Notifications are now on"));
}

#[test]
fn a_scene_whose_file_never_opens_reports_why() {
    let root = lumen_common::testutil::short_temp_dir();
    let runtime = render_in(fresh_state(&root, Language::En), "viewer-image-anim");
    let failure = runtime.state().scene_failure().expect("a failure");
    assert!(failure.contains("tiles.gif"), "{failure}");
}

#[test]
fn long_bot_template_summaries_wrap_instead_of_ending_early() {
    let root = lumen_common::testutil::short_temp_dir();
    let mut state = fresh_state(&root, Language::De);
    state.set_language(Lang::De);
    let tree = render_in(state, "dialog-bot-templates")
        .tree_text()
        .to_owned();
    assert!(tree.contains("entfernen."), "{tree}");
}

#[test]
fn shortcut_sheet_chips_show_their_whole_label() {
    let root = lumen_common::testutil::short_temp_dir();
    let runtime = render(&root, "shortcuts-sheet", SIZE);
    let scene = runtime.scene();
    let chips: Vec<_> = scene
        .hits
        .iter()
        .filter(|hit| {
            hit.key
                .as_deref()
                .is_some_and(|k| k.starts_with("sheet.cat."))
        })
        .collect();
    let cut: Vec<String> = scene
        .texts
        .iter()
        .filter(|text| {
            let (x, y) = (
                text.rect.x + text.rect.w * 0.5,
                text.rect.y + text.rect.h * 0.5,
            );
            chips.iter().any(|chip| {
                let r = chip.rect;
                x >= r.x && x <= r.x + r.w && y >= r.y && y <= r.y + r.h
            })
        })
        .map(|text| text.content.clone())
        .filter(|text: &String| text.ends_with('…'))
        .collect();
    let chips = chips.len();
    assert!(chips > 5, "only {chips} chips");
    assert!(cut.is_empty(), "truncated: {cut:?}");
}

#[test]
fn korean_chrome_has_no_english_menu_or_page_titles() {
    let root = lumen_common::testutil::short_temp_dir();
    let data = root.join("data");
    let ws = root.join("ws");
    std::fs::create_dir_all(&ws).expect("create workspace");
    let mut state = State::desktop_in(data, Some(ws), true);
    state.set_language(Lang::Ko);
    lumen_i18n::set_current(Language::Ko);
    for source in [
        "File",
        "Edit",
        "View",
        "Window",
        "Help",
        "New Session",
        "Usage & cost",
        "Session history",
        "Context used",
        "Committed on Branch",
        "Agent finished",
        "New browser profile",
    ] {
        assert_ne!(lumen_i18n::tr_source(source), source, "{source}");
    }
    lumen_i18n::set_current(Language::En);
}

#[test]
fn scenes_that_have_their_own_subject_differ_from_home() {
    let root = lumen_common::testutil::short_temp_dir();
    let home = render(&root, "home", SIZE).tree_text().to_owned();
    for scene in [
        "update-pill",
        "notes-split",
        "pane-env",
        "settings-menu-bar",
    ] {
        let tree = render(&root, scene, SIZE).tree_text().to_owned();
        assert_ne!(tree, home, "{scene} shows only the home screen");
    }
}
