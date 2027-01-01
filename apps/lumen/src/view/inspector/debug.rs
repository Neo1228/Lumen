//! The Debug panel of the editor: session controls, the stopped stack, scopes and variables, and
//! the evaluate console.

use crate::state::{BpMark, Category, DebugView, Section};
use crate::theme_tokens::fg_u8;
use crate::theme_tokens::{HAIRLINE, SPACE_XL, SPACE_XS};
use crate::view::i18n::{tr, tr_args};
use crate::view::inspector::metrics::COMPACT_BUTTON_PAD_X_PX;
use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width_px};
use crate::view::theme::{ALPHA_EDGE, ALPHA_FADED, ALPHA_MUTED, ALPHA_TRACK, SPACE_2XS, SPACE_MD, SPACE_SM};
use crate::view::theme::{ALPHA_SOFT, FS_SMALL, RADIUS_XS, fg_text, muted};
use crate::view::widgets::{small_button, spacer};
use lumen_i18n::Arg;
use crate::view::theme::{LINE_H_SMALL};
use crate::view::theme::{CONTROL, CONTROL_COMPACT, CONTROL_INNER};

const ROW_H: f32 = CONTROL_INNER;
const LINE_H: f32 = LINE_H_SMALL;
const CONTROLS_H: f32 = CONTROL;
const TABS_H: f32 = CONTROL_COMPACT;
const INPUT_H: f32 = CONTROL_COMPACT;
/// Height of the session switcher row (shown when a run has several sessions).
const SESSIONS_H: f32 = CONTROL_COMPACT;
pub(super) const DEBUG_PANEL_H: f32 = 260.0;
/// Panels at least this wide put the console beside the list instead of below it.
const SIDE_BY_SIDE_W: f32 = 560.0;

fn category_color(category: Category) -> Color {
    match category {
        Category::Console => muted(),
        Category::Stdout | Category::Result | Category::Input => fg_text(),
        Category::Stderr | Category::Error => t().danger,
        Category::Important => t().warning,
    }
}

fn mark_color(mark: BpMark) -> Color {
    match mark {
        BpMark::Plain | BpMark::Conditional | BpMark::Log => t().danger,
        BpMark::Unverified => muted(),
    }
}

fn mark_glyph(mark: BpMark) -> &'static str {
    match mark {
        BpMark::Plain => "\u{25cf}",
        BpMark::Conditional => "\u{25c6}",
        BpMark::Log => "\u{25ce}",
        BpMark::Unverified => "\u{25cb}",
    }
}

fn row_text(text: String, color: Color, width: f32) -> El {
    El::text(
        fit_text(&text, FS_SMALL, width.max(40.0), false),
        FS_SMALL,
        color,
    )
    .size(Size::Grow(1.0), Size::Fixed(LINE_H))
}

fn tab_button(state: &State, section: Section, active: bool) -> El {
    let label = lumen_i18n::tr_source(section.label());
    let label = label.as_str();
    let width = text_width_px(label, FS_SMALL, true) + COMPACT_BUTTON_PAD_X_PX;
    let key = format!("debug.section.{}", section_id(section));
    let mut button = small_button(state, label, &key, width)
        .label(tr_args(
            "inspector.debug.show_section",
            &[("label", Arg::Str(label))],
        ))
        .on_press(move |s: &mut State| {
            s.debug_press(&format!("debug.section.{}", section_id(section)));
        });
    if active {
        button = button
            .border(fg_u8(ALPHA_FADED), 1.0)
            .fill(fg_u8(ALPHA_SOFT));
    }
    button
}

fn section_id(section: Section) -> &'static str {
    match section {
        Section::Variables => "variables",
        Section::Watch => "watch",
        Section::Stack => "stack",
        Section::Threads => "threads",
        Section::Breakpoints => "breakpoints",
    }
}

fn empty_row(text: &str, width: f32) -> El {
    row_text(text.to_owned(), muted(), width - 28.0).padding(Edges::xy(SPACE_XL, HAIRLINE))
}

/// The rows of the active section.
fn section_rows(state: &State, view: &DebugView, width: f32) -> Vec<El> {
    let inner = width - 28.0;
    let mut rows: Vec<El> = Vec::new();
    let item = |indent: f32| {
        row()
            .size(Size::Grow(1.0), Size::Fixed(ROW_H))
            .padding(Edges::xy(indent, HAIRLINE))
            .gap(SPACE_SM)
            .align(Align::Center)
    };
    match view.section {
        Section::Variables => {
            if view.vars.is_empty() {
                let text = if view.phase == Some(crate::state::Phase::Stopped) {
                    tr("inspector.debug.loading_variables")
                } else if view.live {
                    tr("inspector.debug.vars_paused")
                } else {
                    tr("inspector.debug.no_session")
                };
                rows.push(empty_row(&text, width));
                if !view.live {
                    rows.push(
                        row_text(debug_hint(), muted(), inner)
                            .padding(Edges::xy(SPACE_XL, HAIRLINE)),
                    );
                }
            }
            for var in &view.vars {
                let var_id = var.id;
                let mut line = item(18.0 + var.depth as f32 * 12.0);
                if var.reference > 0 {
                    line = crate::view::widgets::press::Pressable::new(
                        format!("debug.var.{}", var.id),
                        tr_args(
                            "inspector.debug.expand_var",
                            &[("name", Arg::Str(&var.name))],
                        ),
                    )
                    .frame(line)
                    .on_press(move |s: &mut State| {
                        s.debug_toggle_variable(var_id);
                    });
                }
                let disclosure = if var.reference > 0 {
                    if var.expanded { "\u{25be}" } else { "\u{25b8}" }
                } else {
                    " "
                };
                let value = if var.value.is_empty() {
                    &var.kind
                } else {
                    &var.value
                };
                rows.push(line.child(row_text(
                    tr_args(
                        "inspector.debug.var_line",
                        &[
                            ("disclosure", Arg::Str(disclosure)),
                            ("name", Arg::Str(&var.name)),
                            ("value", Arg::Str(value)),
                        ],
                    ),
                    fg_text(),
                    inner - var.depth as f32 * 12.0,
                )));
            }
        }
        Section::Watch => {
            if view.watches.is_empty() {
                rows.push(empty_row(&tr("inspector.debug.watches_empty"), width));
            }
            for watch in &view.watches {
                let id = watch.id;
                let value = if watch.value.is_empty() {
                    if view.phase == Some(crate::state::Phase::Stopped) {
                        "\u{2026}"
                    } else {
                        &tr("inspector.debug.not_available")
                    }
                } else {
                    watch.value.as_str()
                };
                let color = if watch.error { t().danger } else { fg_text() };
                rows.push(
                    item(18.0)
                        .child(row_text(
                            tr_args(
                                "inspector.debug.watch_line",
                                &[("expr", Arg::Str(&watch.expr)), ("value", Arg::Str(value))],
                            ),
                            color,
                            inner - 30.0,
                        ))
                        .child(
                            small_button(state, "\u{00d7}", &format!("debug.watch.rm.{id}"), 22.0)
                                .label(tr_args(
                                    "inspector.debug.stop_watching",
                                    &[("expr", Arg::Str(&watch.expr))],
                                ))
                                .on_press(move |s: &mut State| {
                                    s.debug_press(&format!("debug.watch.rm.{id}"));
                                }),
                        ),
                );
            }
        }
        Section::Stack => {
            if view.frames.is_empty() {
                let text = if view.live {
                    tr("inspector.debug.stack_paused")
                } else {
                    tr("inspector.debug.no_session")
                };
                rows.push(empty_row(&text, width));
            }
            for (index, frame) in view.frames.iter().enumerate() {
                let label = tr_args(
                    "inspector.debug.frame",
                    &[
                        ("name", Arg::Str(&frame.name)),
                        (
                            "path",
                            Arg::Str(frame.path.rsplit('/').next().unwrap_or(&frame.path)),
                        ),
                        ("line", Arg::Usize(frame.line)),
                    ],
                );
                let current = index == view.frame;
                let mut line = crate::view::widgets::press::Pressable::new(
                    format!("debug.frame.{index}"),
                    tr_args(
                        "inspector.debug.select_frame",
                        &[("label", Arg::Str(&label))],
                    ),
                )
                .frame(item(18.0))
                .on_press(move |s: &mut State| {
                    s.debug_select_frame(index);
                })
                .child(row_text(
                    label,
                    if current { fg_text() } else { muted() },
                    inner,
                ));
                if current {
                    line = line.fill(fg_u8(ALPHA_SOFT));
                }
                rows.push(line);
            }
        }
        Section::Threads => {
            if view.threads.is_empty() {
                let text = if view.live {
                    tr("inspector.debug.threads_paused")
                } else {
                    tr("inspector.debug.no_session")
                };
                rows.push(empty_row(&text, width));
            }
            for thread in &view.threads {
                let id = thread.id;
                let current = id == view.thread;
                let thread_name = tr("inspector.debug.thread_name");
                let label = format!(
                    "{} {} (#{id})",
                    if current { "\u{25b6}" } else { " " },
                    if thread.name.is_empty() {
                        thread_name.as_str()
                    } else {
                        &thread.name
                    }
                );
                let mut line = crate::view::widgets::press::Pressable::new(
                    format!("debug.thread.{id}"),
                    tr_args(
                        "inspector.debug.select_thread",
                        &[("name", Arg::Str(&thread.name))],
                    ),
                )
                .frame(item(18.0))
                .on_press(move |s: &mut State| s.debug_select_thread(id))
                .child(row_text(
                    label,
                    if current { fg_text() } else { muted() },
                    inner,
                ));
                if current {
                    line = line.fill(fg_u8(ALPHA_SOFT));
                }
                rows.push(line);
            }
        }
        Section::Breakpoints => {
            if view.breakpoint_rows.is_empty() {
                rows.push(empty_row(&tr("inspector.debug.breakpoints_empty"), width));
            }
            for (index, bp) in view.breakpoint_rows.iter().enumerate() {
                let glyph = match bp.exception {
                    Some(true) => "\u{2611}",
                    Some(false) => "\u{2610}",
                    None => mark_glyph(bp.mark),
                };
                let detail = if bp.detail.is_empty() {
                    String::new()
                } else {
                    format!("  {}", bp.detail)
                };
                let mut line = crate::view::widgets::press::Pressable::new(
                    format!("debug.bp.go.{index}"),
                    tr_args(
                        "inspector.debug.open_breakpoint",
                        &[("label", Arg::Str(&bp.label))],
                    ),
                )
                .frame(item(18.0))
                .on_press(move |s: &mut State| {
                    s.debug_press(&format!("debug.bp.go.{index}"));
                })
                .child(
                    El::text(glyph, FS_SMALL, mark_color(bp.mark))
                        .size(Size::Fixed(12.0), Size::Fixed(LINE_H)),
                )
                .child(row_text(
                    format!("{}{detail}", bp.label),
                    fg_text(),
                    inner - 40.0,
                ));
                if bp.exception.is_none() {
                    line = line.child(
                        small_button(state, "\u{00d7}", &format!("debug.bp.rm.{index}"), 22.0)
                            .label(tr_args(
                                "inspector.debug.remove_breakpoint",
                                &[("label", Arg::Str(&bp.label))],
                            ))
                            .on_press(move |s: &mut State| {
                                s.debug_press(&format!("debug.bp.rm.{index}"));
                            }),
                    );
                }
                rows.push(line);
            }
        }
    }
    rows
}

/// The console lines (newest at the bottom) and the input line under them.
fn console_pane(state: &State, view: &DebugView, width: f32, lines: usize) -> El {
    let mut pane = col()
        .size(
            Size::Grow(1.0),
            Size::Fixed(lines as f32 * LINE_H + INPUT_H),
        )
        .clip();
    let skip = view.console.len().saturating_sub(lines);
    for line in view.console.iter().skip(skip) {
        pane = pane.child(
            El::text(
                fit_text(&line.text, FS_SMALL, (width - 20.0).max(40.0), false),
                FS_SMALL,
                category_color(line.category),
            )
            .size(Size::Grow(1.0), Size::Fixed(LINE_H))
            .padding(Edges::xy(SPACE_MD, 0.0)),
        );
    }
    // The input keeps the console's lines above it, whatever their number.
    let shown = {
        let mut text: String = view
            .console_input
            .chars()
            .rev()
            .take((((width - 60.0) / 7.0) as usize).max(4))
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        if view.console_focus {
            text.push('\u{2502}');
        }
        if text.is_empty() {
            tr("inspector.debug.console_placeholder")
        } else {
            text
        }
    };
    let placeholder = view.console_input.is_empty() && !view.console_focus;
    let input = crate::view::widgets::press::Pressable::new(
        "debug.console.focus",
        tr("inspector.debug.console_input"),
    )
    .frame(row().key("debug.console"))
    .on_press(|s: &mut State| {
        s.debug_press("debug.console.focus");
    })
    .size(Size::Grow(1.0), Size::Fixed(INPUT_H - 6.0))
    .radius(RADIUS_XS)
    .border(
        if view.console_focus {
            fg_u8(ALPHA_MUTED)
        } else {
            fg_u8(ALPHA_TRACK)
        },
        1.0,
    )
    .padding(Edges::xy(SPACE_SM, 0.0))
    .align(Align::Center)
    .child(
        El::mono(shown, FS_SMALL, if placeholder { muted() } else { fg_text() })
            .size(Size::Grow(1.0), Size::Fixed(LINE_H)),
    );
    let _ = state;
    pane.child(spacer()).child(
        row()
            .size(Size::Grow(1.0), Size::Fixed(INPUT_H))
            .padding(Edges::xy(SPACE_MD, SPACE_XS))
            .child(input),
    )
}

pub(super) fn debug_panel(state: &State, width: f32) -> El {
    let Some(view) = state.debug_view() else {
        return col().size(Size::Grow(1.0), Size::Fixed(0.0));
    };
    let phase = match view.phase {
        Some(crate::state::Phase::Starting) => tr("inspector.debug.phase.starting"),
        Some(crate::state::Phase::Running) => tr("inspector.debug.phase.running"),
        Some(crate::state::Phase::Stopped) => tr("inspector.debug.phase.paused"),
        Some(crate::state::Phase::Ended) | None => tr("inspector.debug.phase.stopped"),
    };
    let caption = tr_args(
        "inspector.debug.caption",
        &[
            ("count", Arg::Usize(view.breakpoints)),
            ("adapter", Arg::Str(&view.adapter)),
            ("phase", Arg::Str(&phase)),
        ],
    );
    let mut controls = row()
        .key("debug.controls")
        .size(Size::Grow(1.0), Size::Fixed(CONTROLS_H))
        .padding(Edges::xy(SPACE_MD, SPACE_2XS))
        .gap(SPACE_SM)
        .align(Align::Center)
        .child(
            El::text(
                fit_text(&caption, FS_SMALL, (width - 250.0).max(60.0), false),
                FS_SMALL,
                muted(),
            )
            .size(Size::Grow(1.0), Size::Fixed(LINE_H)),
        );
    for (label, key, help) in [
        ("\u{25b6}", "debug.continue", tr("inspector.debug.continue")),
        ("\u{21b7}", "debug.next", tr("inspector.debug.step_over")),
        ("\u{2193}", "debug.in", tr("inspector.debug.step_in")),
        ("\u{2191}", "debug.out", tr("inspector.debug.step_out")),
        ("\u{2161}", "debug.pause", tr("inspector.debug.pause")),
        ("\u{21bb}", "debug.restart", tr("inspector.debug.restart")),
        ("\u{25a0}", "debug.stop", tr("inspector.debug.stop")),
    ] {
        controls = controls.child(small_button(state, label, key, 26.0).label(&help).on_press(
            move |s: &mut State| {
                s.debug_press(key);
            },
        ));
    }
    controls = controls.child(
        small_button(state, "\u{00d7}", "debug.close", 26.0)
            .label(tr("inspector.debug.hide_panel"))
            .on_press(|s: &mut State| {
                s.debug_press("debug.close");
            }),
    );
    let mut tabs = row()
        .key("debug.tabs")
        .size(Size::Grow(1.0), Size::Fixed(TABS_H))
        .padding(Edges::xy(SPACE_MD, 0.0))
        .gap(SPACE_XS)
        .align(Align::Center);
    for section in Section::ALL {
        tabs = tabs.child(tab_button(state, section, section == view.section));
    }
    tabs = tabs.child(spacer());
    if view.section == Section::Watch {
        tabs = tabs.child(
            small_button(state, "+", "debug.watch.add", 26.0)
                .label(tr("inspector.debug.add_watch"))
                .on_press(|s: &mut State| {
                    s.debug_press("debug.watch.add");
                }),
        );
    }
    for (label, key, help) in [
        (
            "\u{2191}",
            "debug.scroll.up",
            tr("inspector.debug.scroll_up"),
        ),
        (
            "\u{2193}",
            "debug.scroll.down",
            tr("inspector.debug.scroll_down"),
        ),
    ] {
        tabs = tabs.child(small_button(state, label, key, 22.0).label(&help).on_press(
            move |s: &mut State| {
                s.debug_press(key);
            },
        ));
    }
    let show_sessions = view.sessions.len() > 1;
    let mut sessions = row()
        .key("debug.sessions")
        .size(Size::Grow(1.0), Size::Fixed(SESSIONS_H))
        .padding(Edges::xy(SPACE_MD, 0.0))
        .gap(SPACE_XS)
        .align(Align::Center);
    if show_sessions {
        for (index, (label, phase, live)) in view.sessions.iter().enumerate() {
            let shown = fit_text(label, FS_SMALL, 140.0, false);
            let state_mark = if !live || *phase == Some(crate::state::Phase::Ended) {
                tr("inspector.debug.ended")
            } else if *phase == Some(crate::state::Phase::Stopped) {
                tr("inspector.debug.paused")
            } else {
                String::new()
            };
            let text = format!("{shown}{state_mark}");
            let button_width = text_width_px(&text, FS_SMALL, false) + COMPACT_BUTTON_PAD_X_PX;
            let mut button = small_button(
                state,
                &text,
                &format!("debug.session.{index}"),
                button_width,
            )
            .label(tr_args(
                "inspector.debug.switch_session",
                &[("label", Arg::Str(label))],
            ))
            .on_press(move |s: &mut State| {
                s.debug_press(&format!("debug.session.{index}"));
            });
            if index == view.active_session {
                button = button
                    .border(fg_u8(ALPHA_FADED), 1.0)
                    .fill(fg_u8(ALPHA_SOFT));
            }
            sessions = sessions.child(button);
        }
    }
    let wide = width >= SIDE_BY_SIDE_W;
    let body_h = DEBUG_PANEL_H - CONTROLS_H - TABS_H - if show_sessions { SESSIONS_H } else { 0.0 };
    let (list_w, list_h, console_lines) = if wide {
        (width * 0.5, body_h, ((body_h - INPUT_H) / LINE_H) as usize)
    } else {
        (width, body_h - 3.0 * LINE_H - INPUT_H, 3)
    };
    let fit = ((list_h / ROW_H) as usize).max(1);
    let all = section_rows(state, &view, list_w);
    // Scrolling stops when the last row is at the bottom.
    let start = view.scroll.min(all.len().saturating_sub(fit));
    let mut list = col()
        .key("debug.list")
        .size(Size::Fixed(list_w), Size::Fixed(list_h))
        .clip();
    for item in all.into_iter().skip(start).take(fit) {
        list = list.child(item);
    }
    let console = console_pane(
        state,
        &view,
        if wide { width - list_w } else { width },
        console_lines,
    );
    let body = if wide {
        row()
            .size(Size::Grow(1.0), Size::Fixed(body_h))
            .child(list)
            .child(rule_v())
            .child(console)
    } else {
        col()
            .size(Size::Grow(1.0), Size::Fixed(body_h))
            .child(list)
            .child(console)
    };
    let mut panel = col()
        .key("editor.debug")
        .role("group")
        .label(tr("inspector.debug.panel"))
        .size(Size::Grow(1.0), Size::Fixed(DEBUG_PANEL_H))
        .fill(fg_u8(ALPHA_SOFT))
        .clip()
        .child(controls)
        .child(tabs);
    if show_sessions {
        panel = panel.child(sessions);
    }
    panel.child(body)
}

fn rule_v() -> El {
    row()
        .size(Size::Fixed(1.0), Size::Grow(1.0))
        .fill(fg_u8(ALPHA_EDGE))
}

fn debug_hint() -> String {
    let shift = lumen_state::shift_prefix();
    tr_args("inspector.debug.hint", &[("shift", Arg::Str(shift))])
}

#[cfg(test)]
mod tests {
    use super::debug_hint;

    #[test]
    fn hint_uses_the_platform_shift_marker() {
        let hint = debug_hint();
        if cfg!(target_os = "macos") {
            assert!(hint.contains("\u{21e7}F11 out"), "{hint}");
            assert!(!hint.contains("Shift+"), "{hint}");
        } else {
            assert!(hint.contains("Shift+F11 out"), "{hint}");
            assert!(!hint.contains('\u{21e7}'), "{hint}");
        }
    }
}
