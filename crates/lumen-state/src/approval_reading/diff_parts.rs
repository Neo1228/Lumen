use super::*;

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
pub(super) struct CardBody {
    pub(super) id: u64,
    pub(super) content_h: f32,
    pub(super) view_h: f32,
    pub(super) offset: f32,
}

/// How far the person has read one request.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Reading {
    /// Character offset of the part on screen.
    pub(super) at: usize,
    /// The last part has been on screen.
    pub(super) whole: bool,
    /// Put back to the short form after reading.
    pub(super) folded: bool,
}

/// What the approval cards remember about long requests, keyed by their words.
#[derive(Debug, Default)]
pub(crate) struct Readings {
    pub(super) open: HashMap<u64, Reading>,
    /// Requests a card drawn now cannot show whole.
    pub(super) cut: RefCell<HashSet<u64>>,
    /// Key and length of each waiting diff's whole text, by request id: a large diff is not
    /// written out again on every frame.
    pub(super) diffs: RefCell<HashMap<u64, (u64, bool)>>,
    /// The parts of the diff being read, and what they were cut for.
    pub(super) parts: RefCell<Option<CutParts>>,
    /// The request whose answers each place on screen holds, and until when Allow is off there.
    pub(super) places: RefCell<HashMap<String, (u64, Option<Instant>)>>,
    /// Requests the person chose to allow without viewing what cannot be shown.
    pub(super) acked: HashSet<u64>,
    pub(super) pager: Cell<Option<ApprovalPager>>,
    pub(super) body: Cell<CardBody>,
}

/// The parts of one request's diff at one width and height.
#[derive(Debug)]
pub(super) struct CutParts {
    pub(super) cut_for: (u64, usize, usize),
    pub(super) parts: Arc<Vec<DiffPart>>,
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
