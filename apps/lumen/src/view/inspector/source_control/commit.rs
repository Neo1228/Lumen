//! The commit message field, button and status line.

use super::*;
use crate::view::theme::{
    CONTROL_COMPACT, CONTROL_INNER, FS_CAPTION, ICON_MD, ICON_SM, LINE_H_SMALL, RADIUS_MD,
    RADIUS_SM, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XS, dim, disabled, edges, fg_text, over,
};

pub(super) fn status_line(state: &State, inner: f32) -> El {
    let snapshot = state.scm_snapshot();
    let mut line = row()
        .size(Size::Fixed(inner), Size::Fixed(CONTROL_INNER))
        .align(Align::Center)
        .gap(SPACE_SM);
    if let Some(operation) = snapshot.and_then(|s| s.operation) {
        return line
            .child(El::icon(
                glyphs::WARNING,
                ICON_SM,
                git_color(ScmKind::Modified),
            ))
            .child(
                El::text(
                    lumen_i18n::tr_source(operation),
                    FS_CAPTION,
                    git_color(ScmKind::Modified),
                )
                .medium()
                .size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL)),
            );
    }
    let compare = state.scm().compare();
    match compare {
        Some(c) if c.error.is_some() => {
            let shown = fit_text(
                &tr("scm.compare_unavailable"),
                FS_CAPTION,
                inner - 28.0,
                false,
            );
            let shown_w = text_width(&shown, FS_CAPTION, false) + 1.0;
            line = line.child(
                El::text(shown, FS_CAPTION, muted())
                    .size(Size::Fixed(shown_w), Size::Fixed(LINE_H_SMALL)),
            );
            let hovered = is_hovered(state, "scm.compare.retry");
            line = line
                .child(spacer())
                .child(crate::view::widgets::controls::icon_button(
                    state,
                    IconButtonSpec::new(
                        "scm.compare.retry",
                        &tr("scm.retry"),
                        icons::svg(AppIcon::Refresh),
                    )
                    .chip(20.0)
                    .icon_size(ICON_SM)
                    .ink(muted())
                    .fill(if hovered {
                        t().selected
                    } else {
                        Color::TRANSPARENT
                    })
                    .radius(RADIUS_SM),
                    |s: &mut State| s.scm_refresh_now(),
                ));
            return line;
        }
        Some(c) if c.ahead == 0 && c.behind == 0 => {}
        Some(c) => {
            let mut stats: Vec<String> = Vec::with_capacity(2);
            if c.ahead > 0 {
                stats.push(["\u{2191}", c.ahead.to_string().as_str()].concat());
            }
            if c.behind > 0 {
                stats.push(["\u{2193}", c.behind.to_string().as_str()].concat());
            }
            for stat in &stats {
                let w = text_width(stat, FS_CAPTION, false).ceil() + 2.0;
                line = line.child(
                    El::text(stat.clone(), FS_CAPTION, muted())
                        .size(Size::Fixed(w), Size::Fixed(LINE_H_SMALL)),
                );
            }
        }
        None if snapshot.is_some_and(|s| !s.has_commits) => {
            let text = tr("scm.no_commits");
            let w = text_width(&text, FS_CAPTION, false) + 1.0;
            line = line.child(
                El::text(text, FS_CAPTION, muted()).size(Size::Fixed(w), Size::Fixed(LINE_H_SMALL)),
            );
        }
        None => {}
    }
    // Right edge: line totals of the working tree (`+added −removed`).
    let (added, removed) = snapshot.map_or((0u32, 0u32), |s| {
        s.entries
            .iter()
            .filter_map(|e| e.counts)
            .fold((0, 0), |(a, r), (x, y)| (a + x, r + y))
    });
    if added > 0 || removed > 0 {
        let plus = format!("+{added}");
        let minus = ["\u{2212}", removed.to_string().as_str()].concat();
        let plus_w = text_width(&plus, FS_CAPTION, false) + 1.0;
        let minus_w = text_width(&minus, FS_CAPTION, false) + 1.0;
        line = line
            .child(spacer())
            .child(
                El::text(plus, FS_CAPTION, git_color(ScmKind::Added))
                    .size(Size::Fixed(plus_w), Size::Fixed(LINE_H_SMALL)),
            )
            .child(
                El::text(minus, FS_CAPTION, git_color(ScmKind::Deleted))
                    .size(Size::Fixed(minus_w), Size::Fixed(LINE_H_SMALL)),
            );
    }
    line
}

/// y of the commit button row inside the commit block.
pub(super) fn commit_button_y(state: &State, width: f32) -> f32 {
    SPACE_MD + field_height(field_rows(state, ScmField::Message, width - 24.0, 8), 56.0) + SPACE_MD
}

/// Every action that can be pressed is filled, so that none looks like a disabled one; Cancel
/// stays an outline because it stops work.
fn primary_is_filled(blocked: bool, kind: PrimaryKind) -> bool {
    !blocked && kind != PrimaryKind::Cancel
}

/// The commit box, its button row and the notices under it. Returns the element and its height.
pub(super) fn commit_block(state: &State, width: f32) -> (El, f32) {
    let inner = (width - 24.0).max(80.0);
    let (field, rows) = scm_text_field_rows(
        state,
        ScmField::Message,
        inner,
        56.0,
        8,
        &if state.scm().amending_flag() {
            tr("scm.amend_message")
        } else {
            tr("scm.message")
        },
        &tr("scm.commit_message"),
    );
    let field_h = field_height(rows, 56.0);
    state.report_scm_field_rect(ScmField::Message, 12.0, BRANCH_H + SPACE_MD, inner, field_h);
    let pending_ai = state.scm().ai_commit_pending();
    let ai_label = if pending_ai {
        tr("scm.drafting_short")
    } else {
        tr("scm.ai_commit")
    };
    let ai_hover = is_hovered(state, "scm.ai-commit") && !pending_ai;
    // The draft-with-AI action sits top right (20x20) in the message box it fills.
    let ai_button = crate::view::widgets::hit_target(
        crate::view::widgets::press::Pressable::new(
            "scm.ai-commit",
            if pending_ai {
                ai_label
            } else {
                tr("scm.generate_commit_short")
            },
        )
        .build(row().absolute(inner - 28.0, 4.0), |s: &mut State| {
            s.scm_ai_commit()
        }),
        row()
            .size(Size::Fixed(CONTROL_INNER), Size::Fixed(CONTROL_INNER))
            .fill(if ai_hover {
                mix_alpha(t().wash, 60.0, t().wash.a)
            } else {
                Color::TRANSPARENT
            })
            .radius(RADIUS_SM)
            .center()
            .child(El::icon(
                icons::svg(AppIcon::Sparkles),
                ICON_MD,
                if pending_ai { dim() } else { muted() },
            )),
    );
    let field = col()
        .size(Size::Fixed(inner), Size::Fixed(field_h))
        .child(field)
        .children(
            state
                .settings_ui()
                .workflow()
                .source_control_ai_enabled
                .then_some(ai_button),
        );
    let primary = state.scm_primary();
    let blocked = primary.disabled;
    let strong = primary_is_filled(blocked, primary.kind);
    let label_color = if blocked {
        disabled(muted())
    } else if strong {
        t().on_accent
    } else {
        fg_text()
    };
    let hovered = is_hovered(state, "scm.primary");
    let chevron_hovered = is_hovered(state, "scm.chevron");
    let chevron_w = 28.0;
    let primary_w = inner - chevron_w - 1.0;

    let glyph = match primary.kind {
        PrimaryKind::Commit | PrimaryKind::Amend => Some(icons::svg(AppIcon::Check)),
        PrimaryKind::Stage => Some(icons::svg(AppIcon::Plus)),
        PrimaryKind::Push => Some(icons::svg(AppIcon::ArrowUp)),
        PrimaryKind::Sync => Some(glyphs::SYNC),
        PrimaryKind::Publish => Some(glyphs::PUBLISH),
        PrimaryKind::Pull | PrimaryKind::Cancel => None,
    };
    let label = fit_text(
        &primary.label,
        FS_CAPTION,
        (primary_w - 36.0).max(30.0),
        true,
    );
    let label_w = text_width(&label, FS_CAPTION, true) + 1.0;
    let has_glyph = glyph.is_some() && !primary.spinning;
    let mut label_row = row().gap(SPACE_XS).align(Align::Center).size(
        Size::Fixed(label_w + if has_glyph { 18.0 } else { 0.0 }),
        Size::Fixed(16.0),
    );
    if let Some(glyph) = glyph.filter(|_| !primary.spinning) {
        label_row = label_row.child(El::icon(glyph, ICON_MD, label_color));
    }
    label_row = label_row.child(
        El::text(label, FS_CAPTION, label_color)
            .medium()
            .size(Size::Fixed(label_w), Size::Fixed(LINE_H_SMALL)),
    );
    let button_fill = super::super::source_control_field::field_fill();
    let button_border = if t().dark {
        over(t().border_raised, button_fill)
    } else {
        t().border
    };
    let hover_fill = if strong {
        mix_alpha(t().on_accent, 10.0, 255)
    } else {
        mix_alpha(t().wash, 50.0, t().wash.a)
    };
    let chrome_fill = if strong {
        t().accent
    } else if t().dark {
        button_fill
    } else {
        t().surface
    };
    let buttons = row()
        .size(Size::Fixed(inner), Size::Fixed(CONTROL_COMPACT))
        .fill(chrome_fill)
        .radius(RADIUS_MD)
        .clip_rounded()
        .child(
            crate::view::widgets::press::Pressable::new("scm.primary", primary.label)
                .rest(if hovered && !blocked {
                    hover_fill
                } else {
                    Color::TRANSPARENT
                })
                .build(
                    row()
                        .size(Size::Fixed(primary_w), Size::Fixed(CONTROL_COMPACT))
                        .center()
                        .child(label_row),
                    |s: &mut State| s.scm_primary_press(),
                ),
        )
        .child(
            row()
                .size(Size::Fixed(1.0), Size::Fixed(CONTROL_COMPACT))
                .fill(button_border),
        )
        .child(
            crate::view::widgets::press::Pressable::new("scm.chevron", tr("scm.more_actions"))
                .rest(if chevron_hovered {
                    hover_fill
                } else {
                    Color::TRANSPARENT
                })
                .build(
                    row()
                        .size(Size::Fixed(chevron_w), Size::Fixed(CONTROL_COMPACT))
                        .center()
                        .child(El::icon(
                            icons::svg(AppIcon::ChevronDown),
                            ICON_MD,
                            label_color,
                        )),
                    |s: &mut State| s.scm_toggle_menu(ScmMenu::Commit),
                ),
        )
        // The outline sits above the segments so their 24px hit areas keep the full height.
        .child(
            row()
                .size(Size::Fixed(inner), Size::Fixed(CONTROL_COMPACT))
                .border(button_border, 1.0)
                .radius(RADIUS_MD)
                .absolute(0.0, 0.0),
        );
    let mut block = col()
        .size(Size::Fixed(width), Size::Auto)
        .padding(edges(SPACE_LG, SPACE_MD, SPACE_LG, SPACE_MD))
        .gap(0.0)
        .child(field)
        .child(row().size(Size::Fixed(inner), Size::Fixed(SPACE_MD)))
        .child(buttons);
    let mut height = 3.0 * SPACE_MD + field_h + CONTROL_COMPACT;
    if let Some(notice) = state.scm().notice() {
        let color = match notice.kind {
            NoticeKind::Error => t().danger,
            NoticeKind::Info => muted(),
        };
        // The dismiss button stands 6px in, in one column with the recovery card's.
        let text_w = inner - 28.0;
        let lines: Vec<String> = wrap_to_width(&notice.text, FS_CAPTION, text_w, false)
            .into_iter()
            .take(6)
            .collect();
        let notice_h = lines.len() as f32 * LINE_H_SMALL;
        let mut text = col().size(Size::Fixed(text_w), Size::Fixed(notice_h));
        for line in lines {
            text = text.child(
                El::text(line, FS_CAPTION, color).size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL)),
            );
        }
        // The dismiss target is 24px tall, so a one-line notice keeps that much room.
        let row_h = notice_h.max(24.0);
        block = block.child(row().size(Size::Fixed(inner), Size::Fixed(4.0)));
        block = block.child(
            row()
                .size(Size::Fixed(inner), Size::Fixed(row_h))
                .gap(SPACE_XS)
                .child(text)
                .child(
                    glyph_button_small(
                        state,
                        "scm.notice.dismiss",
                        icons::svg(AppIcon::Close),
                        &tr("scm.dismiss"),
                    )
                    .on_press(|s: &mut State| s.scm_dismiss_notice()),
                ),
        );
        height += row_h + 4.0;
    }
    if let Some((card, h)) = super::super::source_control_bulk::recovery_card(state, inner) {
        block = block
            .child(row().size(Size::Fixed(inner), Size::Fixed(4.0)))
            .child(card);
        height += h + 4.0;
    }
    if let Some((card, h)) = super::super::source_control_bulk::operation_banner(state, inner) {
        block = block
            .child(row().size(Size::Fixed(inner), Size::Fixed(4.0)))
            .child(card);
        height += h + 4.0;
    }
    (block.size(Size::Fixed(width), Size::Fixed(height)), height)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_action_that_can_be_pressed_is_filled() {
        for kind in [
            PrimaryKind::Commit,
            PrimaryKind::Amend,
            PrimaryKind::Stage,
            PrimaryKind::Push,
            PrimaryKind::Pull,
            PrimaryKind::Sync,
            PrimaryKind::Publish,
        ] {
            assert!(primary_is_filled(false, kind), "{kind:?}");
            assert!(!primary_is_filled(true, kind), "{kind:?}");
        }
        assert!(!primary_is_filled(false, PrimaryKind::Cancel));
    }
}
