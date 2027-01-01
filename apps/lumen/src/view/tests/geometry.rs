//! Geometry rules: alignment, padding, reachability and sizes.

use super::rule_support::{WINDOW, fresh_state, render_in, scene_sized};
use super::*;
use crate::state::PermissionRow;
use lumen_framework::Runtime;
use lumen_i18n::Language;

fn scene(name: &str) -> Runtime<State> {
    let dir = temp_dir(name);
    let mut state = State::desktop_in(dir.join("data"), Some(dir.to_path_buf()), true);
    assert!(state.apply_scene(name), "unknown scene {name}");
    runtime_for(state, (1512.0, 982.0))
}

fn rect_of(line: &str) -> (f32, f32, f32, f32) {
    let end = line.rfind(']').expect("rect end");
    let start = line[..end].rfind('[').expect("rect start");
    let mut parts = line[start + 1..end].split_whitespace();
    let mut pos = parts.next().expect("pos").split(',');
    let x: f32 = pos.next().expect("x").parse().expect("x number");
    let y: f32 = pos.next().expect("y").parse().expect("y number");
    let mut size = parts.next().expect("size").split('x');
    let w: f32 = size.next().expect("w").parse().expect("w number");
    let h: f32 = size.next().expect("h").parse().expect("h number");
    (x, y, w, h)
}

fn line_with<'a>(text: &'a str, needle: &str) -> &'a str {
    text.lines()
        .find(|line| line.contains(needle))
        .unwrap_or_else(|| panic!("missing {needle}"))
}

fn center((x, y, w, h): (f32, f32, f32, f32)) -> (f32, f32) {
    (x + w * 0.5, y + h * 0.5)
}

#[test]
fn section_count_is_flush_right() {
    let runtime = scene("home");
    let text = runtime.tree_text();
    let header = rect_of(line_with(text, "key=section.sessions "));
    let count_line = text
        .lines()
        .skip_while(|line| !line.contains("key=section.sessions "))
        .find(|line| line.contains(" total\""))
        .expect("session total text");
    let count = rect_of(count_line);
    let right_gap = (header.0 + header.2) - (count.0 + count.2);
    assert!(
        right_gap.abs() <= 2.5,
        "session count is not flush right: gap {right_gap}"
    );
}

#[test]
fn external_agents_card_keeps_padding_below_its_button() {
    let runtime = scene("stats");
    let text = runtime.tree_text();
    let card = rect_of(line_with(text, "key=stats.external "));
    let button = rect_of(line_with(text, "key=stats.agent.open_pane "));
    let below = (card.1 + card.3) - (button.1 + button.3);
    assert!(below >= 8.0, "button crowds the card edge: {below}");
}

#[test]
fn external_agents_card_counts_indexed_sessions_once() {
    let dir = temp_dir("stats-sources");
    let mut state = State::desktop_in(dir.join("data"), Some(dir.to_path_buf()), true);
    assert!(state.apply_scene("stats"));
    state.set_agent_history_home(dir.join("home"));
    state.set_agent_history_source(lumen_agent_history::Source::Claude, true);
    state.settle_for_snapshot(std::time::Duration::from_secs(30));
    let text = runtime_for(state, (1512.0, 982.0)).tree_text().to_owned();
    assert_eq!(text.matches("sessions indexed").count(), 1, "{text}");
}

#[test]
fn a_scrolled_page_leaves_the_bottom_edge_of_its_surface() {
    let runtime = scene("stats");
    let text = runtime.tree_text();
    let surface = rect_of(line_with(text, "key=page.surface.stats "));
    let body = rect_of(line_with(text, "key=page.body "));
    let below = (surface.1 + surface.3) - (body.1 + body.3);
    assert!(below >= 1.0, "cards cover the edge: {below}");
}

#[test]
fn empty_bots_card_uses_compact_xs_buttons() {
    // The card waits for a first project.
    let runtime = scene("workspaces");
    let text = runtime.tree_text();
    let new_bot = rect_of(line_with(text, "key=sidebar.bots.empty.new "));
    let skip = rect_of(line_with(text, "key=sidebar.bots.empty.skip "));
    assert_eq!(new_bot.1, skip.1, "buttons share a baseline row");
    assert_eq!(new_bot.3, 24.0, "xs button height");
    assert_eq!(skip.3, 24.0, "xs button height");
    let gap = skip.0 - (new_bot.0 + new_bot.2);
    assert!((gap - 6.0).abs() <= 0.5, "action gap {gap}");
    assert!(new_bot.2 <= 80.0, "icon xs button width {}", new_bot.2);
    assert!(skip.2 <= 48.0, "text xs button width {}", skip.2);
}

#[test]
fn monogram_letters_are_centred_in_their_badge() {
    // The widest capital: two such letters spilled out of the 16 px badge.
    let dir = temp_dir("monogram");
    let workspace = dir.join("wm-app");
    std::fs::create_dir_all(&workspace).expect("workspace");
    let mut state = State::desktop_in(dir.join("data"), Some(workspace), true);
    assert!(state.apply_scene("workspaces"), "unknown scene");
    let runtime = runtime_for(state, (1512.0, 982.0));
    let text = runtime.tree_text();
    let badge = rect_of(line_with(text, "key=workspaces.repo.badge.0 "));
    let line = text
        .lines()
        .skip_while(|line| !line.contains("key=workspaces.repo.badge.0 "))
        .find(|line| line.contains("Text \"W\""))
        .expect("monogram text");
    let letter = rect_of(line);
    let (bx, by) = center(badge);
    let (tx, ty) = center(letter);
    assert!((bx - tx).abs() <= 0.75, "monogram x: {bx} vs {tx}");
    assert!((by - ty).abs() <= 0.75, "monogram y: {by} vs {ty}");
    let margin = letter.0 - badge.0;
    assert!(
        margin >= 1.5 && badge.0 + badge.2 - (letter.0 + letter.2) >= 1.5,
        "monogram crowds its badge: {letter:?} in {badge:?}"
    );
}

#[test]
fn inline_code_text_is_centred_in_its_chip() {
    let runtime = scene("agents");
    let text = runtime.tree_text();
    let chip = rect_of(line_with(text, "label=\"Open file stream.ts\""));
    let label = rect_of(line_with(text, "Text \"stream.ts\""));
    let (cx, cy) = center(chip);
    let (lx, ly) = center(label);
    assert!((cx - lx).abs() <= 0.75, "chip text x: {cx} vs {lx}");
    assert!((cy - ly).abs() <= 0.75, "chip text y: {cy} vs {ly}");
}

#[test]
fn active_tab_still_fits_its_full_title_after_width_accounting() {
    let dir = temp_dir("editor-tabs-geometry");
    for path in ["crates/framework/src/lib.rs", "docs/guide/files.md"] {
        let full = dir.join(path);
        if let Some(parent) = full.parent() {
            std::fs::create_dir_all(parent).expect("scene dirs");
        }
        std::fs::write(&full, "fn scene() {}\n").expect("scene file");
    }
    let mut state = State::desktop_in(dir.join("data"), Some(dir.to_path_buf()), true);
    assert!(state.apply_scene("editor-tabs"));
    let runtime = runtime_for(state, (1512.0, 982.0));
    let text = runtime.tree_text();
    let tab = rect_of(line_with(text, "key=tab.editor.docs/guide/files.md "));
    let needed = 60.0 + tab_title_width("files.md", true);
    assert!(
        tab.2 >= needed - 0.01,
        "tab width {} < needed {needed}",
        tab.2
    );
    assert!(
        text.lines().any(|line| line.contains("Text \"files.md\"")),
        "title was clipped"
    );
}

#[test]
fn approval_diff_file_and_hunk_actions_share_right_edge() {
    let mut runtime = scene("approval-diff");
    let id = runtime.state().pending_approvals()[0].id;
    runtime.state_mut().toggle_approval_parts(id);
    runtime.frame(0.0);
    let text = runtime.tree_text();
    let file_allow = text
        .lines()
        .find(|line| line.contains("key=approval.file.") && line.contains(".allow "))
        .expect("file allow button");
    let hunk_allow = text
        .lines()
        .find(|line| line.contains("key=approval.hunk.") && line.contains(".allow "))
        .expect("hunk allow button");
    let file_deny = line_with(text, ".deny ");
    let hunk_skip = line_with(text, ".skip ");
    for (above, below) in [(file_allow, hunk_allow), (file_deny, hunk_skip)] {
        let (above, below) = (rect_of(above), rect_of(below));
        assert!(
            (above.0 - below.0).abs() <= 0.5 && (above.2 - below.2).abs() <= 0.5,
            "action columns misaligned: {above:?} vs {below:?}"
        );
        assert!(below.1 - (above.1 + above.3) >= 2.0, "buttons touch");
    }
}

/// Every button whose key contains `part` shares one left edge and one width.
fn assert_column(text: &str, part: &str) {
    let rects: Vec<_> = text
        .lines()
        .filter(|line| line.contains("key=") && line.contains(part))
        // A switch draws a keyed track and thumb inside its button; the button is the column.
        .filter(|line| !line.contains(".track ") && !line.contains(".thumb "))
        .map(rect_of)
        .collect();
    assert!(
        rects.len() >= 2,
        "{part}: {} buttons, need two rows",
        rects.len()
    );
    for rect in &rects[1..] {
        assert!(
            (rect.0 - rects[0].0).abs() <= 0.5 && (rect.2 - rects[0].2).abs() <= 0.5,
            "{part} is not one column: {rects:?}"
        );
    }
}

#[test]
fn buttons_stacked_over_rows_share_a_column_when_their_labels_differ() {
    for (name, parts) in [
        (
            "automations",
            &["automations.toggle.", "automations.run."][..],
        ),
        (
            "settings-mcp",
            &["settings.mcp.more.", "settings.mcp.toggle."][..],
        ),
        ("forge-pr-files", &[".resolve "][..]),
    ] {
        let runtime = scene(name);
        let text = runtime.tree_text();
        for part in parts {
            assert_column(text, part);
        }
    }
}

#[test]
fn toast_close_button_sits_inside_the_top_right_corner() {
    let runtime = scene("toasts");
    let text = runtime.tree_text();
    let close_line = line_with(text, "key=toast.dismiss.");
    let id = close_line
        .split("key=toast.dismiss.")
        .nth(1)
        .and_then(|rest| rest.split_whitespace().next())
        .expect("toast id");
    let close = rect_of(close_line);
    let card = rect_of(line_with(text, &format!("key=toast.card.{id} ")));
    assert_eq!(close.2, 24.0, "close width");
    assert_eq!(close.3, 24.0, "close height");
    // The button never leaves the card.
    assert!(
        ((card.0 + card.2) - (close.0 + close.2) - 10.0).abs() <= 0.75,
        "close {close:?} vs card {card:?}"
    );
    assert!(
        (close.1 - card.1 - 12.0).abs() <= 1.0,
        "close {close:?} vs card {card:?}"
    );
}

/// Buttons, chips and tabs hold one short label. A text box that spans the whole button (no
/// inset on the left) leaves the glyphs hugging the left edge, because text boxes are
/// left-aligned: the label must be sized to its measured width so the button centres it.
fn flush_label_buttons(scene_name: &str) -> Vec<String> {
    let runtime = scene(scene_name);
    let lines: Vec<String> = runtime.tree_text().lines().map(str::to_owned).collect();
    let indent = |line: &str| line.len() - line.trim_start().len();
    let mut found = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        // Gutter numbers are right-aligned by design.
        if !line.contains("role=button") || !line.contains('[') || line.contains("key=edit.gutter.")
        {
            continue;
        }
        let parent = rect_of(line);
        if parent.3 > 32.0 || parent.2 > 160.0 || parent.2 < 24.0 {
            continue;
        }
        let depth = indent(line);
        let children: Vec<&String> = lines[i + 1..]
            .iter()
            .take_while(|next| indent(next) > depth)
            .filter(|next| indent(next) == depth + 2)
            .collect();
        let [only] = children.as_slice() else {
            continue;
        };
        if !only.trim_start().starts_with("Text \"") || !only.contains('[') {
            continue;
        }
        let text = rect_of(only);
        let label = only.trim_start();
        if label.matches(' ').count() > 6 || text.3 > 24.0 {
            continue;
        }
        if text.2 >= parent.2 - 0.5 && (text.0 - parent.0).abs() <= 0.5 {
            found.push(format!("{scene_name}: {} / {}", line.trim(), label));
        }
    }
    found
}

/// One shard of the whole-catalogue label audit: scenes `shard`, `shard + count`, ...
fn centred_labels_shard(shard: usize, count: usize) {
    let mut all = Vec::new();
    for (name, _) in crate::state::scenes().iter().skip(shard).step_by(count) {
        for hit in flush_label_buttons(name) {
            let button = hit.split(" / ").next().unwrap_or_default();
            let key = button.split(" role=").next().unwrap_or_default().to_owned();
            if !all.iter().any(|seen: &String| seen.contains(&key)) {
                all.push(hit);
            }
        }
    }
    assert!(
        all.is_empty(),
        "labels span their whole button:\n{}",
        all.join("\n")
    );
}

macro_rules! centred_label_shards {
    ($($name:ident => $index:literal),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                centred_labels_shard($index, 12);
            }
        )*
    };
}

centred_label_shards!(
    centred_button_labels_are_sized_to_their_text_0 => 0,
    centred_button_labels_are_sized_to_their_text_1 => 1,
    centred_button_labels_are_sized_to_their_text_2 => 2,
    centred_button_labels_are_sized_to_their_text_3 => 3,
    centred_button_labels_are_sized_to_their_text_4 => 4,
    centred_button_labels_are_sized_to_their_text_5 => 5,
    centred_button_labels_are_sized_to_their_text_6 => 6,
    centred_button_labels_are_sized_to_their_text_7 => 7,
    centred_button_labels_are_sized_to_their_text_8 => 8,
    centred_button_labels_are_sized_to_their_text_9 => 9,
    centred_button_labels_are_sized_to_their_text_10 => 10,
    centred_button_labels_are_sized_to_their_text_11 => 11,
);

#[test]
fn every_permission_has_a_glyph_of_its_own() {
    let glyph = crate::view::composer_chrome::permission_glyph;
    let check = crate::icons::svg(crate::icons::AppIcon::Check);
    let modes = PermissionRow::NAMED;
    for (index, &mode) in modes.iter().enumerate() {
        assert_ne!(glyph(mode), check, "a check mark means selected");
        for &other in &modes[index + 1..] {
            assert_ne!(glyph(mode), glyph(other));
        }
    }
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
        let (_dir, runtime) = scene_sized(name, WINDOW);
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
        let (_dir, runtime) = scene_sized(name, WINDOW);
        let text = runtime.tree_text();
        assert!(text.contains("key=page.close."), "{name}");
    }
}

#[test]
fn destructive_row_actions_stand_apart_from_the_others() {
    for (name, prefix) in [("history", "history.more."), ("skills", "skills.more.")] {
        let (_dir, runtime) = scene_sized(name, WINDOW);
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
        let (_dir, runtime) = scene_sized(name, WINDOW);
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
    let (_dir, runtime) = scene_sized("settings", (1280.0, 720.0));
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
    let (_dir, runtime) = scene_sized("context-panel", WINDOW);
    let text = runtime.tree_text();
    assert!(text.contains("Esc close"), "{text}");
    assert!(!text.contains("↑↓ select"), "{text}");
}

#[test]
fn a_picker_in_the_smallest_window_stays_above_the_composer() {
    let (_dir, runtime) = scene_sized("context-panel", (600.0, 400.0));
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
        let (_dir, runtime) = scene_sized(name, WINDOW);
        for key in keys {
            let rect = tree_rect(runtime.tree_text(), key);
            assert_eq!(rect.3, 26.0, "{name} {key}: {rect:?}");
        }
    }
}

#[test]
fn sidebar_trailing_text_ends_on_one_edge() {
    let (_dir, runtime) = scene_sized("home", WINDOW);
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
        let (_dir, runtime) = scene_sized(name, (600.0, 400.0));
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
fn a_vector_image_fills_the_pane_and_is_rastered_at_its_shown_size() {
    let root = lumen_common::testutil::short_temp_dir();
    let state = fresh_state(&root, Language::En);
    std::fs::create_dir_all(root.join("ws/assets")).expect("assets dir");
    std::fs::write(
        root.join("ws/assets/lumen-mark.svg"),
        include_str!("../../../../../assets/lumen-mark.svg"),
    )
    .expect("write svg");
    let runtime = render_in(state, "viewer-svg");
    assert!(
        runtime.tree_text().contains("viewer.svg"),
        "{:?} {}",
        runtime.state().scene_failure(),
        runtime.tree_text()
    );
    let scale = runtime.state().image_effective_scale();
    assert!(scale > 2.0, "scale {scale}");
    let side = (128.0 * scale).round() as u32;
    assert!(
        side > 1024,
        "the pane asks for more than an icon raster: {side}"
    );
    assert_eq!(
        crate::view::inspector::viewer::svg_raster_size(64.0 * scale, 64.0 * scale),
        (side, side)
    );
}
