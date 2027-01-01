//! The agent catalog's ACP registry section, and the dialog for an agent executable that changed
//! since it was allowed.

use crate::state::{RegistryRow, RegistryStatus};
use crate::view::agents_catalog::primary_button;
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{fit_text, fit_text_owned, mono_width, text_width_px};
use crate::view::theme::{
    CONTROL, CONTROL_LARGE, FS_CAPTION, FS_EMPHASIS, FS_SMALL, LINE_H_BODY, LINE_H_SMALL,
    SCRIM_ALPHA, SPACE_2XL, SPACE_MD, SPACE_SM, SPACE_XL, SPACE_XS, divider, edges, fg_body,
    fg_text, muted, yellow,
};
use crate::view::widgets::fitted_line as line;
use crate::view::widgets::{
    dialog_surface, fixed_label, fixed_label_semibold, modal_overlay, scrim, small_button,
};
use lumen_i18n::Arg;

const HEADER_H: f32 = CONTROL_LARGE;
const NOTE_H: f32 = CONTROL;
const ROW_H: f32 = 68.0;
const BUTTON_W: f32 = 84.0;
const CHANGE_W: f32 = 600.0;

/// The section's blocks with their heights, in order.
pub(in crate::view) fn registry_blocks(state: &State, content_w: f32) -> Vec<(El, f32)> {
    let loading = state.agent_registry_loading();
    let label = if loading {
        tr("agents.registry.loading")
    } else if state.agent_registry_browsed() {
        tr("agents.registry.reload")
    } else {
        tr("agents.registry.browse")
    };
    let button_w = (text_width_px(&label, FS_SMALL, true) + 24.0).max(BUTTON_W);
    let title = tr("agents.registry.title");
    let title_w = text_width_px(&title, FS_SMALL, true) + 2.0;
    let hint_w = (content_w - title_w - button_w - 32.0).max(40.0);
    let header = row()
        .size(Size::Fixed(content_w), Size::Fixed(HEADER_H))
        .padding(edges(SPACE_XS, 0.0, SPACE_XS, 0.0))
        .gap(SPACE_MD)
        .align(Align::Center)
        .child(fixed_label_semibold(
            &title,
            FS_SMALL,
            fg_text(),
            LINE_H_SMALL,
        ))
        .child(line(
            &tr("agents.registry.hint"),
            FS_CAPTION,
            muted(),
            hint_w,
            LINE_H_SMALL,
        ))
        .child(
            small_button(state, &label, "agents.registry.browse", button_w)
                .on_press(|s: &mut State| s.browse_agent_registry()),
        );
    let mut blocks = vec![(header, HEADER_H)];
    if let Some(why) = state.agent_registry_error() {
        let text = tr_args("agents.registry.failed", &[("why", Arg::Str(why))]);
        let note = row()
            .size(Size::Fixed(content_w), Size::Fixed(NOTE_H))
            .padding(edges(SPACE_MD, 0.0, SPACE_MD, 0.0))
            .align(Align::Center)
            .child(line(&text, FS_SMALL, yellow(), content_w - 24.0, 16.0));
        blocks.push((note, NOTE_H));
    }
    blocks.extend(
        state
            .agent_registry_rows()
            .iter()
            .map(|entry| registry_row(state, entry, content_w)),
    );
    blocks
}

/// `command` cut into monospace lines no wider than `width`. All of it stays on screen: the
/// person approves exactly this.
fn command_lines(command: &str, width: f32) -> Vec<String> {
    let mut lines = vec![String::new()];
    for word in command.split_inclusive(' ') {
        let mut fits = lines.last().is_some_and(|line| {
            line.is_empty()
                || mono_width(&format!("{line}{}", word.trim_end()), FS_CAPTION) <= width
        });
        for ch in word.chars() {
            if let Some(line) = lines.last_mut() {
                fits = fits && mono_width(&format!("{line}{ch}"), FS_CAPTION) <= width;
            }
            if !fits {
                lines.push(String::new());
                fits = true;
            }
            if let Some(line) = lines.last_mut() {
                line.push(ch);
            }
        }
    }
    lines
}

fn registry_row(state: &State, entry: &RegistryRow, content_w: f32) -> (El, f32) {
    let text_w = (content_w - BUTTON_W - 36.0).max(80.0);
    let meta = tr_args(
        "agents.registry.license",
        &[
            ("version", Arg::Str(&entry.version)),
            ("license", Arg::Str(&entry.license)),
        ],
    );
    let name_w = (text_width_px(&entry.name, FS_SMALL, true) + 2.0).min(text_w * 0.6);
    let last = match &entry.status {
        RegistryStatus::Available | RegistryStatus::Added | RegistryStatus::Update => {
            entry.command.clone()
        }
        RegistryStatus::NeedsTool(tool) => {
            tr_args("agents.registry.needs_tool", &[("tool", Arg::Str(tool))])
        }
        RegistryStatus::NeedsInstall => {
            let mut text = tr("agents.registry.needs_install");
            if let Some(link) = &entry.link {
                text.push_str(" · ");
                text.push_str(link);
            }
            text
        }
        RegistryStatus::Unsupported => tr("agents.registry.unsupported"),
        RegistryStatus::Blocked(why) => why.clone(),
    };
    let (last, extra) = match &entry.status {
        RegistryStatus::Available | RegistryStatus::Added | RegistryStatus::Update => {
            let lines = command_lines(&last, text_w);
            let extra = 15.0 * lines.len().saturating_sub(1) as f32;
            let mut block = col().size(Size::Fixed(text_w), Size::Fixed(LINE_H_SMALL + extra));
            for text in lines {
                block = block.child(
                    El::mono(text, FS_CAPTION, fg_body())
                        .size(Size::Fixed(text_w), Size::Fixed(LINE_H_SMALL)),
                );
            }
            (block, extra)
        }
        _ => (line(&last, FS_CAPTION, yellow(), text_w, LINE_H_SMALL), 0.0),
    };
    let mut out = row()
        .key(format!("agents.registry.row.{}", entry.id))
        .size(Size::Fixed(content_w), Size::Fixed(ROW_H + extra))
        .padding(edges(SPACE_MD, SPACE_SM, SPACE_MD, SPACE_SM))
        .gap(SPACE_MD)
        .align(Align::Center)
        .child(
            col()
                .size(
                    Size::Fixed(text_w),
                    Size::Fixed(3.0 * LINE_H_SMALL + 2.0 * SPACE_XS + extra),
                )
                .gap(SPACE_XS)
                .child(
                    row()
                        .size(Size::Fixed(text_w), Size::Fixed(LINE_H_SMALL))
                        .gap(SPACE_MD)
                        .align(Align::Center)
                        .child(
                            El::text(
                                fit_text(&entry.name, FS_SMALL, name_w, false),
                                FS_SMALL,
                                fg_text(),
                            )
                            .semibold()
                            .size(Size::Fixed(name_w), Size::Fixed(LINE_H_SMALL)),
                        )
                        .child(line(
                            &meta,
                            FS_CAPTION,
                            muted(),
                            (text_w - name_w - 8.0).max(20.0),
                            LINE_H_SMALL,
                        )),
                )
                .child(line(
                    &entry.description,
                    FS_CAPTION,
                    muted(),
                    text_w,
                    LINE_H_SMALL,
                ))
                .child(last),
        );
    let id = entry.id.clone();
    let key = format!("agents.registry.act.{}", entry.id);
    out = match entry.status {
        RegistryStatus::Available => out.child(primary_button(
            state,
            &tr("agents.registry.add"),
            &key,
            BUTTON_W,
            move |s: &mut State| {
                s.add_registry_agent(&id);
            },
        )),
        RegistryStatus::Update => out.child(primary_button(
            state,
            &tr("agents.registry.update"),
            &key,
            BUTTON_W,
            move |s: &mut State| {
                s.add_registry_agent(&id);
            },
        )),
        RegistryStatus::Added => out.child(
            small_button(state, &tr("agents.registry.remove"), &key, BUTTON_W).on_press(
                move |s: &mut State| {
                    s.remove_registry_agent(&id);
                },
            ),
        ),
        _ => out,
    };
    (out, ROW_H + extra)
}

/// The dialog over a launch that waits for a changed executable to be allowed.
pub(in crate::view) fn agent_change_overlay(state: &State, width: f32, height: f32) -> Option<El> {
    let held = state.agent_change()?;
    let change = &held.change;
    let panel_w = CHANGE_W.min((width - 32.0).max(320.0));
    let inner_w = panel_w - 40.0;
    let title = tr_args("agents.changed.title", &[("name", Arg::Str(held.name))]);
    let why = tr(if change.looks_like_update() {
        "agents.changed.update"
    } else {
        "agents.changed.same_version"
    });
    let unknown = "?";
    let why_lines = wrap(&why, inner_w);
    let facts = [
        tr_args(
            "agents.changed.path",
            &[("path", Arg::Str(&change.path.to_string_lossy()))],
        ),
        tr_args(
            "agents.changed.version",
            &[
                (
                    "old",
                    Arg::Str(change.old.version.as_deref().unwrap_or(unknown)),
                ),
                (
                    "new",
                    Arg::Str(change.new.version.as_deref().unwrap_or(unknown)),
                ),
            ],
        ),
        tr_args(
            "agents.changed.before",
            &[("hash", Arg::Str(&short_hash(&change.old.sha256)))],
        ),
        tr_args(
            "agents.changed.now",
            &[("hash", Arg::Str(&short_hash(&change.new.sha256)))],
        ),
    ];
    // Screen readers still get both digests whole.
    let digests = format!("{} {}", change.old.sha256, change.new.sha256);
    let why_h = why_lines.len() as f32 * LINE_H_SMALL;
    let facts_h = facts.len() as f32 * LINE_H_SMALL;
    let panel_h =
        2.0 * SPACE_2XL + LINE_H_BODY + 2.0 * SPACE_MD + why_h + facts_h + SPACE_XL + CONTROL;
    let mut body = col()
        .role("group")
        .label(digests)
        .size(
            Size::Fixed(inner_w),
            Size::Fixed(why_h + SPACE_MD + facts_h),
        )
        .gap(0.0);
    for text in &why_lines {
        body = body.child(fixed_label(text, FS_SMALL, fg_body(), LINE_H_SMALL));
    }
    body = body.child(row().size(Size::Fixed(inner_w), Size::Fixed(SPACE_MD)));
    for fact in facts {
        body = body.child(
            El::mono(
                fit_text_owned(fact, FS_CAPTION, inner_w, false),
                FS_CAPTION,
                muted(),
            )
            .size(Size::Fixed(inner_w), Size::Fixed(LINE_H_SMALL)),
        );
    }
    let allow = tr("agents.changed.allow");
    let cancel = tr("agents.changed.cancel");
    let allow_w = (text_width_px(&allow, FS_SMALL, true) + 24.0).max(BUTTON_W);
    let cancel_w = (text_width_px(&cancel, FS_SMALL, true) + 24.0).max(BUTTON_W);
    let panel = dialog_surface("agents.changed")
        .role("alertdialog")
        .label(title.clone())
        .size(Size::Fixed(panel_w), Size::Fixed(panel_h))
        .border(divider(), 1.0)
        .padding(edges(SPACE_2XL, SPACE_2XL, SPACE_2XL, SPACE_2XL))
        .absolute(
            ((width - panel_w) / 2.0).round().max(8.0),
            ((height - panel_h) / 2.0).round().max(12.0),
        )
        .child(
            col()
                .size(Size::Fixed(inner_w), Size::Fixed(panel_h - 40.0))
                .child(
                    El::text(
                        fit_text(&title, FS_EMPHASIS, inner_w, true),
                        FS_EMPHASIS,
                        fg_text(),
                    )
                    .semibold()
                    .size(Size::Fixed(inner_w), Size::Fixed(LINE_H_BODY)),
                )
                .child(row().size(Size::Fixed(inner_w), Size::Fixed(SPACE_MD)))
                .child(body)
                .child(row().size(Size::Fixed(inner_w), Size::Fixed(SPACE_XL)))
                .child(
                    row()
                        .size(Size::Fixed(inner_w), Size::Fixed(CONTROL))
                        .gap(SPACE_MD)
                        .justify(Justify::End)
                        .align(Align::Center)
                        .child(
                            small_button(state, &cancel, "agents.changed.cancel", cancel_w)
                                .on_press(|s: &mut State| s.dismiss_agent_change()),
                        )
                        .child(primary_button(
                            state,
                            &allow,
                            "agents.changed.allow",
                            allow_w,
                            |s: &mut State| s.allow_agent_change(),
                        )),
                ),
        );
    let scrim_el = scrim(
        "agents.changed.scrim",
        &cancel,
        width,
        height,
        SCRIM_ALPHA,
        |s: &mut State| s.dismiss_agent_change(),
    );
    Some(modal_overlay(width, height, scrim_el, panel))
}

/// The first and last eight characters of a digest: enough to see that it changed without two
/// 64-character strings being the loudest thing in the question.
fn short_hash(digest: &str) -> String {
    let count = digest.chars().count();
    if count <= 20 {
        return digest.to_owned();
    }
    let head: String = digest.chars().take(8).collect();
    let tail: String = digest.chars().skip(count - 8).collect();
    format!("{head}…{tail}")
}

/// `text` broken into lines no wider than `width`, at spaces where there are any.
fn wrap(text: &str, width: f32) -> Vec<String> {
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in text.split_inclusive(' ') {
        let grown = format!("{current}{word}");
        if !current.is_empty() && text_width_px(grown.trim_end(), FS_SMALL, false) > width {
            lines.push(current.trim_end().to_owned());
            current = word.to_owned();
        } else {
            current = grown;
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}
