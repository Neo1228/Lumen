//! The workspace details dialog (`Edit details`): display name with an emoji and colour popover,
//! the linked work (reference tabs, search field, attached reviews and tasks) and Markdown notes.

use super::*;
use crate::state::{LinkTab, WorkspaceLink};
use crate::theme_tokens::{SPACE_LG, SPACE_MD, SPACE_XS};
use crate::view::dialog_scroll::fit_panel;
use crate::view::shell::dialogs_new::wash;
use crate::view::theme::{
    ALPHA_HOVER, CONTROL, CONTROL_COMPACT, CONTROL_INNER, CONTROL_LARGE, FS_BODY, FS_CAPTION,
    FS_EMPHASIS, FS_SMALL, ICON_LG, ICON_MD, ICON_SM, LINE_H_BODY, LINE_H_SMALL, RADIUS_LG,
    RADIUS_MD, SPACE_3XL, SPACE_XL, control_border, red,
};

use crate::view::widgets::ElExt as _;
use crate::view::widgets::controls::IconButtonSpec;
use crate::view::widgets::is_hovered;

const SEARCH: &str = include_str!("../../../../../assets/icons/search.svg");
const SMILE: &str = include_str!("../../../../../assets/icons/smile.svg");
const PULL_REQUEST: &str = include_str!("../../../../../assets/icons/git-pull-request.svg");
const LINK: &str = include_str!("../../../../../assets/icons/link-2.svg");
const EMOJIS: [&str; 24] = [
    "🚀", "🐛", "✨", "🔥", "🧪", "🔧", "📦", "📝", "🎨", "⚡", "🔒", "🧹", "🌱", "🧭", "📌", "💡",
    "🧩", "🛠", "🏗", "🔍", "✅", "⚠", "❤", "⭐",
];

/// Display name input.
const NAME_H: f32 = CONTROL_LARGE;
/// The framed reference search input.
const SEARCH_H: f32 = 48.0;
/// The notes textarea (`rows={3}`).
const NOTES_H: f32 = 76.0;

fn box_border(focused: bool) -> Color {
    over(
        if focused { t().ring } else { t().border_strong },
        t().surface_raised,
    )
}

/// The border of a button the dialog's Tab order has focused.
fn focus_ring(focused: bool) -> Color {
    if focused {
        box_border(true)
    } else {
        Color::TRANSPARENT
    }
}

/// Vertical stack of fixed-height blocks.
struct Flow {
    col: El,
    h: f32,
}

impl Flow {
    fn new(width: f32) -> Self {
        Self {
            col: col().size(Size::Fixed(width), Size::Grow(1.0)).gap(0.0),
            h: 0.0,
        }
    }

    fn gap(&mut self, h: f32) {
        if h <= 0.0 {
            self.h += h;
            return;
        }
        self.col = std::mem::replace(&mut self.col, col())
            .child(row().size(Size::Grow(1.0), Size::Fixed(h)));
        self.h += h;
    }

    fn add(&mut self, el: El, h: f32) {
        self.col = std::mem::replace(&mut self.col, col()).child(el);
        self.h += h;
    }
}

/// Text with a caret at byte `cursor` when `focused`.
fn caret_text(text: &str, cursor: usize, size: f32, color: Color, focused: bool, w: f32) -> El {
    if !focused {
        return El::text(fit_text(text, size, w, false), size, color).size(
            Size::Fixed(w),
            Size::Fixed(lumen_framework::scale::line_height(size)),
        );
    }
    let cursor = cursor.min(text.len());
    let cursor = if text.is_char_boundary(cursor) {
        cursor
    } else {
        text.len()
    };
    let (head, tail) = text.split_at(cursor);
    let head_w = text_width_px(head, size, false);
    let line = row()
        .size(
            Size::Fixed(w),
            Size::Fixed(lumen_framework::scale::line_height(size)),
        )
        .align(Align::Center);
    let line = if head.is_empty() {
        line
    } else {
        line.child(El::text(head.to_owned(), size, color).size(
            Size::Fixed((head_w + 1.0).min(w)),
            Size::Fixed(lumen_framework::scale::line_height(size)),
        ))
    };
    let line = line.child(
        row()
            .size(Size::Fixed(1.0), Size::Fixed(size + 2.0))
            .fill(fg_text()),
    );
    if tail.is_empty() {
        line
    } else {
        let room = (w - head_w - 1.0).max(8.0);
        line.child(
            El::text(fit_text(tail, size, room, false), size, color).size(
                Size::Fixed(room),
                Size::Fixed(lumen_framework::scale::line_height(size)),
            ),
        )
    }
}

fn close_button(state: &State, focused: bool) -> El {
    crate::view::widgets::controls::dialog_close(
        state,
        "details.close",
        &tr("common.close_dialog"),
        |s: &mut State| s.confirm_cancel(),
    )
    .border(focus_ring(focused), 1.0)
    .focusable(false)
}

fn emoji_button(state: &State, open: bool, focused: bool) -> El {
    let hovered = is_hovered(state, "details.emoji");
    crate::view::widgets::controls::icon_button(
        state,
        IconButtonSpec::new("details.emoji", &tr("overlay.details.emoji_button"), SMILE)
            .icon_size(ICON_LG)
            .ink(muted())
            .fill(if hovered || open {
                fg_u8(ALPHA_HOVER)
            } else {
                Color::TRANSPARENT
            })
            .radius(RADIUS_MD),
        |s: &mut State| s.confirm_toggle_emoji(),
    )
    .border(focus_ring(focused), 1.0)
    .focusable(false)
}

fn name_field(state: &State, confirm: &ConfirmState, inner_w: f32) -> El {
    let focused = confirm.focus == ConfirmFocus::Input;
    let value = confirm.input.clone().unwrap_or_default();
    let open = confirm.details.as_ref().is_some_and(|d| d.emoji_open);
    let text_w = inner_w - 12.0 - 36.0;
    let body = if value.is_empty() && !focused {
        El::text(tr("overlay.details.name_placeholder"), FS_EMPHASIS, dim())
            .size(Size::Fixed(text_w), Size::Fixed(LINE_H_BODY))
    } else {
        caret_text(
            &value,
            confirm.input_cursor,
            FS_EMPHASIS,
            fg_text(),
            focused,
            text_w,
        )
    };
    row()
        .key("confirm.field")
        .role("textbox")
        .label(tr("overlay.details.display_name"))
        .focusable(true)
        .size(Size::Fixed(inner_w), Size::Fixed(NAME_H))
        .radius(RADIUS_MD)
        .fill(wash())
        .border(box_border(focused), 1.0)
        .padding(edges(SPACE_LG, 0.0, SPACE_XS, 0.0))
        .gap(0.0)
        .align(Align::Center)
        .on_press(|s: &mut State| s.confirm_set_focus(ConfirmFocus::Input))
        .child(body)
        .child(spacer())
        .child(emoji_button(
            state,
            open,
            confirm.focus == ConfirmFocus::Emoji,
        ))
}

/// One source tab: a 14px glyph over a 2px underline.
fn source_tab(
    state: &State,
    key: &'static str,
    label: String,
    tab: LinkTab,
    active: bool,
    glyph: &'static str,
) -> El {
    let hovered = is_hovered(state, key);
    crate::view::widgets::press::Pressable::new(key, label)
        .focusable(false)
        .build(
            row().size(Size::Fixed(32.0), Size::Fixed(CONTROL)).child(
                col()
                    .size(Size::Fixed(32.0), Size::Fixed(CONTROL))
                    .child(
                        row()
                            .size(Size::Fixed(32.0), Size::Fixed(CONTROL_COMPACT))
                            .center()
                            .child(El::icon(
                                glyph,
                                ICON_MD,
                                if active || hovered {
                                    fg_text()
                                } else {
                                    muted()
                                },
                            )),
                    )
                    .child(
                        row()
                            .size(Size::Fixed(32.0), Size::Fixed(2.0))
                            .fill(if active {
                                fg_text()
                            } else {
                                Color::TRANSPARENT
                            }),
                    ),
            ),
            move |s: &mut State| s.confirm_set_link_tab(tab),
        )
}

fn source_tabs(state: &State, tab: LinkTab) -> El {
    row()
        .size(Size::Grow(1.0), Size::Fixed(CONTROL))
        .padding(edges(SPACE_XS, 0.0, 0.0, 0.0))
        .gap(SPACE_XS)
        .child(source_tab(
            state,
            "details.tab.smart",
            tr("overlay.details.links.tab_smart"),
            LinkTab::Smart,
            tab == LinkTab::Smart,
            icons::svg(AppIcon::Sparkles),
        ))
        .child(source_tab(
            state,
            "details.tab.github",
            tr("overlay.details.links.tab_github"),
            LinkTab::Github,
            tab == LinkTab::Github,
            crate::view::brand_marks::mark("github")
                .map_or_else(|| icons::svg(AppIcon::GitFork), |(svg, _)| svg),
        ))
}

fn search_field(
    confirm: &ConfirmState,
    details: &crate::state::WorkspaceDetails,
    inner_w: f32,
) -> El {
    let focused = confirm.focus == ConfirmFocus::Link;
    let text_w = inner_w - 16.0 - 16.0 - 12.0 - 40.0;
    let body = if details.link_query.is_empty() && !focused {
        El::text(tr("overlay.details.links.placeholder"), FS_EMPHASIS, dim())
            .size(Size::Fixed(text_w), Size::Fixed(LINE_H_BODY))
    } else if details.link_query.is_empty() {
        row()
            .size(Size::Fixed(text_w), Size::Fixed(LINE_H_BODY))
            .align(Align::Center)
            .child(
                row()
                    .size(Size::Fixed(1.0), Size::Fixed(LINE_H_SMALL))
                    .fill(fg_text()),
            )
            .child(
                El::text(tr("overlay.details.links.placeholder"), FS_EMPHASIS, dim())
                    .size(Size::Fixed(text_w - 1.0), Size::Fixed(LINE_H_BODY)),
            )
    } else {
        caret_text(
            &details.link_query,
            details.link_cursor,
            FS_EMPHASIS,
            fg_text(),
            true,
            text_w,
        )
    };
    row()
        .key("details.link")
        .role("textbox")
        .label(tr("overlay.details.links.add_reference"))
        .focusable(true)
        .size(Size::Fixed(inner_w), Size::Fixed(SEARCH_H))
        .radius(RADIUS_MD)
        .fill(wash())
        .border(box_border(focused), 1.0)
        .padding(edges(SPACE_LG, 0.0, SPACE_LG, 0.0))
        .gap(SPACE_MD)
        .align(Align::Center)
        .on_press(|s: &mut State| s.confirm_set_focus(ConfirmFocus::Link))
        .child(El::icon(SEARCH, ICON_LG, muted()))
        .child(body)
}

fn unlink_button(state: &State, index: usize, label: &str, focused: bool) -> El {
    let key = format!("details.unlink.{index}");
    let hovered = is_hovered(state, &key);
    crate::view::widgets::controls::icon_button(
        state,
        IconButtonSpec::new(
            &key,
            &tr_args(
                "overlay.details.links.unlink_item",
                &[("label", Arg::Str(label))],
            ),
            icons::svg(AppIcon::Close),
        )
        .icon_size(ICON_SM)
        .ink(muted())
        .fill(if hovered {
            fg_u8(ALPHA_HOVER)
        } else {
            Color::TRANSPARENT
        })
        .radius(RADIUS_MD),
        move |s: &mut State| s.confirm_link_remove(index),
    )
    .border(focus_ring(focused), 1.0)
    .focusable(false)
}

fn link_row(
    state: &State,
    index: usize,
    link: &WorkspaceLink,
    inner_w: f32,
    first: bool,
    focus: ConfirmFocus,
) -> El {
    let label = link.label();
    let provider = link.provider();
    let icon = if link.is_review() {
        PULL_REQUEST
    } else {
        icons::svg(AppIcon::CircleDot)
    };
    let label_w = text_width_px(&label, FS_SMALL, true) + 2.0;
    let mut line = row()
        .size(Size::Fixed(inner_w), Size::Fixed(CONTROL_LARGE))
        .gap(SPACE_XS)
        .align(Align::Center)
        .child(El::icon(icon, ICON_MD, muted()))
        .child(
            El::text(label.clone(), FS_SMALL, fg_text())
                .medium()
                .size(Size::Fixed(label_w), Size::Fixed(LINE_H_SMALL)),
        );
    if !provider.is_empty() {
        let room = (inner_w - 14.0 - label_w - 24.0 - 16.0).max(8.0);
        line = line.child(
            El::text(
                fit_text(&provider, FS_SMALL, room, false),
                FS_SMALL,
                muted(),
            )
            .size(
                Size::Fixed(room.min(text_width_px(&provider, FS_SMALL, false) + 2.0)),
                Size::Fixed(LINE_H_SMALL),
            ),
        );
    }
    line = line.child(spacer()).child(unlink_button(
        state,
        index,
        &label,
        focus == ConfirmFocus::Unlink(index),
    ));
    col()
        .size(Size::Fixed(inner_w), Size::Fixed(CONTROL_LARGE))
        .child(if first {
            row().size(Size::Fixed(inner_w), Size::Fixed(1.0))
        } else {
            hairline(over(t().border, t().surface_raised), 1.0)
        })
        .child(line)
}

/// The attached references grouped as `Reviews · n` and `Issues & tasks · n`.
fn linked_groups(
    state: &State,
    links: &[WorkspaceLink],
    inner_w: f32,
    focus: ConfirmFocus,
) -> (El, f32) {
    let mut out = col().size(Size::Fixed(inner_w), Size::Grow(1.0)).gap(0.0);
    let mut total = 0.0;
    let mut first_group = true;
    for reviews in [true, false] {
        let members: Vec<(usize, &WorkspaceLink)> = links
            .iter()
            .enumerate()
            .filter(|(_, link)| link.is_review() == reviews)
            .collect();
        if members.is_empty() {
            continue;
        }
        if !first_group {
            out = out.child(row().size(Size::Grow(1.0), Size::Fixed(12.0)));
            total += 12.0;
        }
        first_group = false;
        let title = format!(
            "{} · {}",
            if reviews {
                tr("overlay.details.links.reviews")
            } else {
                tr("overlay.details.links.tasks")
            }
            .to_uppercase(),
            members.len()
        );
        out = out.child(fixed_label_semibold(
            &title,
            FS_CAPTION,
            muted(),
            LINE_H_SMALL,
        ));
        total += 16.0;
        for (at, (index, link)) in members.iter().enumerate() {
            out = out.child(link_row(state, *index, link, inner_w, at == 0, focus));
            total += 33.0;
        }
    }
    (out, total)
}

fn empty_hint(inner_w: f32) -> El {
    row()
        .size(Size::Fixed(inner_w), Size::Fixed(CONTROL_LARGE))
        .gap(SPACE_MD)
        .align(Align::Center)
        .child(El::icon(LINK, ICON_LG, muted()))
        .child(
            El::text(
                fit_text(
                    &tr("overlay.details.links.empty"),
                    FS_SMALL,
                    inner_w - 24.0,
                    false,
                ),
                FS_SMALL,
                muted(),
            )
            .size(Size::Fixed(inner_w - 24.0), Size::Fixed(LINE_H_SMALL)),
        )
}

/// The `Add PR #12` row under the search field, or the reason a typed reference is refused.
fn query_result(
    state: &State,
    details: &crate::state::WorkspaceDetails,
    inner_w: f32,
) -> (El, f32) {
    let parsed = crate::state::parse_reference(&details.link_query, details.link_tab);
    match (&details.link_error, parsed) {
        (Some(message), _) => (
            fixed_label(
                &fit_text(message, FS_SMALL, inner_w, false),
                FS_SMALL,
                red(),
                LINE_H_SMALL,
            ),
            16.0,
        ),
        (None, Ok(link)) => {
            let text = tr_args(
                "overlay.details.links.add_item",
                &[("label", Arg::Str(&link.label()))],
            );
            let row_el =
                crate::view::widgets::press::Pressable::new("details.link.add", text.clone())
                    .frame(row())
                    .size(Size::Fixed(inner_w), Size::Fixed(CONTROL_LARGE))
                    .radius(RADIUS_MD)
                    .fill(fg_u8(ALPHA_HOVER))
                    .padding(edges(SPACE_MD, 0.0, SPACE_MD, 0.0))
                    .gap(SPACE_MD)
                    .align(Align::Center)
                    .on_press(|s: &mut State| s.confirm_link_add())
                    .hover_wash(state)
                    .child(El::icon(icons::svg(AppIcon::Plus), ICON_MD, fg_text()))
                    .child(
                        El::text(
                            fit_text(&text, FS_BODY, inner_w - 44.0, false),
                            FS_BODY,
                            fg_text(),
                        )
                        .size(Size::Fixed(inner_w - 44.0), Size::Fixed(LINE_H_BODY)),
                    );
            (row_el, 32.0)
        }
        (None, Err(message)) => (
            fixed_label(
                &fit_text(&message, FS_SMALL, inner_w, false),
                FS_SMALL,
                muted(),
                LINE_H_SMALL,
            ),
            16.0,
        ),
    }
}

fn notes_field(
    confirm: &ConfirmState,
    details: &crate::state::WorkspaceDetails,
    inner_w: f32,
) -> El {
    let focused = confirm.focus == ConfirmFocus::Notes;
    let text_w = inner_w - 24.0;
    let body = if details.notes.is_empty() {
        let mut line = row()
            .size(Size::Fixed(text_w), Size::Fixed(CONTROL_INNER))
            .align(Align::Center);
        if focused {
            line = line.child(
                row()
                    .size(Size::Fixed(1.0), Size::Fixed(LINE_H_SMALL))
                    .fill(fg_text()),
            );
        }
        line.child(
            El::text(tr("overlay.details.notes_placeholder"), FS_EMPHASIS, dim())
                .size(Size::Fixed(text_w), Size::Fixed(CONTROL_INNER)),
        )
    } else {
        let shown = if focused {
            let cursor = details.notes_cursor.min(details.notes.len());
            let cursor = if details.notes.is_char_boundary(cursor) {
                cursor
            } else {
                details.notes.len()
            };
            format!("{}|{}", &details.notes[..cursor], &details.notes[cursor..])
        } else {
            details.notes.clone()
        };
        let lines = wrap_to_width(&shown, FS_EMPHASIS, text_w, false)
            .len()
            .clamp(1, 3) as f32;
        El::text(shown, FS_EMPHASIS, fg_text())
            .wrap()
            .max_lines(3)
            .size(Size::Fixed(text_w), Size::Fixed(lines * 20.0))
    };
    let area = row()
        .key("confirm.notes")
        .role("textbox")
        .label(tr("overlay.details.notes"))
        .focusable(true)
        .size(Size::Fixed(inner_w), Size::Fixed(NOTES_H))
        .radius(RADIUS_MD)
        .fill(wash())
        .border(box_border(focused), 1.0)
        .padding(edges(SPACE_LG, SPACE_MD, SPACE_LG, SPACE_MD))
        .on_press(|s: &mut State| s.confirm_set_focus(ConfirmFocus::Notes))
        .child(body);
    if focused {
        // `focus-visible:ring-[3px] ring-ring/50` around the field.
        let ring = crate::view::theme::wash(t().ring, 128);
        row()
            .size(Size::Fixed(inner_w), Size::Fixed(NOTES_H))
            .child(
                row()
                    .size(Size::Fixed(inner_w + 6.0), Size::Fixed(NOTES_H + 6.0))
                    .radius(RADIUS_LG)
                    .border(over(ring, t().surface_raised), 3.0)
                    .absolute(-3.0, -3.0),
            )
            .child(area)
    } else {
        area
    }
}

fn emoji_popover(state: &State, current: &str, inner_w: f32) -> El {
    let w = 252.0;
    let cell = 28.0;
    let mut grid = col()
        .size(Size::Fixed(w - 16.0), Size::Fixed(cell * 3.0))
        .gap(0.0);
    for chunk in EMOJIS.chunks(8) {
        let mut line = row().size(Size::Fixed(w - 16.0), Size::Fixed(cell));
        for glyph in chunk {
            let key = format!("details.emoji.{glyph}");
            let hovered = is_hovered(state, &key);
            let glyph_owned = (*glyph).to_owned();
            line = line.child(
                crate::view::widgets::press::Pressable::new(key, (*glyph).to_owned())
                    .rest(if hovered {
                        fg_u8(ALPHA_HOVER)
                    } else {
                        Color::TRANSPARENT
                    })
                    .focusable(false)
                    .build(
                        row()
                            .size(Size::Fixed(cell), Size::Fixed(cell))
                            .radius(RADIUS_MD)
                            .center()
                            .child(
                                El::text((*glyph).to_owned(), FS_EMPHASIS, fg_text())
                                    .size(Size::Fixed(20.0), Size::Fixed(CONTROL_COMPACT)),
                            ),
                        move |s: &mut State| s.confirm_insert_emoji(&glyph_owned),
                    ),
            );
        }
        grid = grid.child(line);
    }
    let swatches = {
        let mut s = row()
            .size(Size::Fixed(w - 16.0), Size::Fixed(CONTROL_INNER))
            .gap(SPACE_MD)
            .align(Align::Center);
        for (index, hex) in crate::state::WORKSPACE_COLORS.iter().enumerate() {
            let rgb = |a: usize| u8::from_str_radix(&hex[a..a + 2], 16).unwrap_or(0);
            let selected = current == *hex;
            let value = (*hex).to_owned();
            s = s.child(
                crate::view::widgets::press::Pressable::new(
                    format!("confirm.color.{index}"),
                    format!("{} {hex}", tr("overlay.details.color")),
                )
                .focusable(false)
                .build(
                    row()
                        .checked(selected)
                        .size(Size::Fixed(CONTROL_INNER), Size::Fixed(CONTROL_INNER))
                        .radius(RADIUS_MD)
                        .center()
                        .border(
                            if selected {
                                fg_text()
                            } else {
                                Color::TRANSPARENT
                            },
                            1.5,
                        )
                        .child(
                            row()
                                .size(Size::Fixed(14.0), Size::Fixed(14.0))
                                .radius(RADIUS_MD)
                                .fill(Color::rgb(rgb(1), rgb(3), rgb(5))),
                        ),
                    move |st: &mut State| st.confirm_set_color(&value),
                ),
            );
        }
        s
    };
    let _ = inner_w;
    col()
        .key("details.emoji.popover")
        .role("dialog")
        .label(tr("overlay.details.emoji"))
        .size(
            Size::Fixed(w),
            Size::Fixed(
                2.0 * SPACE_MD
                    + 2.0 * LINE_H_SMALL
                    + 2.0 * SPACE_XS
                    + cell * 3.0
                    + SPACE_MD
                    + CONTROL_INNER,
            ),
        )
        .fill(t().surface_raised)
        .border(over(control_border(), t().surface_raised), 1.0)
        .radius(RADIUS_MD)
        .padding(edges(SPACE_MD, SPACE_MD, SPACE_MD, SPACE_MD))
        .gap(0.0)
        .child(fixed_label_medium(
            &tr("overlay.details.emoji"),
            FS_SMALL,
            muted(),
            LINE_H_SMALL,
        ))
        .child(row().size(Size::Grow(1.0), Size::Fixed(4.0)))
        .child(grid)
        .child(row().size(Size::Grow(1.0), Size::Fixed(SPACE_MD)))
        .child(fixed_label_medium(
            &tr("overlay.details.color"),
            FS_SMALL,
            muted(),
            LINE_H_SMALL,
        ))
        .child(row().size(Size::Grow(1.0), Size::Fixed(SPACE_XS)))
        .child(swatches)
}

pub(super) fn workspace_details_overlay(
    state: &State,
    confirm: &ConfirmState,
    width: f32,
    height: f32,
) -> El {
    let panel_w = (width - 48.0).clamp(320.0, 640.0);
    let pad = SPACE_3XL;
    let inner_w = panel_w - 2.0 * pad;
    let empty = crate::state::WorkspaceDetails::default();
    let details = confirm.details.as_ref().unwrap_or(&empty);
    let mut flow = Flow::new(inner_w);

    flow.add(
        row()
            .size(Size::Fixed(inner_w), Size::Fixed(CONTROL_COMPACT))
            .child(title_line(&confirm.title, inner_w - 28.0)),
        CONTROL_COMPACT,
    );
    flow.gap(SPACE_LG);
    let (desc_el, desc_h) = wrapped_lines(&confirm.body, FS_EMPHASIS, muted(), inner_w, 20.0);
    flow.add(desc_el, desc_h);
    flow.gap(SPACE_XL);
    flow.add(
        fixed_label_medium(
            &tr("overlay.details.display_name"),
            FS_CAPTION,
            muted(),
            LINE_H_SMALL,
        ),
        16.0,
    );
    flow.gap(SPACE_XS);
    let name_top = flow.h;
    flow.add(name_field(state, confirm, inner_w), NAME_H);
    flow.gap(SPACE_XS);
    flow.add(
        fixed_label(
            &fit_text(&tr("overlay.details.name_helper"), FS_SMALL, inner_w, false),
            FS_SMALL,
            muted(),
            LINE_H_SMALL,
        ),
        16.0,
    );

    // Linked work.
    let count = tr_args(
        "overlay.details.links.count",
        &[("count", Arg::Usize(details.links.len()))],
    );
    flow.gap(SPACE_XL);
    flow.add(
        row()
            .size(Size::Fixed(inner_w), Size::Fixed(CONTROL_INNER))
            .align(Align::Center)
            .child(fixed_label_medium(
                &tr("overlay.details.links.title"),
                FS_EMPHASIS,
                fg_text(),
                LINE_H_BODY,
            ))
            .child(spacer())
            .child(fixed_label(&count, FS_SMALL, muted(), LINE_H_SMALL)),
        20.0,
    );
    flow.gap(SPACE_LG);
    flow.add(
        fixed_label_medium(
            &tr("overlay.details.links.add_reference"),
            FS_SMALL,
            fg_text(),
            LINE_H_SMALL,
        ),
        16.0,
    );
    flow.gap(SPACE_XS);
    flow.add(source_tabs(state, details.link_tab), CONTROL);
    flow.gap(SPACE_MD);
    flow.add(search_field(confirm, details, inner_w), SEARCH_H);
    // The area under the field: the hint, the typed reference's result, the attached links.
    flow.gap(SPACE_LG);
    let mut dynamic;
    if details.link_query.trim().is_empty() && details.link_error.is_none() {
        if details.links.is_empty() {
            flow.add(empty_hint(inner_w), 32.0);
            dynamic = 32.0;
        } else {
            let (groups, h) = linked_groups(state, &details.links, inner_w, confirm.focus);
            flow.add(groups, h);
            dynamic = h;
        }
    } else {
        let (result, h) = query_result(state, details, inner_w);
        flow.add(result, h);
        dynamic = h;
        if !details.links.is_empty() {
            flow.gap(SPACE_LG);
            let (groups, h) = linked_groups(state, &details.links, inner_w, confirm.focus);
            flow.add(groups, h);
            dynamic += 12.0 + h;
        }
    }
    // Notes. The head row is 24px tall (the Add notes button) around the 20px label line.
    flow.gap((CONTROL_LARGE - dynamic).max(0.0) + SPACE_LG);
    let notes_open = !details.notes.is_empty() || confirm.focus == ConfirmFocus::Notes;
    let note_head = if notes_open {
        fixed_label_medium(
            &tr("overlay.details.notes"),
            FS_EMPHASIS,
            fg_text(),
            LINE_H_BODY,
        )
    } else {
        add_notes_button(state)
    };
    flow.add(
        row()
            .size(Size::Fixed(inner_w), Size::Fixed(CONTROL_COMPACT))
            .align(Align::Center)
            .child(note_head)
            .child(spacer())
            .child(fixed_label(
                &tr("overlay.details.notes_optional"),
                FS_SMALL,
                muted(),
                LINE_H_SMALL,
            )),
        24.0,
    );
    if notes_open {
        flow.gap(SPACE_XS);
        flow.add(notes_field(confirm, details, inner_w), NOTES_H);
        flow.gap(SPACE_XS);
        let shortcut = if cfg!(target_os = "macos") {
            "⌘ Enter"
        } else {
            "Ctrl+Enter"
        };
        flow.add(
            fixed_label(
                &fit_text(
                    &tr_args(
                        "a11y_i18n.josa.notes_help",
                        &[("shortcut", Arg::Str(shortcut))],
                    ),
                    FS_CAPTION,
                    inner_w,
                    false,
                ),
                FS_CAPTION,
                muted(),
                LINE_H_SMALL,
            ),
            16.0,
        );
    }
    if let Some(error) = &confirm.error {
        // Read whole: the footer moves down by its lines.
        let (el, h) = wrapped_lines(error, FS_SMALL, red(), inner_w, LINE_H_SMALL);
        flow.gap(SPACE_MD);
        flow.add(el, h);
    }
    flow.gap(SPACE_XL);
    flow.add(
        row()
            .size(Size::Fixed(inner_w), Size::Fixed(BUTTON_H))
            .gap(SPACE_MD)
            .child(
                col()
                    .size(Size::Grow(1.0), Size::Fixed(BUTTON_H))
                    .child(fixed_label(
                        &tr("overlay.details.footer"),
                        FS_SMALL,
                        muted(),
                        LINE_H_SMALL,
                    )),
            )
            .child(dialog_button_sized(
                state,
                "confirm.cancel",
                &tr("overlay.action.cancel"),
                ButtonTone::Outline,
                confirm.focus == ConfirmFocus::Cancel,
                FS_BODY,
                |s: &mut State| s.confirm_cancel(),
            ))
            .child(dialog_button_sized(
                state,
                "confirm.accept",
                &confirm.confirm_label,
                ButtonTone::Primary,
                confirm.focus == ConfirmFocus::Confirm,
                FS_BODY,
                |s: &mut State| s.confirm_accept(),
            )),
        BUTTON_H,
    );

    // Title first, buttons last; a short window scrolls what is between them.
    let chrome = 2.0 * pad;
    let fitted = fit_panel(
        state,
        "details",
        flow.col,
        inner_w + 2.0,
        flow.h,
        height - chrome,
        (1, 1),
    );
    let panel_h = chrome + fitted.panel_h;
    let mut panel = dialog_surface("details.dialog")
        .padding(Edges::all(pad))
        .child(fitted.panel);
    // `absolute` offsets measure from the content box, 24px inside the panel's corner.
    panel = panel.child(
        close_button(state, confirm.focus == ConfirmFocus::Close).absolute(panel_w - 64.0, -16.0),
    );
    if details.emoji_open {
        let left = inner_w - 252.0 + 4.0;
        panel = panel.child(
            emoji_popover(state, &details.color, inner_w)
                .absolute(left, name_top + NAME_H + SPACE_XS),
        );
    }
    modal_frame(
        "details.scrim",
        &confirm.title,
        panel,
        panel_w,
        panel_h,
        width,
        height,
        |s: &mut State| s.confirm_cancel(),
    )
}

fn add_notes_button(state: &State) -> El {
    use crate::view::widgets::controls::{Button, ButtonSpec, ButtonVariant};
    let label = tr("overlay.details.add_notes");
    let spec = ButtonSpec::new("details.add_notes", &label)
        .variant(ButtonVariant::Ghost)
        .ink(fg_text())
        .icon(AppIcon::Plus)
        .icon_size(ICON_MD)
        .height(CONTROL_COMPACT)
        .width(text_width_px(&label, FS_SMALL, true) + 8.0 + 14.0 + 6.0 + 8.0)
        .font(FS_SMALL);
    Button::new(spec)
        .on_press(|s: &mut State| s.confirm_set_focus(ConfirmFocus::Notes))
        .build(state)
}
