//! The inspector's Tests tab: listed tests by file, with run, stop and jump to source.

use std::path::Path;

use crate::icons::{self, AppIcon};
use crate::state::{State, TestRow, TestStatus};
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::theme::{FS_CAPTION, ICON_SM, SPACE_2XS, SPACE_MD, edges, muted};
use crate::view::widgets::list_row::ListRow;
use crate::view::widgets::{
    ScrollThumb, fixed_label, icon_button, inline_empty, scroll_thumb, small_button, spacer,
    thumb_len,
};
use crate::view::theme::{LINE_H_SMALL};
use crate::view::theme::{CONTROL_COMPACT, CONTROL_LARGE};

const ROW_H: f32 = CONTROL_COMPACT;
const TOOLBAR_H: f32 = CONTROL_LARGE;
/// Width of the run button beside a row.
const RUN_W: f32 = 24.0;
const NOTE_LINE_H: f32 = LINE_H_SMALL;
const NOTE_LINES: usize = 8;

#[derive(Clone, Copy)]
enum Item {
    /// The file whose first test is this row.
    File(usize),
    Test(usize),
}

fn items(rows: &[TestRow]) -> Vec<Item> {
    let mut out = Vec::with_capacity(rows.len());
    for (index, row) in rows.iter().enumerate() {
        if index == 0 || rows[index - 1].case.file != row.case.file {
            out.push(Item::File(index));
        }
        out.push(Item::Test(index));
    }
    out
}

pub(in crate::view) fn inspector_tests_body(state: &State, width: f32, height: f32) -> El {
    let mut body = col()
        .size(Size::Grow(1.0), Size::Fixed(height))
        .padding(edges(SPACE_MD, 0.0, SPACE_MD, SPACE_MD));
    let inner = (width - 2.0 * SPACE_MD).max(120.0);
    let mut toolbar = row()
        .size(Size::Grow(1.0), Size::Fixed(TOOLBAR_H))
        .padding(edges(0.0, SPACE_2XS, 0.0, SPACE_2XS))
        .align(Align::Center);
    let button = |label: &str, key: &str| {
        let w = crate::view::text::text_width_px(label, FS_CAPTION, true) + 24.0;
        small_button(state, label, key, w)
    };
    if state.tests_running() {
        toolbar = toolbar.child(button(&tr("tests.stop"), "tests.stop").on_press(
            |s: &mut State| {
                s.tests_cancel();
            },
        ));
    } else if !state.test_rows().is_empty() {
        toolbar = toolbar.child(
            button(&tr("tests.run_all"), "tests.run_all")
                .on_press(|s: &mut State| s.tests_run_all()),
        );
    }
    toolbar = toolbar.child(spacer()).child(
        button(&tr("tests.refresh"), "tests.refresh").on_press(|s: &mut State| s.tests_refresh()),
    );
    body = body.child(toolbar);
    let mut used = TOOLBAR_H + SPACE_MD;

    if state.tests_need_review() {
        let (block, block_h) = note_block(&tr("tests.needs_review"), inner);
        body = body.child(block).child(
            row().size(Size::Grow(1.0), Size::Fixed(TOOLBAR_H)).child(
                button(&tr("tests.review"), "tests.review")
                    .on_press(|s: &mut State| s.open_trust_workspace_dialog()),
            ),
        );
        used += block_h + TOOLBAR_H;
    } else if let Some(note) = state.tests_note() {
        let (block, block_h) = note_block(note, inner);
        body = body.child(block);
        used += block_h;
    }

    let rows = state.test_rows();
    if rows.is_empty() {
        let title = if state.tests_listing() {
            tr("tests.listing")
        } else {
            tr("tests.empty")
        };
        return body.child(inline_empty(&title, "", inner));
    }
    let list = items(rows);
    let view_h = (height - used).max(ROW_H);
    let visible = ((view_h / ROW_H).floor() as usize).max(1);
    let start = state
        .scroll()
        .files_scroll
        .min(list.len().saturating_sub(visible));
    for item in list.iter().skip(start).take(visible) {
        body = body.child(match *item {
            Item::File(index) => file_item(state, &rows[index], index, inner),
            Item::Test(index) => test_item(state, &rows[index], index, inner),
        });
    }
    if list.len() > visible {
        let thumb_h = thumb_len(view_h, visible as f32, list.len() as f32);
        let travel = (list.len() - visible) as f32;
        let thumb_y = (view_h - thumb_h) * (start as f32 / travel);
        body = body.child(scroll_thumb(
            ScrollThumb::Radix,
            width - 12.0,
            used,
            view_h,
            thumb_h,
            thumb_y,
        ));
    }
    body
}

/// Why nothing ran, or the end of the output, cut to the panel.
fn note_block(text: &str, width: f32) -> (El, f32) {
    let lines = crate::view::text::wrap_to_width(text, FS_CAPTION, width, false);
    let skip = lines.len().saturating_sub(NOTE_LINES);
    let height = (lines.len() - skip) as f32 * NOTE_LINE_H;
    let mut block = col()
        .key("tests.note")
        .size(Size::Fixed(width), Size::Fixed(height))
        .label(text);
    for line in lines.iter().skip(skip) {
        block = block.child(fixed_label(line, FS_CAPTION, muted(), NOTE_LINE_H));
    }
    (block, height)
}

fn run_button(state: &State, key: &str, name: &str) -> El {
    icon_button(
        state,
        AppIcon::Play,
        key,
        &tr_args("tests.run", &[("name", lumen_i18n::Arg::Str(name))]),
        ICON_SM,
        muted(),
    )
}

/// The shared list row (press: jump to source) with its run button.
fn run_row(line: El, run: El, width: f32) -> El {
    row()
        .size(Size::Fixed(width), Size::Fixed(ROW_H))
        .align(Align::Center)
        .child(line)
        .child(run)
}

fn file_item(state: &State, first: &TestRow, index: usize, width: f32) -> El {
    let file = &first.case.file;
    let name = Path::new(file)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(file);
    let key = format!("tests.file.{file}");
    let run = run_button(state, &format!("{key}.run"), file)
        .on_press(move |s: &mut State| s.tests_run_file(index));
    let line = ListRow::new(key, name, width - RUN_W)
        .access_label(file)
        .height(ROW_H)
        .build(state, move |s: &mut State| s.tests_open(index));
    run_row(line, run, width)
}

fn test_item(state: &State, test: &TestRow, index: usize, width: f32) -> El {
    let (icon, status) = match test.status {
        Some(TestStatus::Passed) => (AppIcon::CircleCheck, "tests.passed"),
        Some(TestStatus::Failed) => (AppIcon::CircleAlert, "tests.failed"),
        Some(TestStatus::Skipped) => (AppIcon::Minus, "tests.skipped"),
        None => (AppIcon::CircleDot, "tests.not_run"),
    };
    // The file is in the row above; show only the name inside it.
    let id = &test.case.id;
    let name = id
        .strip_prefix(test.case.local_file())
        .map_or(id.as_str(), |rest| rest.trim_start_matches(':'));
    let label = format!("{name}, {}", tr(status));
    let key = format!("tests.case.{}:{}", test.case.file, test.case.line);
    let run = run_button(state, &format!("{key}.run"), name)
        .on_press(move |s: &mut State| s.tests_run_one(index));
    let line = ListRow::new(key, name, width - RUN_W)
        .icon(icons::svg(icon))
        .access_label(&label)
        .height(ROW_H)
        .build(state, move |s: &mut State| s.tests_open(index));
    run_row(line, run, width)
}
