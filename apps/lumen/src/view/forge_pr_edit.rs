//! The editing half of the pull/merge request page: the description editor (title and text, with
//! a draft from the agent), the label, assignee and reviewer editors, and the reaction bars of the
//! description, the comments and the thread comments. Text goes in through `State::pr_key`; a
//! press on a field only moves the typing focus, so the caret is placed by the keyboard.

use crate::view::theme::ICON_MD;
use crate::view::widgets::controls::IconButtonSpec;
use lumen_core::textfield::TextField;
use lumen_integrations::forge::{REACTIONS, Reaction, TaskKind};

use super::forge_pages::header_button;
use super::forge_pr_files::reaction_word;
use crate::icons::{self, AppIcon};
use crate::state::{PrEditField, PrEditScope, ReactSpot};
use crate::view::i18n::{tr, tr_args};
use crate::view::inspector::fit_path::text_width;
use crate::view::prelude::*;
use crate::view::theme::{FS_CAPTION, RADIUS_MD, SPACE_MD, SPACE_SM, SPACE_LG, SPACE_XS, canvas, divider, fg_text, muted, over};
use crate::view::widgets::text_area::text_area;
use crate::view::widgets::{is_hovered, spacer};
use lumen_i18n::Arg;
use crate::view::theme::{LINE_H_SMALL};
use crate::view::theme::{CONTROL, CONTROL_COMPACT, CONTROL_INNER};

/// Height of a button row.
const BUTTON_H: f32 = CONTROL;
/// Height of one row of reaction chips.
const CHIP_ROW_H: f32 = CONTROL_COMPACT;

/// The pencil that opens the editor of `scope` (`size` px square), or nothing when the page
/// cannot be edited (a tracker issue, an unsupported host).
pub(super) fn edit_pencil(
    state: &State,
    scope: PrEditScope,
    key_prefix: &str,
    size: f32,
) -> Option<El> {
    if !state.forge_pr_scope_editable(scope) {
        return None;
    }
    if scope == PrEditScope::Reviewers && state.forge_pr().kind == TaskKind::Issue {
        return None;
    }
    let (slug, label) = match scope {
        PrEditScope::Description => ("description", tr("git.forge.pr.edit_description")),
        PrEditScope::Labels => ("labels", tr("git.forge.pr.edit_labels")),
        PrEditScope::Assignees => ("assignees", tr("git.forge.pr.edit_assignees")),
        PrEditScope::Reviewers => ("reviewers", tr("git.forge.pr.edit_reviewers")),
    };
    let key = format!("{key_prefix}pr.edit.{slug}");
    let hovered = is_hovered(state, &key);
    let open = state.forge_pr_editor().is_some_and(|e| e.scope == scope);
    Some(
        crate::view::widgets::controls::icon_button(
            state,
            IconButtonSpec::new(&key, &label, icons::svg(AppIcon::Pencil))
                .size(size)
                .icon_size(ICON_MD)
                .ink(muted())
                .fill(if hovered || open {
                    t().selected
                } else {
                    Color::TRANSPARENT
                })
                .radius(RADIUS_MD),
            move |s: &mut State| s.pr_edit_open(scope),
        )
        .checked(open),
    )
}

/// The shared multi-line field as one of the editor's, pressed to type in it.
#[allow(clippy::too_many_arguments, reason = "one call for every editor field")]
fn editor_field(
    state: &State,
    field: &TextField,
    focus: PrEditField,
    width: f32,
    rows: (usize, usize),
    placeholder: &str,
    label: &str,
    key: String,
) -> (El, f32) {
    let focused = state.forge_pr_editor().is_some_and(|e| e.focus == focus);
    let single = focus != PrEditField::Body;
    let (field, height) = text_area(field, focused, single, width, rows, placeholder, label, key);
    let field = field.on_press(move |s: &mut State| s.pr_edit_focus(focus));
    (field, height)
}

/// A bordered button of an editor; it acts only while the page is not busy.
fn action_button(
    state: &State,
    key: String,
    label: &str,
    enabled: bool,
    on_press: impl Fn(&mut State) + 'static,
) -> El {
    let button = header_button(state, label, &key, None, enabled);
    crate::view::widgets::press::gate(button, enabled, on_press)
}

/// The title and description editor, drawn in place of the description card. Returns the card
/// and its height.
pub(super) fn description_editor(state: &State, width: f32, key_prefix: &str) -> Option<(El, f32)> {
    let editor = state
        .forge_pr_editor()
        .filter(|editor| editor.scope == PrEditScope::Description)?;
    let pr = state.forge_pr();
    let inner = (width - 2.0 - 24.0).max(80.0);
    let (title, title_h) = editor_field(
        state,
        &editor.title,
        PrEditField::Title,
        inner,
        (1, 3),
        &tr("git.forge.pr.edit.title_hint"),
        &tr("git.forge.pr.edit.title_hint"),
        format!("{key_prefix}pr.edit.title"),
    );
    let (body, body_h) = editor_field(
        state,
        &editor.body,
        PrEditField::Body,
        inner,
        (6, 16),
        &tr("git.forge.pr.edit.body_hint"),
        &tr("git.forge.pr.edit_description"),
        format!("{key_prefix}pr.edit.body"),
    );
    let busy = pr.is_busy();
    let pending = state.forge_pr_ai_pending();
    let mut buttons = row()
        .size(Size::Fixed(inner), Size::Fixed(BUTTON_H))
        .gap(SPACE_MD)
        .align(Align::Center);
    if pr.kind == TaskKind::PullRequest {
        buttons = buttons.child(action_button(
            state,
            format!("{key_prefix}pr.edit.generate"),
            &tr(if pending {
                "git.forge.pr.ai.drafting"
            } else {
                "git.forge.pr.edit.generate"
            }),
            !busy && !pending,
            |s: &mut State| s.pr_edit_generate(),
        ));
    }
    buttons = buttons
        .child(spacer())
        .child(action_button(
            state,
            format!("{key_prefix}pr.edit.cancel"),
            &tr("git.forge.pr.edit.cancel"),
            true,
            |s: &mut State| s.pr_edit_cancel(),
        ))
        .child(action_button(
            state,
            format!("{key_prefix}pr.edit.save"),
            &tr("git.forge.pr.edit.save"),
            !busy,
            |s: &mut State| s.pr_edit_save(),
        ));
    let height = 2.0 + 24.0 + title_h + 8.0 + body_h + 8.0 + BUTTON_H;
    let card = col()
        .key(format!("{key_prefix}pr.editor"))
        .role("group")
        .label(tr("git.forge.pr.edit_description"))
        .size(Size::Fixed(width), Size::Fixed(height))
        .fill(t().surface_raised)
        .border(divider(), 1.0)
        .radius(RADIUS_MD)
        .padding(Edges::xy(SPACE_LG, SPACE_LG))
        .gap(SPACE_MD)
        .child(title)
        .child(body)
        .child(buttons);
    Some((card, height))
}

/// The one-field editor of labels, assignees or reviewers. Returns the editor and its height.
pub(super) fn list_editor(
    state: &State,
    scope: PrEditScope,
    width: f32,
    key_prefix: &str,
) -> Option<(El, f32)> {
    let editor = state
        .forge_pr_editor()
        .filter(|editor| editor.scope == scope && scope != PrEditScope::Description)?;
    let busy = state.forge_pr().is_busy();
    let label = match editor.scope {
        PrEditScope::Labels => tr("git.forge.pr.edit_labels"),
        PrEditScope::Assignees => tr("git.forge.pr.edit_assignees"),
        PrEditScope::Reviewers => tr("git.forge.pr.edit_reviewers"),
        PrEditScope::Description => return None,
    };
    let (field, field_h) = editor_field(
        state,
        &editor.list,
        PrEditField::List,
        width,
        (1, 4),
        &tr("git.forge.pr.edit.list_hint"),
        &label,
        format!("{key_prefix}pr.edit.list"),
    );
    let buttons = row()
        .size(Size::Fixed(width), Size::Fixed(BUTTON_H))
        .gap(SPACE_MD)
        .align(Align::Center)
        .child(spacer())
        .child(action_button(
            state,
            format!("{key_prefix}pr.edit.cancel"),
            &tr("git.forge.pr.edit.cancel"),
            true,
            |s: &mut State| s.pr_edit_cancel(),
        ))
        .child(action_button(
            state,
            format!("{key_prefix}pr.edit.save"),
            &tr("git.forge.pr.edit.save"),
            !busy,
            |s: &mut State| s.pr_edit_save(),
        ));
    let height = field_h + 6.0 + BUTTON_H;
    let el = col()
        .key(format!("{key_prefix}pr.editor"))
        .role("group")
        .label(label)
        .size(Size::Fixed(width), Size::Fixed(height))
        .gap(SPACE_XS)
        .child(field)
        .child(buttons);
    Some((el, height))
}

fn spot_slug(spot: &ReactSpot) -> String {
    match spot {
        ReactSpot::Body => "body".to_owned(),
        ReactSpot::Comment(index) => format!("comment.{index}"),
        ReactSpot::Thread(id) => format!("thread.{id}"),
    }
}

/// The reactions under the description or a comment: one chip per reaction (a press toggles the
/// viewer's own), an add button and, when open, the picker. `None` when there is nothing to
/// show and nothing to do. Returns the bar and its height.
pub(super) fn reaction_bar(
    state: &State,
    spot: ReactSpot,
    reactions: &[Reaction],
    can_react: bool,
    width: f32,
    key_prefix: &str,
) -> Option<(El, f32)> {
    if !can_react && reactions.is_empty() {
        return None;
    }
    let slug = spot_slug(&spot);
    let mut chips = row()
        .size(Size::Fixed(width), Size::Fixed(CHIP_ROW_H))
        .gap(SPACE_SM)
        .align(Align::Center);
    for reaction in reactions {
        let word = lumen_i18n::tr_source(reaction_word(&reaction.content));
        let word = word.as_str();
        let text = format!("{word} \u{b7} {}", reaction.count);
        let w = text_width(&text, FS_CAPTION, false).ceil() + 14.0;
        let mut chip = if can_react {
            let content = reaction.content.clone();
            let target = spot.clone();
            crate::view::widgets::press::Pressable::new(
                format!("{key_prefix}pr.react.{slug}.{}", reaction.content),
                tr_args("git.forge.pr.react.with", &[("word", Arg::Str(word))]),
            )
            .build(row(), move |s: &mut State| {
                s.pr_react(target.clone(), &content)
            })
        } else {
            row().label(tr_args(
                "a11y_i18n.plural.forge.pr.reactions",
                &[("n", Arg::Usize(reaction.count as usize))],
            ))
        };
        chip = chip
            .size(Size::Fixed(w), Size::Fixed(CONTROL_INNER))
            .fill(over(t().wash, canvas()))
            .radius(RADIUS_MD)
            .center()
            .child(El::text(text, FS_CAPTION, muted()).size(Size::Fixed(w - 12.0), Size::Fixed(LINE_H_SMALL)));
        chips = chips.child(chip);
    }
    let picker_open = can_react && state.forge_pr().react_picker.as_ref() == Some(&spot);
    if can_react {
        let key = format!("{key_prefix}pr.react.{slug}.add");
        let hovered = is_hovered(state, &key);
        let target = spot.clone();
        chips = chips.child(
            crate::view::widgets::press::Pressable::new(key, tr("git.forge.pr.react.add"))
                .rest(if hovered || picker_open {
                    t().selected
                } else {
                    over(t().wash, canvas())
                })
                .build(
                    row()
                        .checked(picker_open)
                        .size(Size::Fixed(28.0), Size::Fixed(CONTROL_INNER))
                        .radius(RADIUS_MD)
                        .center()
                        .child(
                            El::text("+", FS_CAPTION, fg_text())
                                .size(Size::Fixed(10.0), Size::Fixed(LINE_H_SMALL)),
                        ),
                    move |s: &mut State| s.pr_toggle_react_picker(target.clone()),
                ),
        );
    }
    let mut bar = col().gap(SPACE_XS);
    let mut height = CHIP_ROW_H;
    bar = bar.child(chips);
    if picker_open {
        let mut line = row()
            .size(Size::Fixed(width), Size::Fixed(CHIP_ROW_H))
            .gap(SPACE_SM)
            .align(Align::Center);
        let mut used = 0.0_f32;
        for content in REACTIONS {
            let word = lumen_i18n::tr_source(reaction_word(content));
            let word = word.as_str();
            let w = text_width(word, FS_CAPTION, false).ceil() + 14.0;
            if used + w > width && used > 0.0 {
                bar = bar.child(line);
                height += 4.0 + CHIP_ROW_H;
                line = row()
                    .size(Size::Fixed(width), Size::Fixed(CHIP_ROW_H))
                    .gap(SPACE_SM)
                    .align(Align::Center);
                used = 0.0;
            }
            used += w + 6.0;
            let key = format!("{key_prefix}pr.react.{slug}.pick.{content}");
            let hovered = is_hovered(state, &key);
            let target = spot.clone();
            line = line.child(
                crate::view::widgets::press::Pressable::new(
                    key,
                    tr_args("git.forge.pr.react.with", &[("word", Arg::Str(word))]),
                )
                .rest(if hovered {
                    t().selected
                } else {
                    over(t().wash, canvas())
                })
                .build(
                    row()
                        .size(Size::Fixed(w), Size::Fixed(CONTROL_INNER))
                        .border(divider(), 1.0)
                        .radius(RADIUS_MD)
                        .center()
                        .child(
                            El::text(word, FS_CAPTION, fg_text())
                                .size(Size::Fixed(w - 12.0), Size::Fixed(LINE_H_SMALL)),
                        ),
                    move |s: &mut State| s.pr_react(target.clone(), content),
                ),
            );
        }
        bar = bar.child(line);
        height += 4.0 + CHIP_ROW_H;
    }
    Some((
        bar.size(Size::Fixed(width), Size::Fixed(height))
            .key(format!("{key_prefix}pr.reactions.{slug}")),
        height,
    ))
}
