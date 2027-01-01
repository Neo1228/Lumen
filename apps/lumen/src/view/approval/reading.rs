//! The words of a request on an approval card. A short one is drawn whole. A long one starts
//! folded, is read part by part, and the card's Allow stays off until its end was on screen.

use crate::theme_tokens::SPACE_MD;
use std::sync::Arc;

use crate::state::approval_reading::{
    ApprovalPager, DiffPart, approval_rows, approval_text_is_long, approval_text_key,
};
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{mono_width, text_width_px};
use crate::view::theme::{FS_SMALL, edges, muted};
use crate::view::widgets::controls::{Button, ButtonSize, ButtonSpec, ButtonVariant};
use crate::view::widgets::spacer;
use lumen_i18n::Arg;
use lumen_provider::{ApprovalPreview, PreviewHunk};
use crate::view::theme::{CONTROL, LINE_H_SMALL};
use crate::view::theme::LINE_H_BODY;

/// Height of one row of request text.
pub(in crate::view) const ROW_H: f32 = LINE_H_SMALL;
/// The same in the body size, whose glyphs need more.
const BODY_ROW_H: f32 = LINE_H_BODY;

fn row_h(size: f32) -> f32 {
    if size > FS_SMALL { BODY_ROW_H } else { ROW_H }
}
/// Height of the row with "Show all" or the part controls.
pub(in crate::view) const NAV_H: f32 = CONTROL;
/// Rows of a folded request.
const FOLDED_ROWS: usize = 3;

/// The rows of a request on screen now.
pub(in crate::view) struct Excerpt {
    pub(in crate::view) rows: Vec<String>,
    pub(in crate::view) nav: Option<Nav>,
    row_h: f32,
}

/// Where the rows on screen lie in a request that does not fit at once.
pub(in crate::view) struct Nav {
    key: u64,
    /// Rows of the whole request, and the range of them shown.
    total: usize,
    from: usize,
    to: usize,
    folded: bool,
    previous: usize,
    next: usize,
    /// The part after this one is the last.
    next_is_last: bool,
    all_at_once: bool,
    /// Where the part lies, for a diff read part by part; rows are counted otherwise.
    note: Option<String>,
}

/// The diff of an approval card that folds, at the size the card has now.
pub(in crate::view) struct DiffScreen {
    pub(in crate::view) parts: Arc<[DiffPart]>,
    /// The part on screen; `None` while the card shows its short form.
    pub(in crate::view) part: Option<usize>,
    /// The "Show all" row, or the row that moves between parts.
    pub(in crate::view) nav: Excerpt,
    /// Diff lines the short form draws.
    pub(in crate::view) glance: usize,
}

/// The room a card has for a diff.
pub(in crate::view) struct DiffRoom<'a> {
    /// Diff lines of the short form, and rows of one part.
    pub(in crate::view) glance: usize,
    pub(in crate::view) rows: usize,
    pub(in crate::view) width: usize,
    /// Columns a line of a hunk has, and those of a file's path.
    pub(in crate::view) cells: &'a dyn Fn(&PreviewHunk) -> usize,
    pub(in crate::view) path_cells: usize,
}

/// The diff `preview` of request `id` as a card folds it, lines wrapped to its room. `None` when
/// the card draws it whole.
pub(in crate::view) fn diff_screen(
    state: &State,
    id: u64,
    preview: &ApprovalPreview,
    room: &DiffRoom<'_>,
) -> Option<DiffScreen> {
    let &DiffRoom {
        glance,
        rows,
        width,
        cells,
        path_cells,
    } = room;
    let (key, _) = state.approval_diff_key(id, preview);
    let at = state.approval_part(key);
    if at.is_none() && !state.approval_folds(id) {
        return None;
    }
    let parts = state.approval_parts(id, preview, (width, rows), cells, path_cells);
    let total = parts.len();
    // The part holding the offset, so a narrower or wider card never skips any of the diff.
    let part = at.map(|at| parts.iter().rposition(|part| part.at <= at).unwrap_or(0));
    let from = part.unwrap_or(0);
    let start_of = |index: usize| parts.get(index).map_or(0, |part| part.at);
    let note = part.and_then(|index| parts.get(index)).map(|shown| {
        tr_args(
            "surfaces.approval.parts_shown",
            &[
                ("part", Arg::Usize(from + 1)),
                ("parts", Arg::Usize(total)),
                ("file", Arg::Usize(shown.file + 1)),
                ("files", Arg::Usize(preview.files.len())),
            ],
        )
    });
    let nav = Nav {
        key,
        // The short form counts nothing.
        total: if part.is_some() { total } else { 0 },
        from,
        to: from + 1,
        folded: part.is_none(),
        previous: start_of(from.saturating_sub(1)),
        next: start_of(from + 1),
        next_is_last: from + 2 >= total,
        all_at_once: total <= 1,
        note,
    };
    Some(DiffScreen {
        part,
        nav: Excerpt {
            rows: Vec::new(),
            nav: Some(nav),
            row_h: ROW_H,
        },
        parts,
        glance,
    })
}

/// Columns of the mono face of `size` that fit `width`.
fn cells(size: f32, width: f32) -> usize {
    (width / mono_width("0", size).max(1.0)).floor().max(8.0) as usize
}

/// What of `text` a card `width` wide draws, in the mono face of `size`.
pub(in crate::view) fn excerpt(state: &State, text: &str, size: f32, width: f32) -> Excerpt {
    excerpt_within(state, text, size, width, state.approval_rows_at_once())
}

/// [`excerpt`] with at most `at_once` rows of a long request on screen.
pub(in crate::view) fn excerpt_within(
    state: &State,
    text: &str,
    size: f32,
    width: f32,
    at_once: usize,
) -> Excerpt {
    let rows = approval_rows(text, cells(size, width));
    let total = rows.len();
    let key = approval_text_key(text);
    let part = state.approval_part(key);
    if part.is_none() && !approval_text_is_long(text) {
        return Excerpt {
            rows: rows.into_iter().map(|(_, row)| row).collect(),
            nav: None,
            row_h: row_h(size),
        };
    }
    let (from, shown) = match part {
        // The row holding the offset, so a narrower or wider card never skips any words.
        Some(at) => (
            rows.iter()
                .rposition(|(start, _)| *start <= at)
                .unwrap_or(0),
            at_once,
        ),
        None => (0, FOLDED_ROWS),
    };
    let to = (from + shown).min(total);
    let start_of = |row: usize| rows.get(row).map_or(0, |(start, _)| *start);
    let nav = Nav {
        key,
        total,
        from,
        to,
        folded: part.is_none(),
        previous: start_of(from.saturating_sub(at_once)),
        next: start_of(to),
        next_is_last: to + at_once >= total,
        all_at_once: total <= at_once,
        note: None,
    };
    Excerpt {
        rows: rows[from..to].iter().map(|(_, row)| row.clone()).collect(),
        nav: Some(nav),
        row_h: row_h(size),
    }
}

impl Excerpt {
    pub(in crate::view) fn height(&self) -> f32 {
        self.rows.len() as f32 * self.row_h + if self.nav.is_some() { NAV_H } else { 0.0 }
    }

    /// The text rows, drawn in `ink` after `indent` px, then the controls of a long request.
    pub(in crate::view) fn elements(
        &self,
        state: &State,
        size: f32,
        ink: Color,
        indent: f32,
    ) -> Vec<El> {
        let mut out: Vec<El> = self
            .rows
            .iter()
            .map(|line| {
                let text = El::mono(line.clone(), size, ink).size(
                    Size::Fixed(mono_width(line, size) + 1.0),
                    Size::Fixed(self.row_h),
                );
                row()
                    .size(Size::Grow(1.0), Size::Fixed(self.row_h))
                    .padding(edges(indent, 0.0, 0.0, 0.0))
                    .child(text)
            })
            .collect();
        if let Some(nav) = &self.nav {
            out.push(nav.row(state, indent));
        }
        out
    }
}

fn plain_button(
    state: &State,
    key: &str,
    label: &str,
    enabled: bool,
    press: impl Fn(&mut State) + 'static,
) -> El {
    let width = (text_width_px(label, FS_SMALL, true) + 24.0).ceil();
    Button::new(
        ButtonSpec::new(key, label)
            .variant(ButtonVariant::Outline)
            .size(ButtonSize::Sm24)
            .width(width)
            .enabled(enabled),
    )
    .on_press(press)
    .build(state)
}

/// The "Show all" row alone, for a card that draws its folded form itself (a diff).
pub(in crate::view) fn show_all(state: &State, text: &str, size: f32, width: f32) -> Excerpt {
    let key = approval_text_key(text);
    let rows = approval_rows(text, cells(size, width)).len();
    Excerpt {
        rows: Vec::new(),
        nav: Some(Nav {
            key,
            total: 0,
            from: 0,
            to: 0,
            folded: true,
            previous: 0,
            next: 0,
            next_is_last: false,
            all_at_once: rows <= state.approval_rows_at_once(),
            note: None,
        }),
        row_h: row_h(size),
    }
}

impl Nav {
    fn row(&self, state: &State, indent: f32) -> El {
        let key = self.key;
        let button = |name: &str, label: String, enabled: bool, at: usize, last: bool| {
            plain_button(
                state,
                &format!("approval.read.{key:x}.{name}"),
                &label,
                enabled,
                move |s: &mut State| s.show_approval_part(key, at, last),
            )
        };
        let note = self.note.clone().unwrap_or_else(|| {
            tr_args(
                "surfaces.approval.rows_shown",
                &[
                    ("from", Arg::Usize(self.from + 1)),
                    ("to", Arg::Usize(self.to)),
                    ("total", Arg::Usize(self.total)),
                ],
            )
        });
        let mut line = row()
            .size(Size::Grow(1.0), Size::Fixed(NAV_H))
            .padding(edges(indent, 0.0, 0.0, 0.0))
            .align(Align::Center)
            .gap(SPACE_MD);
        if self.folded {
            line = line.child(button(
                "all",
                tr("surfaces.approval.show_all"),
                true,
                0,
                self.all_at_once,
            ));
        } else {
            let (back, more) = (self.from > 0, self.to < self.total);
            state.report_approval_pager(ApprovalPager {
                key,
                previous: back.then_some(self.previous),
                next: more.then_some((self.next, self.next_is_last)),
            });
            // Both stay where they are on every part: a second click on "Next part" must
            // never go back.
            line = line
                .child(button(
                    "previous",
                    tr("surfaces.approval.part_previous"),
                    back,
                    self.previous,
                    false,
                ))
                .child(button(
                    "next",
                    tr("surfaces.approval.part_next"),
                    more,
                    self.next,
                    self.next_is_last,
                ));
            if !more {
                line = line.child(plain_button(
                    state,
                    &format!("approval.read.{key:x}.less"),
                    &tr("surfaces.approval.show_less"),
                    true,
                    move |s: &mut State| s.fold_approval(key),
                ));
            }
        }
        if self.total == 0 {
            return line;
        }
        line.child(spacer()).child(
            El::text(note, FS_SMALL, muted())
                .fit_content()
                .height(Size::Fixed(ROW_H)),
        )
    }
}

#[cfg(test)]
mod tests {
    use lumen_common::testutil::TestDir;
    use lumen_framework::{Env, Runtime};

    use super::*;
    use crate::view::view;

    const SIZE: (f32, f32) = (1000.0, 700.0);

    fn click(runtime: &mut Runtime<State>, key: &str) {
        let needle = format!("key={key} ");
        let line = runtime
            .tree_text()
            .lines()
            .find(|line| line.contains(&needle))
            .unwrap_or_else(|| panic!("no {key}: {}", runtime.tree_text()))
            .to_owned();
        // `[x,y wxh]`
        let numbers: Vec<f32> = line[line.find('[').unwrap_or(0) + 1..line.find(']').unwrap_or(0)]
            .split([' ', ',', 'x'])
            .filter_map(|part| part.parse().ok())
            .collect();
        let (x, y) = (numbers[0] + numbers[2] * 0.5, numbers[1] + numbers[3] * 0.5);
        runtime.pointer_move(x, y);
        runtime.pointer_down(x, y);
        runtime.pointer_up(x, y);
        runtime.frame(0.0);
    }

    #[test]
    fn a_long_command_cannot_be_approved_before_its_approval_card_showed_all_of_it() {
        let dir = TestDir::with_prefix("lumen-view-approval-reading", "long");
        let mut state = State::new_with_data_dir(dir.to_path_buf());
        assert!(state.apply_scene("approval"));
        let mut command = (0..60)
            .map(|n| format!("echo step {n}\n"))
            .collect::<String>();
        command.push_str("rm -rf ~/precious");
        state.set_waiting_command(&command);
        let id = state.pending_approvals()[0].id;
        state.handle_resize(SIZE.0, SIZE.1);
        lumen_framework::install_renderer_measure();
        let mut runtime = Runtime::new(state, view, SIZE, Env::default());
        runtime.frame(0.0);
        assert!(!runtime.tree_text().contains("rm -rf ~/precious"));
        let allow = format!("approval.approve.{id}");
        click(&mut runtime, &allow);
        assert_eq!(runtime.state().pending_approvals().len(), 1, "Allow is off");

        let key = approval_text_key(&command);
        click(&mut runtime, &format!("approval.read.{key:x}.all"));
        let next = format!("approval.read.{key:x}.next");
        for _ in 0..30 {
            if !usable(&runtime, &next) {
                break;
            }
            click(&mut runtime, &allow);
            assert_eq!(
                runtime.state().pending_approvals().len(),
                1,
                "not at the end"
            );
            click(&mut runtime, &next);
        }
        assert!(runtime.tree_text().contains("rm -rf ~/precious"));

        click(&mut runtime, &allow);

        assert!(runtime.state().pending_approvals().is_empty());
    }

    fn line_of(runtime: &Runtime<State>, key: &str) -> Option<String> {
        let needle = format!("key={key} ");
        runtime
            .tree_text()
            .lines()
            .find(|line| line.contains(&needle))
            .map(str::to_owned)
    }

    /// The button `key` is drawn and takes a press; a disabled one does not.
    fn usable(runtime: &Runtime<State>, key: &str) -> bool {
        line_of(runtime, key).is_some_and(|line| line.contains("on_press"))
    }

    #[test]
    fn a_diff_over_the_cap_is_paged_hunk_by_hunk_and_then_allowed() {
        let dir = TestDir::with_prefix("lumen-view-approval-reading", "pages");
        let mut state = State::new_with_data_dir(dir.to_path_buf());
        assert!(state.apply_scene("approval"));
        let before: String = (0..600).map(|n| format!("line {n}\n")).collect();
        let added: String = (0..900).map(|n| format!("added {n}\n")).collect();
        let after = before
            .replace("line 5\n", "five\n")
            .replace("line 500\n", &(added + "the last added line\n"));
        state.set_waiting_change("big.txt", Some(&before), &after);
        let id = state.pending_approvals()[0].id;
        state.handle_resize(SIZE.0, SIZE.1);
        lumen_framework::install_renderer_measure();
        let mut runtime = Runtime::new(state, view, SIZE, Env::default());
        runtime.frame(0.0);
        let allow = format!("approval.approve.{id}");
        click(&mut runtime, &allow);
        assert_eq!(runtime.state().pending_approvals().len(), 1, "Allow is off");

        let item = runtime.state().pending_approvals().remove(0);
        let diff = item.diff().expect("diff");
        let (key, _) = runtime.state().approval_diff_key(id, diff);
        let second = diff.files[0].hunks[1].id.clone();
        click(&mut runtime, &format!("approval.read.{key:x}.all"));
        click(&mut runtime, &format!("approval.parts.{id}"));
        assert!(
            line_of(&runtime, &format!("approval.hunk.{id}.f0.h0.skip")).is_some(),
            "the hunk being read keeps its answers"
        );
        let next = format!("approval.read.{key:x}.next");
        let mut pages = 1;
        while usable(&runtime, &next) {
            click(&mut runtime, &allow);
            assert_eq!(runtime.state().pending_approvals().len(), 1, "page {pages}");
            click(&mut runtime, &next);
            pages += 1;
            assert!(pages < 500, "the last page is reached");
        }
        assert!(pages > 20, "{pages}");
        assert!(
            runtime.tree_text().contains("the last added line"),
            "the end of the change is on screen"
        );
        click(&mut runtime, &format!("approval.hunk.{id}.{second}.skip"));
        assert!(runtime.state().approval_hunk_denied(id, &second));
        click(&mut runtime, &allow);
        assert!(runtime.state().pending_approvals().is_empty());
    }

    #[test]
    fn a_file_that_cannot_be_drawn_is_described_and_allowed_only_by_name() {
        for (scene, name, said) in [
            ("approval-binary", "lumen-mark.png", "image/png"),
            ("approval-oversize", "transcript_export.jsonl", "8 MiB"),
        ] {
            let dir = TestDir::with_prefix("lumen-view-approval-reading", scene);
            let mut state = State::new_with_data_dir(dir.to_path_buf());
            assert!(state.apply_scene(scene));
            let id = state.pending_approvals()[0].id;
            state.handle_resize(SIZE.0, SIZE.1);
            lumen_framework::install_renderer_measure();
            let mut runtime = Runtime::new(state, view, SIZE, Env::default());
            runtime.frame(0.0);
            let drawn = runtime.tree_text();
            assert!(drawn.contains(said), "{scene}: {drawn}");
            assert!(drawn.contains("SHA-256"), "{scene}: {drawn}");
            assert!(
                line_of(&runtime, &format!("approval.approve.{id}")).is_none(),
                "no plain Allow: {drawn}"
            );
            assert!(line_of(&runtime, &format!("approval.open.{id}.0")).is_some());
            let named = format!("approval.unseen.{id}");
            let button = line_of(&runtime, &named).expect("the named answer");
            assert!(button.contains(name), "{button}");

            click(&mut runtime, &named);

            assert!(runtime.state().pending_approvals().is_empty(), "{scene}");
        }
    }
}
