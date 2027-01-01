//! Line selection, review note cards and the note draft of the diff rows.

use super::*;
use crate::view::theme::ICON_SM;
use crate::view::theme::{SPACE_2XS, SPACE_MD, SPACE_SM, SPACE_XS};
use crate::view::theme::{FS_CAPTION};
use crate::view::theme::{CONTROL_COMPACT, LINE_H_SMALL};
use crate::view::theme::FS_SMALL;

impl Ctx<'_> {
    /// Whether `line` lies inside the range of a saved note.
    pub(super) fn in_note_range(&self, line: usize) -> bool {
        let Some(code) = self.diff.lines.get(line) else {
            return false;
        };
        self.notes.iter().any(|n| {
            n.is_range()
                && match n.side {
                    NoteSide::Old => {
                        code.kind == LineKind::Removed
                            && code.old.is_some_and(|o| o >= n.line && o <= n.end)
                    }
                    NoteSide::New => {
                        code.kind != LineKind::Removed
                            && code.new.is_some_and(|o| o >= n.line && o <= n.end)
                    }
                }
        })
    }

    pub(super) fn selection_bar(&self, line: usize, height: f32) -> Option<El> {
        let ranged = self.diff.in_draft_range(line) || self.in_note_range(line);
        let cursor = self.selected(line);
        (cursor || ranged).then(|| {
            let bar = row()
                .size(Size::Fixed(2.0), Size::Fixed(height))
                .fill(if cursor {
                    t().ring
                } else {
                    mix_alpha(t().accent, 70.0, 255)
                });
            // The cursor tints its whole row; a bar alone reads as a stray mark.
            let mut mark = row().size(Size::Fixed(self.width), Size::Fixed(height));
            if cursor {
                mark = mark.fill(fg_u8(crate::view::theme::ALPHA_HOVER));
            }
            mark.child(bar).absolute(0.0, 0.0)
        })
    }

    /// The place text of a note or draft: one line, or a range of lines.
    pub(super) fn place_text(&self, side: NoteSide, first: u32, last: u32, draft: bool) -> String {
        let range = last > first;
        let id = match (draft, side, range) {
            (true, NoteSide::Old, false) => "inspector.diff.draft_old",
            (true, NoteSide::New, false) => "inspector.diff.draft_new",
            (false, NoteSide::Old, false) => "inspector.diff.note_old",
            (false, NoteSide::New, false) => "inspector.diff.note_new",
            (true, NoteSide::Old, true) => "inspector.diff.draft_range_old",
            (true, NoteSide::New, true) => "inspector.diff.draft_range_new",
            (false, NoteSide::Old, true) => "inspector.diff.note_range_old",
            (false, NoteSide::New, true) => "inspector.diff.note_range_new",
        };
        if range {
            tr_args(
                id,
                &[
                    ("a", Arg::Usize(first as usize)),
                    ("b", Arg::Usize(last as usize)),
                ],
            )
        } else {
            tr_args(id, &[("n", Arg::Usize(first as usize))])
        }
    }

    /// The quoted code of a range note: a muted block with a left rule, one mono line per line.
    pub(super) fn quote_block(&self, quote: &str, inner: f32) -> Option<El> {
        let lines: Vec<&str> = quote.lines().collect();
        if lines.is_empty() {
            return None;
        }
        let budget = (inner - 14.0).max(40.0);
        let cols = (budget / mono_width("0", FS_CAPTION).max(1.0)).floor().max(4.0) as usize;
        let height = lines.len() as f32 * QUOTE_LINE_H;
        let mut block = col().size(Size::Fixed(budget), Size::Fixed(height));
        for line in lines {
            let shown: String = if line.chars().count() > cols {
                let mut cut: String = line.chars().take(cols.saturating_sub(1)).collect();
                cut.push('…');
                cut
            } else {
                line.to_owned()
            };
            block = block.child(
                El::mono(shown, FS_CAPTION, muted()).size(Size::Fixed(budget), Size::Fixed(QUOTE_LINE_H)),
            );
        }
        Some(
            row()
                .size(Size::Fixed(inner), Size::Fixed(height))
                .gap(SPACE_SM)
                .child(
                    row()
                        .size(Size::Fixed(2.0), Size::Fixed(height))
                        .fill(mix_alpha(t().text_muted, 60.0, 255)),
                )
                .child(block),
        )
    }

    pub(super) fn card_shell(&self, height: f32) -> El {
        col()
            .size(Size::Fixed(self.width - 16.0), Size::Fixed(height))
            .fill(mix_alpha(t().text_muted, 10.0, 255))
            .border(over(t().border, inspector_surface()), 1.0)
            .radius(RADIUS_MD)
            .padding(edges(SPACE_MD, SPACE_XS, SPACE_MD, SPACE_XS))
    }

    pub(super) fn note_card(&self, index: usize) -> El {
        let Some(note) = self.notes.get(index) else {
            return row().size(Size::Fixed(self.width), Size::Fixed(NOTE_H));
        };
        let id = note.id;
        let mut place = self.place_text(note.side, note.line, note.last_line(), false);
        if note.sent {
            place.push_str(&tr("inspector.diff.note_sent"));
        }
        let first = note.body.lines().next().unwrap_or("");
        let body = fit_text(first, FS_SMALL, self.width - 16.0 - 16.0 - 8.0, false);
        let del_key = format!("scm.diff.note.{id}|note-delete");
        let extra = self.diff.note_extra.get(index).copied().unwrap_or(0.0);
        let quote = self.quote_block(&note.quote, self.width - 16.0 - 16.0);
        let mut card = self.card_shell(NOTE_H - 8.0 + extra).gap(SPACE_2XS).child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(CONTROL_COMPACT))
                .align(Align::Center)
                .child(
                    El::text(place, FS_CAPTION, muted())
                        .size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL)),
                )
                .child(
                    glyph_button(
                        self.state,
                        &format!("scm.diff.note.{id}|note-resolve"),
                        icons::svg(AppIcon::CircleCheck),
                        &tr(if note.resolved {
                            "git.review_note.reopen"
                        } else {
                            "git.review_note.resolve"
                        }),
                        ICON_SM,
                        if note.resolved { green() } else { muted() },
                    )
                    .size(Size::Fixed(CONTROL_COMPACT), Size::Fixed(CONTROL_COMPACT))
                    .on_press(move |s: &mut State| s.note_toggle_resolved(id)),
                )
                .child(
                    glyph_button(
                        self.state,
                        &format!("scm.diff.note.{id}|note-edit"),
                        glyphs::PENCIL,
                        &tr("inspector.diff.edit_note"),
                        ICON_SM,
                        muted(),
                    )
                    .size(Size::Fixed(CONTROL_COMPACT), Size::Fixed(CONTROL_COMPACT))
                    .on_press(move |s: &mut State| s.note_edit(id)),
                )
                .child(
                    glyph_button(
                        self.state,
                        &del_key,
                        glyphs::TRASH,
                        &tr("inspector.diff.delete_note"),
                        ICON_SM,
                        muted(),
                    )
                    .size(Size::Fixed(CONTROL_COMPACT), Size::Fixed(CONTROL_COMPACT))
                    .on_press(move |s: &mut State| s.note_delete(id)),
                ),
        );
        if let Some(quote) = quote {
            card = card
                .child(quote)
                .child(row().size(Size::Fixed(1.0), Size::Fixed(4.0)));
        }
        card = card.child(
            El::text(body, FS_SMALL, fg_text()).size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL)),
        );
        row()
            .size(Size::Fixed(self.width), Size::Fixed(NOTE_H + extra))
            .padding(edges(SPACE_MD, SPACE_XS, SPACE_MD, SPACE_XS))
            .child(card)
    }

    pub(super) fn draft_card(&self) -> El {
        let Some(draft) = self.diff.draft else {
            return row().size(Size::Fixed(self.width), Size::Fixed(DRAFT_H));
        };
        let place = self.place_text(draft.side, draft.number, draft.end_number, true);
        let inner = self.width - 16.0 - 16.0;
        let quote_text = self.diff.range_quote(draft.side, draft.from, draft.line);
        let extra = self.diff.draft_extra;
        let quote = self.quote_block(&quote_text, inner);
        let empty = self
            .state
            .scm_field(ScmField::Note)
            .text()
            .trim()
            .is_empty();
        let add_label = if draft.edit.is_some() {
            tr("inspector.diff.save_note")
        } else {
            tr("inspector.diff.add_note")
        };
        let add_hover = is_hovered(self.state, "scm.note.add") && !empty;
        let cancel_hover = is_hovered(self.state, "scm.note.cancel");
        let mut card = self.card_shell(DRAFT_H - 8.0 + extra).gap(SPACE_XS).child(
            El::text(place, FS_CAPTION, muted()).size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL)),
        );
        if let Some(quote) = quote {
            card = card.child(quote);
        }
        let card = card
            .child(scm_text_field(
                self.state,
                ScmField::Note,
                inner,
                46.0,
                2,
                &tr("inspector.diff.note_placeholder"),
                &tr("inspector.diff.note_review"),
            ))
            .child(
                row()
                    .size(Size::Grow(1.0), Size::Fixed(CONTROL_COMPACT))
                    .gap(SPACE_SM)
                    .justify(Justify::End)
                    .align(Align::Center)
                    .child(
                        crate::view::widgets::press::Pressable::new(
                            "scm.note.cancel",
                            tr("inspector.diff.cancel"),
                        )
                        .rest(if cancel_hover {
                            t().selected
                        } else {
                            Color::TRANSPARENT
                        })
                        .build(
                            row()
                                .size(Size::Fixed(56.0), Size::Fixed(CONTROL_COMPACT))
                                .radius(RADIUS_MD)
                                .center()
                                .child(
                                    El::text(tr("inspector.diff.cancel"), FS_CAPTION, muted())
                                        .medium()
                                        .fit_content(),
                                ),
                            |s: &mut State| s.note_cancel(),
                        ),
                    )
                    .child(
                        crate::view::widgets::press::Pressable::new(
                            "scm.note.add",
                            add_label.clone(),
                        )
                        .rest(if empty {
                            mix_alpha(t().accent, 40.0, 255)
                        } else if add_hover {
                            mix_alpha(t().accent, 90.0, 255)
                        } else {
                            t().accent
                        })
                        .build(
                            row()
                                .size(Size::Fixed(68.0), Size::Fixed(CONTROL_COMPACT))
                                .radius(RADIUS_MD)
                                .center()
                                .child(
                                    El::text(add_label, FS_CAPTION, t().on_accent)
                                        .medium()
                                        .fit_content(),
                                ),
                            |s: &mut State| s.note_submit(),
                        ),
                    ),
            );
        row()
            .size(Size::Fixed(self.width), Size::Fixed(DRAFT_H + extra))
            .padding(edges(SPACE_MD, SPACE_XS, SPACE_MD, SPACE_XS))
            .child(card)
    }
}
