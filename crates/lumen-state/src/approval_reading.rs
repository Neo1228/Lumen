//! No answer allows what was never on screen. A request too long to take in at a glance, or one
//! a card had to cut, is read part by part before any control of this computer may allow it.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::sync::Arc;
use std::time::{Duration, Instant};

use lumen_provider::{
    ApprovalPreview, ChangeKind, ChangeKindLine, PreviewFile, PreviewHunk, PreviewLine, Unseen,
    UnseenSide, UnseenWhy,
};

use crate::State;
use crate::approvals::PendingApproval;
use crate::status::StatusMessage;
use lumen_i18n::{Arg, tr, tr_args};

/// Cells a row of a narrow card holds; length is judged by these, whatever the window.
const NARROW_CELLS: usize = 40;
/// Most narrow rows a request may take and still be drawn whole without being asked for.
const ROWS_AT_A_GLANCE: usize = 12;
/// Diff lines and files a card draws before it folds the rest.
pub const APPROVAL_PREVIEW_LINES: usize = 14;
pub const APPROVAL_PREVIEW_FILES: usize = 4;
/// Longest request text a card takes its reader through. A longer one can only be denied.
pub const APPROVAL_DETAIL_BYTES: usize = 256 * 1024;
/// How the agent backends end a text they cut before sending it.
const CUT_MARKS: [&str; 2] = ["…[truncated]", "more characters not shown]"];
/// Longest request a notice shows whole.
const NOTICE_CHARS: usize = 120;
/// Files a phone's card describes one by one when they cannot be shown.
const PHONE_UNSEEN_FILES: usize = 20;
/// Allow stays off this long after another request takes its place, so that a click aimed at
/// one request never answers the next. Chromium ignores input this long after sensitive UI
/// appears.
pub const ANSWER_SWAP_GUARD: Duration = Duration::from_millis(500);

/// Window height the card needs around the rows of a long request: chrome, header and footer.
const AROUND_ROWS_H: f32 = 280.0;

/// Where the part on screen leads, as the card drew it: PageUp and PageDown go the same ways
/// as its buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ApprovalPager {
    /// Key of the request's words.
    pub key: u64,
    /// Offset of the part before this one.
    pub previous: Option<usize>,
    /// Offset of the part after this one, and whether it is the last.
    pub next: Option<(usize, bool)>,
}

/// The preview of a card that is taller than its room, and how far it is scrolled.
#[derive(Clone, Copy, Debug, Default)]
struct CardBody {
    id: u64,
    content_h: f32,
    view_h: f32,
    offset: f32,
}

/// How far the person has read one request.
#[derive(Clone, Copy, Debug, Default)]
struct Reading {
    /// Character offset of the part on screen.
    at: usize,
    /// The last part has been on screen.
    whole: bool,
    /// Put back to the short form after reading.
    folded: bool,
}

/// What the approval cards remember about long requests, keyed by their words.
#[derive(Debug, Default)]
pub(crate) struct Readings {
    open: HashMap<u64, Reading>,
    /// Requests a card drawn now cannot show whole.
    cut: RefCell<HashSet<u64>>,
    /// Key and length of each waiting diff's whole text, by request id: a large diff is not
    /// written out again on every frame.
    diffs: RefCell<HashMap<u64, (u64, bool)>>,
    /// The parts of the diff being read, and what they were cut for.
    parts: RefCell<Option<CutParts>>,
    /// The request whose answers each place on screen holds, and until when Allow is off there.
    places: RefCell<HashMap<String, (u64, Option<Instant>)>>,
    /// Requests the person chose to allow without viewing what cannot be shown.
    acked: HashSet<u64>,
    pager: Cell<Option<ApprovalPager>>,
    body: Cell<CardBody>,
}

/// The parts of one request's diff at one width and height.
#[derive(Debug)]
struct CutParts {
    cut_for: (u64, usize, usize),
    parts: Arc<Vec<DiffPart>>,
}

/// One screenful of a diff being read: some rows of one hunk of one file.
#[derive(Debug)]
pub struct DiffPart {
    pub file: usize,
    /// `None` for a file with no hunk.
    pub hunk: Option<usize>,
    /// Offset of the part's start in the diff's text, the same at every width.
    pub at: usize,
    /// The rows of the file's path, when one line cannot hold it.
    pub path: Vec<String>,
    /// The hunk's lines, wrapped. A line's numbers are on its first row only.
    pub lines: Vec<PreviewLine>,
}

/// Every file and hunk of `preview` as parts of at most `rows` rows. `cells` is the columns a
/// line of a hunk has, `path_cells` those of a file's path. A path one line cannot hold is
/// spelled out on the first part of its file only.
#[must_use]
pub fn approval_diff_parts(
    preview: &ApprovalPreview,
    cells: &dyn Fn(&PreviewHunk) -> usize,
    path_cells: usize,
    rows: usize,
) -> Vec<DiffPart> {
    let mut parts = Vec::new();
    let mut offset = 0;
    for (index, file) in preview.files.iter().enumerate() {
        let path = approval_rows(&file.path, path_cells);
        let path: Vec<String> = if path.len() > 1 {
            path.into_iter().map(|(_, row)| row).collect()
        } else {
            Vec::new()
        };
        // The only file of a change needs no row of its own above its spelled-out path: that
        // row's height holds one more line.
        let spare = usize::from(preview.files.len() == 1 && file.unseen.is_none());
        let first_room = if path.is_empty() {
            rows.max(1)
        } else {
            (rows + spare).saturating_sub(path.len()).max(1)
        };
        let first = parts.len();
        let part = |hunk, at| DiffPart {
            file: index,
            hunk,
            at,
            path: Vec::new(),
            lines: Vec::new(),
        };
        if file.hunks.is_empty() {
            parts.push(part(None, offset));
            offset += 1;
        }
        for (number, hunk) in file.hunks.iter().enumerate() {
            let mut open = part(Some(number), offset);
            offset += 1;
            let cells = cells(hunk);
            for line in &hunk.lines {
                let text = line.text.trim_end_matches(['\n', '\r']);
                for (row, (start, shown)) in approval_rows(text, cells).into_iter().enumerate() {
                    let room = if parts.len() == first {
                        first_room
                    } else {
                        rows.max(1)
                    };
                    if open.lines.len() >= room {
                        let next = part(Some(number), offset + start);
                        parts.push(std::mem::replace(&mut open, next));
                    }
                    open.lines.push(PreviewLine {
                        kind: line.kind,
                        old: line.old.filter(|_| row == 0),
                        new: line.new.filter(|_| row == 0),
                        text: shown,
                    });
                }
                offset += lumen_core::visible::reveal(text)
                    .replace('\t', "    ")
                    .chars()
                    .count()
                    + 1;
            }
            parts.push(open);
        }
        if let Some(part) = parts.get_mut(first) {
            part.path = path;
        }
    }
    parts
}

/// What the swap guard knows a worker's request of the orchestration page by.
#[must_use]
pub fn permission_subject(run: &str, request: &str) -> u64 {
    approval_text_key(&format!("{run}/{request}"))
}

/// What a card draws of a request's words: all of them, up to [`APPROVAL_DETAIL_BYTES`].
#[must_use]
pub fn approval_shown_text(text: &str) -> &str {
    &text[..text.floor_char_boundary(APPROVAL_DETAIL_BYTES.min(text.len()))]
}

/// Why no card can show all of the request words `detail`, as the id of the reason.
fn text_unshowable(detail: &str) -> Option<&'static str> {
    if detail.len() > APPROVAL_DETAIL_BYTES {
        Some("surfaces.approval.too_long")
    } else if CUT_MARKS.iter().any(|mark| detail.ends_with(mark)) {
        Some("surfaces.approval.cut_short")
    } else {
        None
    }
}

/// Most bytes of request words and diffs in one reply to a script.
const SCRIPT_REPLY_BYTES: usize = 2 * 1024 * 1024;

/// What names everything `item` asks to have allowed.
fn request_digest(item: &PendingApproval) -> String {
    let diff = item.diff().map(approval_preview_text).unwrap_or_default();
    format!(
        "{:016x}",
        approval_text_key(&format!("{}\n{diff}", item.detail))
    )
}

/// The key of a request's words: the same text read once on any surface counts for all.
#[must_use]
pub fn approval_text_key(text: &str) -> u64 {
    lumen_core::textutil::fnv1a64(text.as_bytes())
}

/// `text` as rows of at most `cells` columns, hidden characters shown, each with the character
/// offset it starts at. Nothing is dropped, and a wide character takes two columns, so no row
/// runs past its card.
#[must_use]
pub fn approval_rows(text: &str, cells: usize) -> Vec<(usize, String)> {
    let cells = cells.max(8);
    let shown = lumen_core::visible::reveal(text).replace('\t', "    ");
    let shown = shown.strip_suffix('\n').unwrap_or(&shown);
    let mut rows = Vec::new();
    let mut offset = 0;
    for line in shown.split('\n') {
        let chars: Vec<char> = line.trim_end_matches('\r').chars().collect();
        let mut start = 0;
        loop {
            let mut used = 0;
            let mut end = start;
            while end < chars.len() {
                used += if chars[end].is_ascii() { 1 } else { 2 };
                if used > cells {
                    break;
                }
                end += 1;
            }
            if end < chars.len() {
                // Prefer to break after a space or a separator in the last third of the row.
                let earliest = start + (end - start) * 2 / 3;
                if let Some(at) = (earliest..end).rev().find(|&at| {
                    chars[at].is_whitespace() || matches!(chars[at], ',' | ')' | '}' | ';' | ']')
                }) {
                    end = at + 1;
                }
            }
            rows.push((offset + start, chars[start..end].iter().collect()));
            start = end;
            if start >= chars.len() {
                break;
            }
        }
        offset += line.chars().count() + 1;
    }
    rows
}

/// Whether `text` is too long to count as seen at a glance.
#[must_use]
pub fn approval_text_is_long(text: &str) -> bool {
    approval_rows(text, NARROW_CELLS).len() > ROWS_AT_A_GLANCE
}

/// A file edit's whole preview as diff text.
#[must_use]
pub fn approval_preview_text(preview: &ApprovalPreview) -> String {
    let mut out = String::new();
    for file in &preview.files {
        let kind = match file.kind {
            ChangeKind::Added => '+',
            ChangeKind::Modified => '~',
            ChangeKind::Deleted => '-',
        };
        let _ = writeln!(out, "{kind} {}", approval_file_name(file));
        for row in approval_unseen_rows(file) {
            let _ = writeln!(out, "# {row}");
        }
        for hunk in &file.hunks {
            let _ = writeln!(
                out,
                "@@ -{},{} +{},{} @@",
                hunk.old_start, hunk.old_count, hunk.new_start, hunk.new_count
            );
            for line in &hunk.lines {
                out.push(match line.kind {
                    ChangeKindLine::Context => ' ',
                    ChangeKindLine::Added => '+',
                    ChangeKindLine::Removed => '-',
                });
                out.push_str(line.text.trim_end_matches(['\n', '\r']));
                out.push('\n');
            }
        }
    }
    out.pop();
    out
}

/// `preview` as unified diff text of at most about `limit` bytes, and whether anything of the
/// change is missing from it.
pub(crate) fn diff_text(preview: &ApprovalPreview, limit: usize) -> Option<(String, bool)> {
    let mut out = String::new();
    let mut cut = preview.truncated;
    'files: for file in &preview.files {
        let unseen = approval_unseen_rows(file);
        if !unseen.is_empty() {
            let _ = writeln!(out, "# {}", approval_file_name(file));
            for row in unseen {
                let _ = writeln!(out, "# {row}");
            }
        }
        for hunk in &file.hunks {
            // The file name sits on the hunk line, so several files stay apart.
            let header = format!(
                "@@ -{},{} +{},{} @@ {}\n",
                hunk.old_start, hunk.old_count, hunk.new_start, hunk.new_count, file.path
            );
            out.push_str(&header);
            for line in &hunk.lines {
                if out.len() + line.text.len() > limit {
                    cut = true;
                    break 'files;
                }
                out.push(match line.kind {
                    ChangeKindLine::Context => ' ',
                    ChangeKindLine::Added => '+',
                    ChangeKindLine::Removed => '-',
                });
                out.push_str(line.text.trim_end_matches(['\n', '\r']));
                out.push('\n');
            }
        }
    }
    (!out.is_empty()).then_some((out, cut))
}

/// What a card calls `file`: its path, or words for a change no one named a file for.
#[must_use]
pub fn approval_file_name(file: &PreviewFile) -> String {
    if file.path.is_empty() {
        tr("surfaces.approval.unseen_unreported_name")
    } else {
        file.path.clone()
    }
}

/// `bytes` as a short size.
fn size_text(bytes: u64) -> String {
    #[allow(clippy::cast_precision_loss, reason = "one decimal of a size")]
    let value = bytes as f64;
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", value / 1024.0)
    } else {
        format!("{:.1} MB", value / 1024.0 / 1024.0)
    }
}

/// What a card and a terminal say of a file whose content is not all drawn: why, its type, and
/// the size and SHA-256 of what is there now and of what would be written. Empty for a file that
/// is shown whole.
#[must_use]
pub fn approval_unseen_rows(file: &PreviewFile) -> Vec<String> {
    let Some(unseen) = &file.unseen else {
        return Vec::new();
    };
    let why = match unseen.why {
        UnseenWhy::Binary => "surfaces.approval.unseen_binary",
        UnseenWhy::TooLarge => "surfaces.approval.unseen_too_large",
        UnseenWhy::Unreadable => "surfaces.approval.unseen_unreadable",
        // Nothing else is known of it.
        UnseenWhy::NotSent => return vec![tr("surfaces.approval.unseen_not_sent")],
    };
    let mut rows = vec![tr(why)];
    if !unseen.media.is_empty() {
        rows.push(tr_args(
            "surfaces.approval.unseen_type",
            &[("media", Arg::Str(&unseen.media))],
        ));
    }
    let side = |id: &'static str, side: &UnseenSide| {
        let hash = if side.sha256.is_empty() {
            tr("surfaces.approval.unseen_no_hash")
        } else {
            side.sha256.clone()
        };
        tr_args(
            id,
            &[
                ("size", Arg::Str(&size_text(side.size))),
                ("hash", Arg::Str(&hash)),
            ],
        )
    };
    if let Some(before) = &unseen.before {
        rows.push(side("surfaces.approval.unseen_before", before));
    }
    match &unseen.after {
        Some(after) => rows.push(side("surfaces.approval.unseen_after", after)),
        None if file.kind != ChangeKind::Deleted => {
            rows.push(tr("surfaces.approval.unseen_new_unknown"));
        }
        None => {}
    }
    rows
}

/// Whether a card folds part of `preview` away, whatever its width.
fn preview_is_long(preview: &ApprovalPreview) -> bool {
    let lines: usize = preview
        .files
        .iter()
        .flat_map(|file| &file.hunks)
        .map(|hunk| hunk.lines.len())
        .sum();
    lines > APPROVAL_PREVIEW_LINES || preview.files.len() > APPROVAL_PREVIEW_FILES
}

impl State {
    /// Rows of a long request shown at a time: what a little under half the window holds, and
    /// in a short window what the card's header and answers leave.
    #[must_use]
    pub fn approval_rows_at_once(&self) -> usize {
        let height = self.layout.viewport.1;
        let rows = (height * 0.4).min(height - AROUND_ROWS_H) / 16.0;
        (rows.max(0.0) as usize).clamp(3, 24)
    }

    /// The card says where its part controls lead.
    pub fn report_approval_pager(&self, pager: ApprovalPager) {
        self.chat.approval.ui.readings.pager.set(Some(pager));
    }

    /// The card of request `id` says how tall its preview is and how much of it has room.
    /// Returns how far it is scrolled.
    pub fn report_approval_body(&self, id: u64, content_h: f32, view_h: f32) -> f32 {
        let body = &self.chat.approval.ui.readings.body;
        let kept = body.get();
        let offset = if kept.id == id { kept.offset } else { 0.0 };
        let offset = offset.clamp(0.0, (content_h - view_h).max(0.0));
        body.set(CardBody {
            id,
            content_h,
            view_h,
            offset,
        });
        offset
    }

    /// Scroll the preview of the first waiting card by `by` px. False when it has nowhere to go.
    fn move_approval_body(&mut self, by: f32) -> bool {
        let body = self.chat.approval.ui.readings.body.get();
        if self
            .visible_approvals()
            .first()
            .is_none_or(|item| item.id != body.id)
        {
            return false;
        }
        let offset = (body.offset + by).clamp(0.0, (body.content_h - body.view_h).max(0.0));
        if (offset - body.offset).abs() < 0.5 {
            return false;
        }
        self.chat
            .approval
            .ui
            .readings
            .body
            .set(CardBody { offset, ..body });
        true
    }

    /// Wheel over an approval card whose preview overflows. Returns whether it took the wheel.
    pub(crate) fn scroll_approval_card(&mut self, delta: f32) -> bool {
        self.frame
            .hovered
            .as_deref()
            .is_some_and(|key| key.starts_with("approval."))
            && self.move_approval_body(-delta)
    }

    /// PageUp and PageDown while the approval card holds focus (or nothing does): scroll its
    /// preview, else move to the part before or after. False leaves the key to the transcript.
    pub(crate) fn page_approval_card(&mut self, forward: bool) -> bool {
        let holds = self
            .composer
            .fields
            .kb_focus
            .as_deref()
            .is_none_or(|key| key.starts_with("approval."));
        if !holds
            || self.center_tab() != crate::CenterTab::Chat
            || self.page().is_some()
            || self.visible_approvals().is_empty()
        {
            return false;
        }
        let page = self.chat.approval.ui.readings.body.get().view_h;
        if self.move_approval_body(if forward { page } else { -page }) {
            return true;
        }
        let Some(pager) = self.chat.approval.ui.readings.pager.get() else {
            return false;
        };
        if self.approval_part(pager.key).is_none() {
            return false;
        }
        let to = if forward {
            pager.next
        } else {
            pager.previous.map(|at| (at, false))
        };
        if let Some((at, last)) = to {
            self.show_approval_part(pager.key, at, last);
        }
        true
    }

    /// Character offset of the part of request `key` on screen; `None` while it is folded.
    #[must_use]
    pub fn approval_part(&self, key: u64) -> Option<usize> {
        let read = self.chat.approval.ui.readings.open.get(&key)?;
        (!read.folded).then_some(read.at)
    }

    /// Show the short form of request `key` again; what was read stays read.
    pub fn fold_approval(&mut self, key: u64) {
        if let Some(read) = self.chat.approval.ui.readings.open.get_mut(&key) {
            read.folded = true;
        }
    }

    /// Put the part of request `key` that starts at `at` on screen; `last` says it ends the
    /// request, which may then be allowed.
    pub fn show_approval_part(&mut self, key: u64, at: usize, last: bool) {
        let read = self.chat.approval.ui.readings.open.entry(key).or_default();
        read.at = at;
        read.whole |= last;
        read.folded = false;
    }

    /// A card says whether it can draw request `key` whole.
    pub fn note_approval_cut(&self, key: u64, cut: bool) {
        let mut known = self.chat.approval.ui.readings.cut.borrow_mut();
        if cut {
            known.insert(key);
        } else {
            known.remove(&key);
        }
    }

    /// Whether allowing the request `text` would allow something not yet shown.
    #[must_use]
    pub fn approval_text_unread(&self, text: &str) -> bool {
        self.unread(approval_text_key(text), approval_text_is_long(text))
    }

    fn unread(&self, key: u64, long: bool) -> bool {
        let readings = &self.chat.approval.ui.readings;
        !readings.open.get(&key).is_some_and(|read| read.whole)
            && (long || readings.cut.borrow().contains(&key))
    }

    /// Make the first waiting card (the `approval` scene's) a write of `path`.
    fn replace_waiting_change(&mut self, path: &str, before: Option<&str>, after: &str) {
        let preview = lumen_provider::text_diff_preview(path, before, Some(after));
        if let Ok(mut inner) = self.chat.approval.gate.inner.lock()
            && let Some(pending) = inner.pending.first_mut()
        {
            let pending = Arc::make_mut(pending);
            pending.tool = "write_file".to_owned();
            pending.detail = format!("write_file {path}");
            pending.preview = Some(preview);
        }
    }

    /// Test hook: the files of the first waiting change are called `path`.
    #[cfg(any(test, feature = "test-support"))]
    pub fn rename_waiting_change(&mut self, path: &str) {
        if let Ok(mut inner) = self.chat.approval.gate.inner.lock()
            && let Some(pending) = inner.pending.first_mut()
            && let Some(preview) = Arc::make_mut(pending).preview.as_mut()
        {
            for file in &mut preview.files {
                path.clone_into(&mut file.path);
            }
        }
    }

    /// Test hook: the `approval` scene's card asks to write `path`.
    #[cfg(any(test, feature = "test-support"))]
    pub fn set_waiting_change(&mut self, path: &str, before: Option<&str>, after: &str) {
        self.replace_waiting_change(path, before, after);
    }

    /// Scene: a write of a file no card can draw waits, a picture or an `oversize` export.
    pub(crate) fn scene_approval_unseen(&mut self, oversize: bool) {
        self.scene_approval();
        let side = |size, digest: &str| UnseenSide {
            size,
            sha256: digest.repeat(8),
        };
        let (path, why, media, before, after) = if oversize {
            (
                "crates/provider/tests/fixtures/transcript_export.jsonl",
                UnseenWhy::TooLarge,
                "text/plain",
                side(9_437_184, "3f9a1c7e"),
                side(12_902_400, "b04d22e8"),
            )
        } else {
            (
                "assets/brand/lumen-mark.png",
                UnseenWhy::Binary,
                "image/png",
                side(18_640, "9c1185a5"),
                side(22_410, "e3b0c442"),
            )
        };
        let file = PreviewFile {
            path: path.to_owned(),
            kind: ChangeKind::Modified,
            base_hash: None,
            added: 0,
            removed: 0,
            hunks: Vec::new(),
            unseen: Some(Box::new(Unseen {
                why,
                media: media.to_owned(),
                before: Some(before),
                after: Some(after),
            })),
        };
        if let Ok(mut inner) = self.chat.approval.gate.inner.lock()
            && let Some(pending) = inner.pending.first_mut()
        {
            let pending = Arc::make_mut(pending);
            pending.tool = "write_file".to_owned();
            pending.detail = format!("write_file {path}");
            pending.preview = Some(ApprovalPreview {
                files: vec![file],
                ..Default::default()
            });
        }
    }

    /// Scene: a write far over the preview's cap waits; `read` shows one of its parts.
    pub(crate) fn scene_approval_large(&mut self, read: bool) {
        self.scene_approval();
        let before: String = (0..600)
            .map(|n| format!("let step_{n} = load({n});\n"))
            .collect();
        let added: String = (0..900)
            .map(|n| {
                format!("let added_{n} = verify(step_{n}, &settings, Duration::from_secs({n}));\n")
            })
            .collect();
        let after = before
            .replace("let step_5 = load(5);\n", "let step_5 = reload(5);\n")
            .replace("let step_500 = load(500);\n", &added);
        self.replace_waiting_change(
            "crates/provider/src/native/workspace_snapshot_restore_helpers.rs",
            Some(&before),
            &after,
        );
        let Some(item) = self.pending_approvals().into_iter().next() else {
            return;
        };
        if let Some(preview) = item.diff().filter(|_| read) {
            let (key, _) = self.approval_diff_key(item.id, preview);
            self.show_approval_part(key, 400, false);
        }
    }

    /// What `approvals.list` sends: every waiting request with all of its words, and the
    /// digest a yes must name. `cut` marks one that cannot be sent whole.
    pub(crate) fn approvals_for_scripts(&self) -> Vec<serde_json::Value> {
        // The reply is one line of at most 4 MiB.
        let mut room = SCRIPT_REPLY_BYTES;
        self.pending_approvals()
            .iter()
            .map(|item| {
                let detail = approval_shown_text(&item.detail);
                let diff = item.preview.as_ref().map(|preview| {
                    preview
                        .complete()
                        .and_then(|whole| diff_text(whole, room))
                        .unwrap_or_else(|| (String::new(), true))
                });
                let cut = self.approval_cut_short(item.id)
                    || diff.as_ref().is_some_and(|(_, cut)| *cut)
                    || detail.len() > room;
                let diff = diff.filter(|_| !cut).map(|(text, _)| text);
                let used = diff.as_ref().map_or(0, String::len) + detail.len();
                room = room.saturating_sub(used);
                serde_json::json!({
                    "id": item.id,
                    "tool": item.tool,
                    "detail": detail,
                    "diff": diff,
                    "cut": cut,
                    "seen": request_digest(item),
                    "unseen": self.approval_unseen(item.id),
                    "subagent": self.approval_subagent(item.id).map(|who| who.label),
                })
            })
            .collect()
    }

    /// Why a script may not allow `item`: it is too long to take on trust and the script did
    /// not name what was printed, or it named something else, or no one can be shown all of it.
    pub(crate) fn script_unread(
        &self,
        item: &PendingApproval,
        seen: Option<&str>,
    ) -> Option<&'static str> {
        if self.approval_cut_short(item.id) {
            return Some("this request cannot be shown in full: deny it");
        }
        let proven = seen.is_some_and(|seen| seen == request_digest(item));
        if !proven && (seen.is_some() || self.approval_folds(item.id)) {
            return Some("read the whole request first: run `lumen approvals`, then approve");
        }
        None
    }

    /// Why a script may not allow `item` when part of it cannot be shown: it did not name what
    /// was listed, or did not say it allows that part unviewed. The reason names the files.
    pub(crate) fn script_unviewed(
        &self,
        item: &PendingApproval,
        seen: Option<&str>,
        without_viewing: bool,
    ) -> Option<String> {
        let files = self.approval_unseen(item.id);
        if files.is_empty() || (without_viewing && seen == Some(&request_digest(item))) {
            return None;
        }
        Some(format!(
            "not shown and not approved: {}. Run `lumen approvals`, then approve with `seen` \
             and --without-viewing (`without_viewing`: true), or deny",
            lumen_core::visible::reveal(&files.join(", "))
        ))
    }

    /// Keep the whole diff of `item`, too large for the snapshot, where the phone server reads it.
    pub(crate) fn keep_whole_diff_for_phones(&self, item: &PendingApproval) {
        use lumen_companion::pwa::{has_approval_content, publish_approval_content};
        if has_approval_content(&self.host.data_dir, item.id) {
            return;
        }
        let whole = item.preview.as_ref().and_then(ApprovalPreview::complete);
        let text =
            whole.and_then(|whole| diff_text(whole, lumen_companion::pwa::MAX_CONTENT_BYTES));
        // Left unwritten, the phone says to approve this one on the computer.
        if let Some((text, false)) = text {
            let _ = publish_approval_content(&self.host.data_dir, item.id, &text);
        }
    }

    /// Drop the kept diffs of this process's requests that no longer wait.
    pub(crate) fn retire_phone_diffs(&self, waiting: &[serde_json::Value]) {
        let ids: Vec<u64> = waiting
            .iter()
            .filter_map(|card| card.get("id")?.as_u64())
            .collect();
        let gate = &self.chat.approval.gate;
        lumen_companion::pwa::retire_approval_content(
            &self.host.data_dir,
            |id| gate.numbered(id),
            &ids,
        );
    }

    /// The key of request `id`'s whole diff text `preview`, and whether a card folds it.
    pub fn approval_diff_key(&self, id: u64, preview: &ApprovalPreview) -> (u64, bool) {
        let mut known = self.chat.approval.ui.readings.diffs.borrow_mut();
        *known.entry(id).or_insert_with(|| {
            (
                approval_text_key(&approval_preview_text(preview)),
                preview.truncated || preview_is_long(preview),
            )
        })
    }

    /// [`approval_diff_parts`] of request `id`, kept until the width or height changes.
    pub fn approval_parts(
        &self,
        id: u64,
        preview: &ApprovalPreview,
        cut_for: (usize, usize),
        cells: &dyn Fn(&PreviewHunk) -> usize,
        path_cells: usize,
    ) -> Arc<Vec<DiffPart>> {
        let cut_for = (id, cut_for.0, cut_for.1);
        let mut kept = self.chat.approval.ui.readings.parts.borrow_mut();
        if let Some(known) = kept.as_ref().filter(|known| known.cut_for == cut_for) {
            return Arc::clone(&known.parts);
        }
        let parts = Arc::new(approval_diff_parts(preview, cells, path_cells, cut_for.2));
        *kept = Some(CutParts {
            cut_for,
            parts: Arc::clone(&parts),
        });
        parts
    }

    /// The key of what request `id` asks to have allowed, and whether it is long; `None` when it
    /// allows nothing that can be read (a question, a secret, a step done by hand).
    fn approval_key(&self, id: u64) -> Option<(u64, bool)> {
        use lumen_provider::ApprovalKind;
        let words = |text: &str| (approval_text_key(text), approval_text_is_long(text));
        let item = self
            .chat
            .approval
            .gate
            .pending()
            .into_iter()
            .find(|p| p.id == id);
        let Some(item) = item else {
            let other = self.attention().into_iter().find(|item| item.id == id)?;
            return Some(words(&other.detail));
        };
        match self.approval_extra(id).kind {
            ApprovalKind::Tool => Some(match item.diff() {
                Some(preview) => self.approval_diff_key(id, preview),
                None => words(&item.detail),
            }),
            ApprovalKind::PlanReview { markdown } => Some(words(&markdown)),
            _ => None,
        }
    }

    /// Whether allowing request `id` would allow something not yet shown, or something that
    /// cannot be shown and was not acknowledged.
    #[must_use]
    pub fn approval_unread(&self, id: u64) -> bool {
        self.approval_words_unread(id)
            || (!self.chat.approval.ui.readings.acked.contains(&id)
                && !self.approval_unseen(id).is_empty())
    }

    /// Whether part of request `id` that can be shown has not been, or it can only be denied.
    #[must_use]
    pub fn approval_words_unread(&self, id: u64) -> bool {
        self.approval_cut_short(id)
            || self
                .approval_key(id)
                .is_some_and(|(key, long)| self.unread(key, long))
    }

    /// The files of request `id` whose content no card draws.
    #[must_use]
    pub fn approval_unseen(&self, id: u64) -> Vec<String> {
        let pending = self.chat.approval.gate.pending();
        let Some(preview) = pending
            .iter()
            .find(|item| item.id == id)
            .and_then(|item| item.diff())
        else {
            return Vec::new();
        };
        preview
            .files
            .iter()
            .filter(|file| file.unseen.is_some())
            .map(approval_file_name)
            .collect()
    }

    /// What a phone is told of the files of request `id` that no card draws.
    pub(crate) fn unseen_for_phone(&self, id: u64) -> Vec<serde_json::Value> {
        let pending = self.chat.approval.gate.pending();
        let Some(preview) = pending
            .iter()
            .find(|item| item.id == id)
            .and_then(|item| item.diff())
        else {
            return Vec::new();
        };
        let unseen: Vec<&PreviewFile> = preview
            .files
            .iter()
            .filter(|file| file.unseen.is_some())
            .collect();
        let mut cards: Vec<serde_json::Value> = unseen
            .iter()
            .take(PHONE_UNSEEN_FILES)
            .map(|file| {
                serde_json::json!({
                    "path": lumen_core::visible::reveal(&approval_file_name(file)),
                    "rows": approval_unseen_rows(file),
                })
            })
            .collect();
        // The snapshot is bounded: the further files are counted.
        if unseen.len() > PHONE_UNSEEN_FILES {
            let more = unseen.len() - PHONE_UNSEEN_FILES;
            cards.push(serde_json::json!({ "path": format!("+{more}"), "rows": [] }));
        }
        cards
    }

    /// Allow request `id` although some of it cannot be shown: the answer of the control that
    /// names it. Everything that can be shown must have been.
    pub fn approve_without_viewing(&mut self, id: u64) {
        if !self.approval_armed(id) {
            self.ask_to_look_again();
            return;
        }
        if self.approval_words_unread(id) {
            self.ask_to_read_first(Some(id));
            return;
        }
        self.chat.approval.ui.readings.acked.insert(id);
        if self.chat.approval.ui.denied.contains_key(&id) {
            self.approve_selected_approval(id);
        } else {
            self.decide_approval(id, lumen_provider::ApprovalDecision::Approve);
        }
    }

    /// Show in the editor the file of request `id` that cannot be drawn, as it is now.
    pub fn open_unseen_file(&mut self, id: u64, path: &str) {
        let pending = self.chat.approval.gate.pending();
        let Some(item) = pending.iter().find(|item| item.id == id) else {
            return;
        };
        let full = self.approval_cwd(item).join(path);
        self.open_file(&full.to_string_lossy());
    }

    /// The toast stack's front card is `toast`; `approval` is the request its Approve would
    /// answer. False while another one stood there so recently that a click may have been meant
    /// for it: draw Approve off.
    pub fn place_front_toast(&self, toast: u64, approval: Option<u64>) -> bool {
        self.place_answers("toast", approval.unwrap_or(toast))
    }

    /// Why no card can show all of request `id`, as the id of the reason: its diff was cut and
    /// the rest cannot be obtained, or its words are too long. It can then only be denied.
    #[must_use]
    pub fn approval_unshowable(&self, id: u64) -> Option<&'static str> {
        let item = self
            .chat
            .approval
            .gate
            .pending()
            .into_iter()
            .find(|item| item.id == id);
        let Some(item) = item else {
            let other = self.attention().into_iter().find(|item| item.id == id)?;
            return text_unshowable(&other.detail);
        };
        match &item.preview {
            Some(preview) => preview
                .complete()
                .is_none()
                .then_some("surfaces.approval.cut_short"),
            None if matches!(
                self.approval_extra(id).kind,
                lumen_provider::ApprovalKind::Tool
            ) =>
            {
                text_unshowable(&item.detail)
            }
            None => None,
        }
    }

    /// Whether allowing request `id` would allow something no card can show.
    #[must_use]
    pub fn approval_cut_short(&self, id: u64) -> bool {
        self.approval_unshowable(id).is_some()
    }

    /// Whether the card of request `id` folds part of it away, read already or not.
    #[must_use]
    pub fn approval_folds(&self, id: u64) -> bool {
        self.approval_key(id).is_some_and(|(key, long)| {
            long || self.chat.approval.ui.readings.cut.borrow().contains(&key)
        })
    }

    /// A card draws the answers of request `subject` at `place`. False while another request
    /// held that place so recently that a click there may have been meant for it.
    pub fn place_answers(&self, place: &str, subject: u64) -> bool {
        let now = self.store.clock.now();
        let mut places = self.chat.approval.ui.readings.places.borrow_mut();
        let Some(held) = places.get_mut(place) else {
            places.insert(place.to_owned(), (subject, None));
            return true;
        };
        if held.0 != subject {
            *held = (subject, Some(now + ANSWER_SWAP_GUARD));
        }
        held.1.is_none_or(|until| now >= until)
    }

    /// Whether Allow of request `subject` takes a click now.
    #[must_use]
    pub fn approval_armed(&self, subject: u64) -> bool {
        let now = self.store.clock.now();
        self.chat
            .approval
            .ui
            .readings
            .places
            .borrow()
            .values()
            .all(|(held, until)| *held != subject || until.is_none_or(|until| now >= until))
    }

    /// Whether a key may answer `subject`, the request a card at `place` would now show. Not
    /// when that place still shows another one: the person has not seen the new one there.
    pub(crate) fn keys_reach(&self, place: &str, subject: u64) -> bool {
        let shows_another = self
            .chat
            .approval
            .ui
            .readings
            .places
            .borrow()
            .get(place)
            .is_some_and(|(held, _)| *held != subject);
        !shows_another && self.approval_armed(subject)
    }

    /// True once when a swap guard ends, so that Allow is drawn live again.
    pub(crate) fn poll_answer_guard(&mut self) -> bool {
        let now = self.store.clock.now();
        let mut ended = false;
        for (_, until) in self.chat.approval.ui.readings.places.get_mut().values_mut() {
            if until.is_some_and(|until| now >= until) {
                *until = None;
                ended = true;
            }
        }
        ended
    }

    /// Say that an Allow was not taken because the request under it had just changed.
    pub(crate) fn ask_to_look_again(&mut self) {
        self.status = StatusMessage::info(tr("surfaces.approval.swapped"));
    }

    /// Say why an answer was not taken.
    pub(crate) fn ask_to_read_first(&mut self, id: Option<u64>) {
        let why = id
            .and_then(|id| {
                self.approval_unshowable(id).or_else(|| {
                    (!self.approval_words_unread(id) && !self.approval_unseen(id).is_empty())
                        .then_some("surfaces.approval.unseen_first")
                })
            })
            .unwrap_or("surfaces.approval.read_first");
        self.status = StatusMessage::info(tr(why));
    }

    /// Whether a notice, which shows one shortened line, shows all of request `id`. A request
    /// that no longer waits counts as shown: answering it does nothing.
    pub(crate) fn approval_fits_a_notice(&self, id: u64) -> bool {
        self.chat
            .approval
            .gate
            .pending()
            .iter()
            .find(|item| item.id == id)
            .is_none_or(|item| {
                item.preview.is_none()
                    && !item.detail.contains('\n')
                    && item.detail.chars().count() <= NOTICE_CHARS
                    && lumen_core::visible::reveal(&item.detail) == item.detail.as_str()
            })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::thread::JoinHandle;
    use std::time::Duration;

    use lumen_common::testutil::{TestDir, wait_for};
    use lumen_orchestration::Orchestrator;
    use lumen_orchestration::model::{PermissionStatus, TaskSpec};
    use lumen_provider::{ApprovalDecision, ApprovalRequest};

    use super::*;
    use crate::approvals::MAIN_TURN_OWNER;

    /// A command whose last line is past anything a card shows at a glance.
    fn long_command() -> String {
        let mut command = "echo step\n".repeat(30);
        command.push_str("rm -rf build");
        command
    }

    fn state(name: &str) -> (TestDir, State) {
        let dir = TestDir::with_prefix("lumen-approval-reading", name);
        let state = State::new_with_data_dir(dir.to_path_buf());
        (dir, state)
    }

    fn waiting(state: &State, command: String) -> (u64, JoinHandle<ApprovalDecision>) {
        let gate = Arc::clone(&state.chat.approval.gate);
        gate.limit.set(Duration::from_secs(20)).expect("limit");
        let asking = Arc::clone(&gate);
        let waiter = std::thread::spawn(move || {
            asking.request(
                MAIN_TURN_OWNER,
                ApprovalRequest::tool("run_command", command),
            )
        });
        wait_for("the card", || gate.pending_count() == 1);
        (gate.pending()[0].id, waiter)
    }

    #[test]
    fn a_long_approval_cannot_be_allowed_before_it_was_read_to_the_end() {
        let (_dir, mut state) = state("keys");
        let command = long_command();
        let (id, waiter) = waiting(&state, command.clone());

        state.decide_pending_approval(true);
        state.decide_approval(id, ApprovalDecision::ApproveAlways);
        assert!(!state.answer_attention(id, true));
        assert_eq!(state.pending_approvals().len(), 1, "nothing was allowed");

        state.show_approval_part(approval_text_key(&command), 0, false);
        state.decide_pending_approval(true);
        assert_eq!(state.pending_approvals().len(), 1, "not read to the end");

        state.show_approval_part(approval_text_key(&command), 100, true);
        state.decide_pending_approval(true);
        assert_eq!(waiter.join().ok(), Some(ApprovalDecision::Approve));
    }

    #[test]
    fn a_long_approval_can_be_denied_unread() {
        let (_dir, mut state) = state("deny");
        let (_id, waiter) = waiting(&state, long_command());
        state.decide_pending_approval(false);
        assert_eq!(waiter.join().ok(), Some(ApprovalDecision::Deny));
    }

    #[test]
    fn a_long_worker_approval_is_refused_on_the_list_and_the_run_page_until_read() {
        let (dir, mut state) = state("worker");
        let mut engine = Orchestrator::open(&state.host.data_dir);
        let spec = TaskSpec {
            id: "t1".into(),
            title: "Task".into(),
            prompt: "Do it".into(),
            deps: Vec::new(),
            agent: String::new(),
            gates: Vec::new(),
            max_retries: None,
            timeout_secs: None,
        };
        let run = engine
            .start_with_specs("goal", None, None, vec![spec], dir.join("work"))
            .expect("run")
            .meta
            .id;
        let action = long_command();
        let request = engine
            .request_permission(&run, "t1", &action, "clean")
            .expect("request");
        state.poll_companion_approvals();
        state.orchestration_refresh();
        let id = state
            .attention_id_of_permission(&run, &request.id)
            .expect("listed");
        let status = || {
            Orchestrator::open(dir.to_path_buf().as_path())
                .permission(&run, &request.id)
                .expect("request")
                .status
        };

        assert!(!state.answer_attention(id, true));
        state.orchestration_answer_permission(&request.id, true);
        assert_eq!(status(), PermissionStatus::Pending);

        state.show_approval_part(approval_text_key(&request.action), 0, true);
        assert!(state.answer_attention(id, true));
        assert_eq!(status(), PermissionStatus::Allowed);
    }

    #[test]
    fn an_approval_whose_preview_was_cut_short_cannot_be_given() {
        let (_dir, mut state) = state("cut");
        let gate = Arc::clone(&state.chat.approval.gate);
        gate.limit.set(Duration::from_secs(20)).expect("limit");
        let asking = Arc::clone(&gate);
        let waiter = std::thread::spawn(move || {
            let mut request = ApprovalRequest::tool("write_file", "write big.txt");
            let mut preview = lumen_provider::text_diff_preview("big.txt", None, Some("one\n"));
            preview.truncated = true;
            request.preview = Some(preview);
            asking.request(MAIN_TURN_OWNER, request)
        });
        wait_for("the card", || gate.pending_count() == 1);
        let id = gate.pending()[0].id;
        let words = approval_preview_text(gate.pending()[0].preview.as_ref().expect("preview"));

        state.show_approval_part(approval_text_key(&words), 0, true);
        state.approve_selected_approval(id);
        assert_eq!(
            state.pending_approvals().len(),
            1,
            "part of it was never shown"
        );

        state.decide_approval(id, ApprovalDecision::Deny);
        assert_eq!(waiter.join().ok(), Some(ApprovalDecision::Deny));
    }

    #[test]
    fn approval_rows_keep_every_character_and_give_wide_ones_two_columns() {
        let text = format!("ls {}; rm -rf x\n{}", " ".repeat(90), "한".repeat(50));
        let rows = approval_rows(&text, 40);
        let joined: String = rows.iter().map(|(_, row)| row.as_str()).collect();
        assert_eq!(joined, text.replace('\n', ""));
        for (start, row) in &rows {
            let columns: usize = row.chars().map(|c| if c.is_ascii() { 1 } else { 2 }).sum();
            assert!(columns <= 40, "{row}");
            assert!(
                text.chars()
                    .skip(*start)
                    .collect::<String>()
                    .starts_with(row)
            );
        }
        assert!(!approval_text_is_long("cargo test --offline"));
    }

    /// A diff of `count` new lines, ending in a line that matters.
    fn long_diff(count: usize) -> String {
        let mut body: String = (0..count).map(|n| format!("step {n}\n")).collect();
        body.push_str("rm -rf build\n");
        body
    }

    fn waiting_request(
        state: &State,
        request: ApprovalRequest,
    ) -> (u64, JoinHandle<ApprovalDecision>) {
        let gate = Arc::clone(&state.chat.approval.gate);
        gate.limit.set(Duration::from_secs(60)).expect("limit");
        let asking = Arc::clone(&gate);
        let waiter = std::thread::spawn(move || asking.request(MAIN_TURN_OWNER, request));
        wait_for("the card", || gate.pending_count() == 1);
        (gate.pending()[0].id, waiter)
    }

    /// A write over the preview's cap, as the built-in agent asks for it.
    fn cut_write(files: usize, lines: usize) -> ApprovalRequest {
        let mut request = ApprovalRequest::tool("write_file", "write_file big.txt");
        let mut preview =
            lumen_provider::text_diff_preview("big.txt", None, Some(&long_diff(lines)));
        assert!(preview.truncated);
        if files > 1 {
            preview.files.truncate(1);
        }
        request.preview = Some(preview);
        request
    }

    /// Reads every part of request `id`, as pressing Next does.
    fn read_through(state: &mut State, id: u64) -> usize {
        let item = state
            .pending_approvals()
            .into_iter()
            .find(|item| item.id == id)
            .expect("waiting");
        let preview = item.diff().expect("diff");
        let (key, _) = state.approval_diff_key(id, preview);
        let parts = state.approval_parts(id, preview, (400, 10), &|_| 40, 40);
        for (index, part) in parts.iter().enumerate() {
            assert!(state.approval_unread(id), "part {index} is still to come");
            state.show_approval_part(key, part.at, index + 1 == parts.len());
        }
        parts.len()
    }

    #[test]
    fn a_diff_over_the_cap_is_allowed_once_every_part_was_shown() {
        let (_dir, mut state) = state("large");
        let (id, waiter) = waiting_request(&state, cut_write(1, 2_000));
        assert!(!state.approval_cut_short(id), "the rest is at hand");
        state.approve_selected_approval(id);
        assert_eq!(state.pending_approvals().len(), 1, "nothing was read yet");

        assert!(read_through(&mut state, id) >= 200);
        state.approve_selected_approval(id);
        assert_eq!(waiter.join().ok(), Some(ApprovalDecision::Approve));
    }

    #[test]
    fn a_skipped_hunk_of_a_large_diff_stays_skipped_under_enter() {
        let (_dir, mut state) = state("large-skip");
        // Two changes far apart in a file long enough to be cut: two hunks.
        let before: String = (0..600).map(|n| format!("line {n}\n")).collect();
        let after = before
            .replace("line 5\n", "five\n")
            .replace("line 500\n", &long_diff(900));
        let mut request = ApprovalRequest::tool("write_file", "write_file big.txt");
        request.preview = Some(lumen_provider::text_diff_preview(
            "big.txt",
            Some(&before),
            Some(&after),
        ));
        let (id, waiter) = waiting_request(&state, request);
        let item = state.pending_approvals().remove(0);
        let hunks: Vec<String> = item.diff().expect("diff").files[0]
            .hunks
            .iter()
            .map(|hunk| hunk.id.clone())
            .collect();
        assert_eq!(hunks.len(), 2);
        state.set_approval_hunk_denied(id, &hunks[1], true);
        read_through(&mut state, id);
        state.decide_pending_approval(true);
        assert_eq!(
            waiter.join().ok(),
            Some(ApprovalDecision::ApproveHunks(vec![hunks[0].clone()]))
        );
    }

    #[test]
    fn words_past_the_bound_can_only_be_denied_and_the_risk_check_still_reads_their_end() {
        let (_dir, mut state) = state("bound");
        let command = format!("{}; rm -rf build", "echo step; ".repeat(30_000));
        assert!(command.len() > APPROVAL_DETAIL_BYTES);
        let (id, waiter) = waiting(&state, command);
        assert_eq!(
            state.approval_unshowable(id),
            Some("surfaces.approval.too_long")
        );
        assert!(state.approval_risk(id).is_some(), "the end was screened");
        state.chat.approval.ui.readings.open.clear();
        state.decide_approval(id, ApprovalDecision::Approve);
        assert_eq!(state.pending_approvals().len(), 1);
        state.decide_pending_approval(false);
        assert_eq!(waiter.join().ok(), Some(ApprovalDecision::Deny));
    }

    #[test]
    fn a_command_an_agent_cut_before_sending_can_only_be_denied() {
        let (_dir, state) = state("marked");
        let (id, waiter) = waiting(&state, "echo ok …[truncated]".to_owned());
        assert!(state.approval_cut_short(id));
        state.chat.approval.gate.decide(id, ApprovalDecision::Deny);
        assert!(waiter.join().is_ok());
    }

    #[test]
    fn accept_edits_asks_about_a_cut_diff_whose_rest_cannot_be_screened() {
        let (_dir, mut state) = state("screen");
        state.models.mode = lumen_provider::HarnessMode::AcceptEdits;
        state.chat.approval_mode = crate::approvals::ApprovalMode::Ask;
        let hook = state.approval_hook(MAIN_TURN_OWNER).expect("hook");
        let gate = Arc::clone(&state.chat.approval.gate);
        gate.limit.set(Duration::from_secs(20)).expect("limit");
        let mut request = ApprovalRequest::tool("write_file", "write_file big.txt");
        let mut preview = lumen_provider::text_diff_preview("big.txt", None, Some("one\n"));
        // What was cut may delete a file or write a secret: nobody here can tell.
        preview.truncated = true;
        request.preview = Some(preview);
        let waiter = std::thread::spawn(move || hook(request));
        wait_for("the card", || gate.pending_count() == 1);
        state.decide_pending_approval(false);
        assert_eq!(waiter.join().ok(), Some(ApprovalDecision::Deny));
    }

    #[test]
    fn a_script_allows_a_long_request_only_by_naming_what_it_was_given() {
        let (_dir, mut state) = state("script");
        let (id, waiter) = waiting(&state, long_command());
        let item = state.pending_approvals().remove(0);
        assert!(state.script_unread(&item, None).is_some());
        assert!(
            state
                .script_unread(&item, Some("0000000000000000"))
                .is_some()
        );
        let row = state.approvals_for_scripts().remove(0);
        assert_eq!(row["detail"], long_command().as_str(), "all of it is sent");
        let seen = row["seen"].as_str().expect("digest").to_owned();
        assert_eq!(state.script_unread(&item, Some(&seen)), None);
        state.decide_approval_from(id, ApprovalDecision::Approve, "local");
        assert_eq!(waiter.join().ok(), Some(ApprovalDecision::Approve));
    }

    #[test]
    fn a_request_that_takes_anothers_place_waits_a_moment_before_allow_works() {
        let (_dir, mut state) = state("swap");
        state.store.clock.freeze();
        let (id, waiter) = waiting(&state, "ls".to_owned());
        // The card showed another request here a moment ago.
        assert!(state.place_answers("dock", 1));
        assert!(!state.place_answers("dock", id));
        state.decide_approval(id, ApprovalDecision::Approve);
        state.decide_pending_approval(true);
        assert!(!state.answer_attention(id, true));
        assert_eq!(
            state.pending_approvals().len(),
            1,
            "the click was for the last one"
        );
        state.store.clock.advance(ANSWER_SWAP_GUARD);
        assert!(state.poll_answer_guard(), "Allow is drawn live again");
        state.decide_approval(id, ApprovalDecision::Approve);
        assert_eq!(waiter.join().ok(), Some(ApprovalDecision::Approve));
    }

    #[test]
    fn enter_does_not_answer_a_request_the_card_has_not_shown_yet() {
        let (_dir, mut state) = state("unseen-swap");
        let (id, waiter) = waiting(&state, "ls".to_owned());
        state.place_answers("dock", 1);
        state.decide_pending_approval(true);
        assert_eq!(state.pending_approvals().len(), 1);
        state.chat.approval.gate.decide(id, ApprovalDecision::Deny);
        assert!(waiter.join().is_ok());
    }

    /// A write over a picture, and `text` beside it when given: nothing of the picture can be
    /// drawn.
    fn picture_write(text: Option<&str>) -> ApprovalRequest {
        let side = |size, digit: &str| UnseenSide {
            size,
            sha256: digit.repeat(64),
        };
        let picture = PreviewFile {
            path: "logo.png".into(),
            kind: ChangeKind::Modified,
            base_hash: None,
            added: 0,
            removed: 0,
            hunks: Vec::new(),
            unseen: Some(Box::new(Unseen {
                why: UnseenWhy::Binary,
                media: "image/png".into(),
                before: Some(side(10, "a")),
                after: Some(side(2048, "b")),
            })),
        };
        let mut files = vec![picture];
        if let Some(text) = text {
            files.extend(lumen_provider::text_diff_preview("notes.txt", None, Some(text)).files);
        }
        let mut request = ApprovalRequest::tool("write_file", "write_file logo.png");
        request.preview = Some(ApprovalPreview {
            files,
            ..Default::default()
        });
        request
    }

    #[test]
    fn a_change_that_cannot_be_shown_is_allowed_only_by_the_answer_that_names_it() {
        let (_dir, mut state) = state("unseen");
        let (id, waiter) = waiting_request(&state, picture_write(None));
        assert_eq!(state.approval_unseen(id), ["logo.png"]);

        state.decide_pending_approval(true);
        state.decide_approval(id, ApprovalDecision::ApproveAlways);
        state.approve_selected_approval(id);
        assert!(!state.answer_attention(id, true));
        assert_eq!(state.pending_approvals().len(), 1, "nothing was allowed");

        state.approve_without_viewing(id);
        assert_eq!(waiter.join().ok(), Some(ApprovalDecision::Approve));
    }

    #[test]
    fn what_can_be_shown_is_read_before_the_rest_goes_unviewed() {
        let (_dir, mut state) = state("unseen-mixed");
        let text = "one more line\n".repeat(60);
        let (id, waiter) = waiting_request(&state, picture_write(Some(&text)));

        state.approve_without_viewing(id);
        assert_eq!(state.pending_approvals().len(), 1, "the text is unread");

        read_through(&mut state, id);
        assert!(
            state.approval_unread(id),
            "the picture is still unacknowledged"
        );
        state.approve_without_viewing(id);
        assert_eq!(waiter.join().ok(), Some(ApprovalDecision::Approve));
    }

    #[test]
    fn a_script_allows_unviewed_content_only_by_naming_it() {
        let (_dir, mut state) = state("unseen-script");
        let (id, waiter) = waiting_request(&state, picture_write(None));
        let listed = state
            .ipc_dispatch("approvals.list", &serde_json::json!({}))
            .expect("list");
        let row = &listed["approvals"][0];
        assert_eq!(row["unseen"], serde_json::json!(["logo.png"]));
        let diff = row["diff"].as_str().expect("the notes stand for the file");
        assert!(
            diff.contains("image/png") && diff.contains(&"b".repeat(64)),
            "{diff}"
        );
        let seen = row["seen"].as_str().expect("digest");

        let mut yes = serde_json::json!({ "id": id, "decision": "approve" });
        let refused = |state: &mut State, yes: &serde_json::Value| {
            state.ipc_dispatch("approvals.resolve", yes).is_err()
                && state.pending_approvals().len() == 1
        };
        assert!(refused(&mut state, &yes));
        yes["seen"] = seen.into();
        assert!(
            refused(&mut state, &yes),
            "the digest alone does not accept it"
        );
        yes["without_viewing"] = true.into();
        yes["seen"] = serde_json::Value::Null;
        assert!(
            refused(&mut state, &yes),
            "what goes unviewed was never listed to it"
        );

        yes["seen"] = seen.into();
        state
            .ipc_dispatch("approvals.resolve", &yes)
            .expect("named");
        assert_eq!(waiter.join().ok(), Some(ApprovalDecision::Approve));
    }

    #[test]
    fn accept_edits_asks_about_a_file_it_cannot_screen() {
        let (_dir, mut state) = state("unseen-screen");
        state.models.mode = lumen_provider::HarnessMode::AcceptEdits;
        state.chat.approval_mode = crate::approvals::ApprovalMode::Ask;
        let hook = state.approval_hook(MAIN_TURN_OWNER).expect("hook");
        let gate = Arc::clone(&state.chat.approval.gate);
        gate.limit.set(Duration::from_secs(20)).expect("limit");
        let waiter = std::thread::spawn(move || hook(picture_write(None)));
        wait_for("the card", || gate.pending_count() == 1);
        state.decide_pending_approval(false);
        assert_eq!(waiter.join().ok(), Some(ApprovalDecision::Deny));
    }

    #[test]
    fn a_toast_that_just_took_anothers_place_answers_nothing() {
        let (_dir, mut state) = state("toast-swap");
        state.store.clock.freeze();
        let (id, waiter) = waiting(&state, "ls".to_owned());
        let toast = state.push_toast(
            crate::notify::ToastKind::Approval,
            "Approval needed",
            "ls",
            "",
            Some(id),
        );
        // Another card stood in front a moment ago.
        assert!(state.place_front_toast(u64::MAX, None));
        assert!(!state.place_front_toast(toast, Some(id)));

        assert!(!state.approve_toast(toast));
        assert_eq!(
            state.pending_approvals().len(),
            1,
            "the click was for the last one"
        );
        assert!(
            state.toasts().iter().any(|card| card.id == toast),
            "the card stays"
        );

        state.store.clock.advance(ANSWER_SWAP_GUARD);
        assert!(state.approve_toast(toast));
        assert_eq!(waiter.join().ok(), Some(ApprovalDecision::Approve));
    }

    #[test]
    fn the_phone_snapshot_names_what_cannot_be_shown() {
        let (_dir, mut state) = state("unseen-phone");
        let (id, waiter) = waiting_request(&state, picture_write(None));
        let snapshot: serde_json::Value =
            serde_json::from_str(&state.companion_json().expect("snapshot")).expect("json");
        let card = &snapshot["approvals"][0];
        assert_eq!(card["unseen"][0]["path"], "logo.png");
        let rows = card["unseen"][0]["rows"].to_string();
        assert!(
            rows.contains(&"a".repeat(64)) && rows.contains("2.0 KB"),
            "{rows}"
        );
        state.decide_approval(id, ApprovalDecision::Deny);
        assert_eq!(waiter.join().ok(), Some(ApprovalDecision::Deny));
    }

    #[test]
    fn a_change_the_agent_never_described_is_named_and_not_plainly_allowed() {
        let (_dir, mut state) = state("unreported");
        let mut request = picture_write(None);
        if let Some(preview) = &mut request.preview
            && let Some(file) = preview.files.first_mut()
            && let Some(unseen) = &mut file.unseen
        {
            file.path.clear();
            unseen.why = UnseenWhy::NotSent;
        }
        let (id, waiter) = waiting_request(&state, request);
        assert_eq!(state.approval_unseen(id), ["the unreported change"]);
        state.decide_pending_approval(true);
        assert_eq!(state.pending_approvals().len(), 1, "nothing was allowed");
        state.approve_without_viewing(id);
        assert_eq!(waiter.join().ok(), Some(ApprovalDecision::Approve));
    }
}
