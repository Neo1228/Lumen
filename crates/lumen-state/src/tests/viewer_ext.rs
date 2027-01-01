//! PDF, media, table and Mermaid viewer state.

use std::fs;
use std::path::{Path, PathBuf};

use super::support::*;
use crate::State;

/// A PDF of `pages` empty pages with a correct cross reference table.
pub(super) fn make_pdf(pages: usize) -> Vec<u8> {
    make_pdf_of(pages, 100)
}

/// [`make_pdf`] with square pages of `side` points.
pub(super) fn make_pdf_of(pages: usize, side: u32) -> Vec<u8> {
    let kids: Vec<String> = (0..pages).map(|at| format!("{} 0 R", at + 3)).collect();
    let mut objects = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        format!(
            "<< /Type /Pages /Kids [{}] /Count {pages} >>",
            kids.join(" ")
        ),
    ];
    objects.extend(
        (0..pages)
            .map(|_| format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {side} {side}] >>")),
    );
    let mut out = "%PDF-1.7\n".to_owned();
    let mut offsets = Vec::new();
    for (at, object) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.push_str(&format!("{} 0 obj\n{object}\nendobj\n", at + 1));
    }
    let table = out.len();
    out.push_str(&format!(
        "xref\n0 {}\n0000000000 65535 f \n",
        objects.len() + 1
    ));
    for offset in offsets {
        out.push_str(&format!("{offset:010} 00000 n \n"));
    }
    out.push_str(&format!(
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{table}\n%%EOF\n",
        objects.len() + 1
    ));
    out.into_bytes()
}

pub(super) fn open_pdf(tag: &str, data: &[u8]) -> (State, TestDir) {
    let (mut state, dir) = fresh_state(tag);
    fs::write(dir.join("workspace").join("doc.pdf"), data).expect("pdf");
    state.open_file("doc.pdf");
    wait_for(&mut state, |s| {
        s.preview
            .viewer
            .as_ref()
            .is_some_and(|v| v.path == "doc.pdf")
    });
    (state, dir)
}

/// The dots per inch the page on screen is asked at.
fn dpi(state: &State) -> u32 {
    match state.pdf_size() {
        crate::PdfSize::Page(size) => size.dpi,
        crate::PdfSize::Thumb => 0,
    }
}

#[test]
fn pdf_pages_render_navigate_zoom_and_toggle_thumbnails() {
    let (mut state, _dir) = open_pdf("pdf-render", &make_pdf(3));
    wait_for(&mut state, |s| {
        s.viewer_pdf().is_some_and(|p| p.pages == Some(3))
    });

    // The first request queues the drawing; the page arrives on a later tick.
    assert!(state.pdf_page(1, state.pdf_size()).is_none());
    wait_for(&mut state, |s| s.pdf_page(1, s.pdf_size()).is_some());
    let page = state.pdf_page(1, state.pdf_size()).expect("drawn");
    assert_eq!((page.bitmap.width, page.bitmap.height), (200, 200));

    state.pdf_next();
    assert_eq!(state.viewer_pdf().expect("pdf").page, 2);
    state.pdf_last();
    assert_eq!(state.viewer_pdf().expect("pdf").page, 3);
    state.pdf_next();
    assert_eq!(
        state.viewer_pdf().expect("pdf").page,
        3,
        "clamped at the last page"
    );
    state.pdf_first();
    state.pdf_prev();
    assert_eq!(state.viewer_pdf().expect("pdf").page, 1);
    state.pdf_goto(99);
    assert_eq!(state.viewer_pdf().expect("pdf").page, 3);

    state.pdf_zoom_in();
    assert_eq!(
        state.viewer_pdf().expect("pdf").zoom,
        crate::PdfZoom::Percent(125)
    );
    state.pdf_zoom_out();
    state.pdf_zoom_out();
    assert_eq!(
        state.viewer_pdf().expect("pdf").zoom,
        crate::PdfZoom::Percent(75)
    );
    state.pdf_zoom_fit_page();
    assert_eq!(
        state.viewer_pdf().expect("pdf").zoom,
        crate::PdfZoom::FitPage
    );
    state.pdf_zoom_fit_width();
    assert_eq!(dpi(&state), 144);
    state.pdf_zoom_actual();
    assert_eq!(dpi(&state), 144, "100% renders at twice the natural size");

    assert!(!state.viewer_pdf().expect("pdf").thumbs);
    state.pdf_toggle_thumbs();
    assert!(state.viewer_pdf().expect("pdf").thumbs);
}

#[test]
fn a_damaged_pdf_reports_why_and_asks_for_no_page() {
    let (mut state, _dir) = open_pdf("pdf-fail", b"%PDF-1.7\nnothing here");
    wait_for(&mut state, |s| {
        s.viewer_pdf().is_some_and(|p| p.error.is_some())
    });
    let shown = state.viewer_pdf().expect("pdf");
    assert_eq!(shown.error, Some(crate::DocumentError::Broken));
    assert_eq!(shown.pages, None);
    assert!(state.pdf_page(1, state.pdf_size()).is_none());
    assert!(!state.viewer_ext_pending(), "nothing is asked for again");
}

/// A document that ended the last run is shown without being read, until the person asks.
#[test]
fn a_document_that_ended_the_last_run_waits_to_be_opened() {
    let (mut state, dir) = fresh_state("pdf-held");
    fs::write(dir.join("workspace").join("doc.pdf"), make_pdf(1)).expect("pdf");
    // The run that ended: its mark is on disk and nothing holds it.
    let mark = mark_of(&state, "doc.pdf");
    fs::create_dir_all(state.data_dir().join("opening")).expect("marks");
    fs::write(&mark, "").expect("mark");

    state.reopen_file("doc.pdf");
    wait_for(&mut state, |s| s.viewer_pdf().is_some());
    assert!(state.document_is_held("doc.pdf"));
    assert!(!state.viewer_ext_pending(), "nothing reads it");
    state.open_held_document();
    wait_for(&mut state, |s| {
        s.viewer_pdf().is_some_and(|p| p.pages == Some(1))
    });
    wait_for(&mut state, |s| !s.viewer_ext_pending());
    assert!(!mark.exists(), "opening it went well");

    // Without a mark a start opens the file as ever.
    state.reopen_file("doc.pdf");
    assert!(!state.document_is_held("doc.pdf"));
}

/// Where the mark of a document lies while it is being opened.
fn mark_of(state: &State, document: &str) -> PathBuf {
    let full = state.cwd().join(document);
    let name = lumen_common::hash::sha256_hex(full.to_string_lossy().as_bytes());
    state.data_dir().join("opening").join(name)
}

#[test]
fn a_document_is_marked_from_its_decode_until_a_frame_has_shown_it() {
    let (mut state, dir) = fresh_state("pdf-mark");
    fs::write(dir.join("workspace").join("doc.pdf"), make_pdf(1)).expect("pdf");
    let mark = mark_of(&state, "doc.pdf");
    state.open_file("doc.pdf");
    wait_for(&mut state, |s| s.code.tools.ext.job.is_some());
    assert!(mark.exists(), "the document is being read");
    wait_for(&mut state, |s| !s.viewer_ext_pending());
    assert!(!mark.exists(), "reading it went well");

    assert!(state.pdf_page(1, state.pdf_size()).is_none(), "asked for");
    wait_for(&mut state, |s| {
        let pdf = &s.code.tools.ext.pdf;
        pdf.has_page(pdf.key(), 1, s.pdf_size())
    });
    for _ in 0..3 {
        state.poll_viewer_ext();
        assert!(mark.exists(), "the page has arrived and is not painted");
    }
    // A frame without it, and a view with it that never got to the screen.
    state.frame_begins();
    state.frame_presented();
    assert!(mark.exists());
    state.frame_begins();
    assert!(state.pdf_page(1, state.pdf_size()).is_some());
    state.poll_viewer_ext();
    assert!(mark.exists(), "a hidden window paints nothing");
    // The frame that shows it.
    state.frame_begins();
    assert!(state.pdf_page(1, state.pdf_size()).is_some());
    state.frame_presented();
    assert!(!mark.exists());

    // A quit in the middle is no crash.
    state.pdf_zoom_actual();
    state.pdf_zoom_in();
    let size = state.pdf_size();
    assert!(state.pdf_page(1, size).is_none());
    wait_for(&mut state, |s| s.code.tools.ext.job.is_some());
    assert!(mark.exists());
    state.end_documents();
    assert!(!mark.exists());
}

/// A page that arrives just as the person turns to another file is never painted.
#[test]
fn a_picture_that_nobody_shows_leaves_no_mark() {
    let (mut state, dir) = open_pdf("pdf-unshown", &make_pdf(1));
    fs::write(dir.join("workspace").join("b.txt"), "b").expect("text");
    let mark = mark_of(&state, "doc.pdf");
    wait_for(&mut state, |s| {
        s.viewer_pdf().is_some_and(|p| p.pages == Some(1))
    });
    let page = |state: &State| {
        let (key, size) = (state.code.tools.ext.pdf.key().to_owned(), state.pdf_size());
        crate::viewer_ext::Outcome::PdfPage {
            key,
            page: 1,
            size,
            result: Ok(crate::PdfPage {
                bitmap: std::sync::Arc::new(crate::DocumentBitmap {
                    width: 1,
                    height: 1,
                    rgba: vec![0; 4],
                }),
                dpi: 144,
            }),
        }
    };
    // It arrives for a document that is gone from the viewer.
    let late = page(&state);
    let viewer = state.preview.viewer.take();
    state.poll_viewer_ext();
    assert!(!state.apply_ext_outcome(late), "nobody takes it");
    state.preview.viewer = viewer;

    // It was taken, and the person leaves before a frame had it.
    wait_for(&mut state, |s| {
        s.viewer_pdf().is_some_and(|p| p.pages == Some(1))
    });
    assert!(state.pdf_page(1, state.pdf_size()).is_none(), "asked for");
    wait_for(&mut state, |s| !s.viewer_ext_pending());
    assert!(mark.exists(), "drawn and not painted");
    state.open_file("b.txt");
    wait_for(&mut state, |s| {
        s.preview.viewer.as_ref().is_some_and(|v| v.path == "b.txt")
    });
    state.poll_viewer_ext();
    assert!(!mark.exists());
}

#[test]
fn only_the_last_of_several_zoom_steps_is_drawn() {
    let (mut state, _dir) = open_pdf("pdf-zoom-steps", &make_pdf(3));
    wait_for(&mut state, |s| {
        s.viewer_pdf().is_some_and(|p| p.pages == Some(3))
    });
    state.pdf_zoom_actual();
    let mut sizes = Vec::new();
    for _ in 0..4 {
        let size = state.pdf_size();
        assert!(state.pdf_page(1, size).is_none(), "asked for");
        sizes.push(size);
        state.pdf_zoom_in();
    }
    let last = state.pdf_size();
    sizes.retain(|size| *size != last);
    assert!(!sizes.is_empty());
    wait_for(&mut state, |s| s.pdf_page(1, last).is_some());
    wait_for(&mut state, |s| !s.viewer_ext_pending());
    for size in sizes {
        let pdf = &state.code.tools.ext.pdf;
        let drawn = pdf.has_page(pdf.key(), 1, size);
        assert!(!drawn, "{size:?} was no longer on screen");
    }
}

/// A failure that says nothing about the document is not kept as the document's.
#[test]
fn a_helper_that_did_not_start_is_tried_again() {
    let (mut state, _dir) = open_pdf("pdf-retry", &make_pdf(1));
    wait_for(&mut state, |s| {
        s.viewer_pdf().is_some_and(|p| p.pages == Some(1))
    });
    let size = state.pdf_size();
    let fail = |state: &mut State, error| {
        state.apply_ext_outcome(crate::viewer_ext::Outcome::PdfPage {
            key: state.code.tools.ext.pdf.key().to_owned(),
            page: 1,
            size,
            result: Err(error),
        });
    };
    fail(&mut state, crate::DocumentError::Cancelled);
    let shown = state.viewer_pdf().expect("pdf");
    assert_eq!(shown.page_error, None, "nobody asked for it any more");
    fail(&mut state, crate::DocumentError::Unavailable);
    let shown = state.viewer_pdf().expect("pdf");
    assert_eq!(shown.page_error, Some(crate::DocumentError::Unavailable));
    assert!(state.viewer_ext_pending(), "it is to be tried again");
    state.code.tools.ext.retry_at = Some(std::time::Instant::now());
    wait_for(&mut state, |s| s.pdf_page(1, s.pdf_size()).is_some());
}

fn open_csv(tag: &str, text: &str) -> (State, TestDir) {
    let (mut state, dir) = fresh_state(tag);
    fs::write(dir.join("workspace").join("rows.csv"), text).expect("csv");
    state.open_file("rows.csv");
    wait_for(&mut state, |s| {
        s.preview
            .viewer
            .as_ref()
            .is_some_and(|v| v.path == "rows.csv")
    });
    state.toggle_table_view();
    assert!(state.viewer_table_active());
    (state, dir)
}

/// The text of a data cell of the open table.
fn table_cell(state: &State, row: usize, column: usize) -> Option<String> {
    let table = state.viewer_table_editable()?;
    table.cell(row, column).map(str::to_owned)
}

#[test]
fn table_cells_are_selected_edited_and_saved_without_leaving_the_table() {
    let (mut state, dir) = open_csv("table-cells", "name,note\nAda,first\nGrace,second\n");
    assert!(state.table_cells_editable());
    state.table_select(1, 1);
    assert_eq!(state.table_selection(), Some((1, 1)));
    state.handle_key(lumen_input::KeyInput::Enter);
    assert_eq!(state.table_cell_edit().expect("editing").text, "first");
    state.handle_key(lumen_input::KeyInput::Text("!".into()));
    assert_eq!(state.table_cell_edit().expect("editing").text, "first!");
    state.handle_key(lumen_input::KeyInput::Enter);
    assert!(state.table_cell_edit().is_none());
    assert_eq!(state.table_selection(), Some((2, 1)), "Enter moves down");
    assert!(
        state.viewer_table_active(),
        "the grid stays after the first edit"
    );
    assert_eq!(table_cell(&state, 0, 1).as_deref(), Some("first!"));

    // Typing on a selected cell replaces it; Escape drops a half-typed value.
    state.handle_key(lumen_input::KeyInput::Text("x".into()));
    assert_eq!(state.table_cell_edit().expect("editing").text, "x");
    state.handle_key(lumen_input::KeyInput::Escape);
    assert_eq!(table_cell(&state, 1, 1).as_deref(), Some("second"));

    // Header cells rename columns.
    state.table_select(0, 0);
    state.handle_key(lumen_input::KeyInput::Enter);
    state.handle_key(lumen_input::KeyInput::Text("Z".into()));
    state.handle_key(lumen_input::KeyInput::Tab);
    assert_eq!(
        state.viewer_table_editable().expect("table").columns[0],
        "nameZ"
    );

    assert!(state.table_save());
    wait_for(&mut state, |s| {
        s.code.editor.as_ref().is_some_and(|e| !e.dirty)
    });
    let disk = fs::read_to_string(dir.join("workspace/rows.csv")).expect("saved");
    assert_eq!(disk, "nameZ,note\nAda,first!\nGrace,second\n");
}

#[test]
fn table_edit_is_refused_when_the_table_is_capped() {
    let rows = lumen_editor::table::MAX_TABLE_ROWS + 10;
    let mut text = String::from("id,v\n");
    for index in 0..rows {
        text.push_str(&format!("{index},x\n"));
    }
    let (mut state, dir) = open_csv("table-capped", &text);
    state.table_select(1, 1);
    state.handle_key(lumen_input::KeyInput::Text("changed".into()));
    assert!(!state.table_commit_edit());
    assert!(!state.table_remove_row());
    assert!(!state.table_add_row());
    assert!(
        state.code.editor.is_none(),
        "a refused edit must not open the buffer"
    );
    drop(dir);
}

#[test]
fn a_notebook_opens_as_a_rendered_preview_and_other_json_stays_source() {
    let (mut state, dir) = fresh_state("notebook-preview");
    let work = dir.join("workspace");
    fs::write(
        work.join("a.ipynb"),
        r##"{"nbformat":4,"cells":[{"cell_type":"markdown","source":"# Hi"}]}"##,
    )
    .expect("notebook");
    fs::write(work.join("b.json"), r#"{"nbformat":4}"#).expect("json");
    state.open_file("a.ipynb");
    wait_for(&mut state, |s| {
        s.preview
            .viewer
            .as_ref()
            .is_some_and(|v| v.path == "a.ipynb")
    });
    assert!(state.preview.viewer_preview, "the notebook shows rendered");
    let lines = state.viewer_notebook_lines().expect("converted");
    assert_eq!(lines.first().map(String::as_str), Some("# Hi"));
    state.open_file("b.json");
    wait_for(&mut state, |s| {
        s.preview
            .viewer
            .as_ref()
            .is_some_and(|v| v.path == "b.json")
    });
    assert!(!state.preview.viewer_preview && state.viewer_notebook_lines().is_none());
    drop(dir);
}

const CELLS: &str = r##"{"nbformat":4,"nbformat_minor":5,"metadata":{},"cells":[{"cell_type":"markdown","id":"a","metadata":{},"source":["# Hi"]},{"cell_type":"code","id":"b","metadata":{},"execution_count":null,"source":["1 + 1"],"outputs":[]}]}"##;

/// A driver that answers every request with one line of text, standing in for a kernel.
#[cfg(unix)]
fn scripted_kernel(dir: &Path, reply: &str) -> (PathBuf, Vec<String>) {
    let script = dir.join("kernel.sh");
    fs::write(
        &script,
        format!(
            "n=0\nwhile IFS= read -r line; do n=$((n+1)); printf '%s\\n' '{reply}' | sed \"s/ID/$n/\"; done\n"
        ),
    )
    .expect("script");
    (
        "/bin/sh".into(),
        vec![script.to_string_lossy().into_owned()],
    )
}

fn open_notebook_file(state: &mut State, dir: &Path) -> PathBuf {
    let path = dir.join("workspace").join("run.ipynb");
    fs::write(&path, CELLS).expect("notebook");
    state.open_file("run.ipynb");
    wait_for(state, |s| {
        s.preview
            .viewer
            .as_ref()
            .is_some_and(|v| v.path == "run.ipynb")
    });
    path
}

#[test]
fn a_notebook_is_edited_as_cells_and_saved_as_a_notebook() {
    let (mut state, dir) = fresh_state("notebook-edit");
    let path = open_notebook_file(&mut state, &dir);
    state.enter_edit_mode();
    let editor = state.code.editor.as_mut().expect("editor");
    assert_eq!(editor.text, "# %% [markdown]\n# # Hi\n\n# %%\n1 + 1\n");
    editor.text = editor.text.replace("1 + 1", "2 + 2");
    editor.dirty = true;
    state.save_editor(false);
    wait_for(&mut state, |s| {
        !s.code.editor.as_ref().is_some_and(|editor| editor.dirty)
    });
    let saved = fs::read_to_string(&path).expect("saved");
    let book = lumen_editor::notebook::parse(&saved).expect("still a notebook");
    assert_eq!(book.cells[1].source, "2 + 2");
    assert!(saved.contains("\"id\": \"b\""), "{saved}");
    let (_, shown) = state.open_notebook().expect("preview follows the buffer");
    assert_eq!(shown.cells[1].source, "2 + 2");
}

#[cfg(unix)]
#[test]
fn running_cells_writes_the_kernels_outputs_into_the_notebook() {
    let (mut state, dir) = fresh_state("notebook-run");
    let path = open_notebook_file(&mut state, &dir);
    state.code.tools.ext.kernel.program = Some(scripted_kernel(
        &dir,
        r#"{"id": ID, "execution_count": 3, "outputs": [{"output_type": "stream", "name": "stdout", "text": "two"}]}"#,
    ));
    state.notebook_run(None);
    assert_eq!(state.notebook_running_cells().len(), 1);
    wait_for(&mut state, |s| s.notebook_running_cells().is_empty());
    let saved = fs::read_to_string(&path).expect("saved");
    let book = lumen_editor::notebook::parse(&saved).expect("notebook");
    assert_eq!(book.cells[1].count, Some(3));
    assert_eq!(
        book.cells[1].outputs,
        [lumen_editor::notebook::Output::Text("two".into())]
    );
    let (_, shown) = state.open_notebook().expect("shown");
    assert_eq!(shown.cells[1].count, Some(3));
    state.notebook_stop_kernel();
    assert!(!state.notebook_has_kernel());
}

#[cfg(unix)]
#[test]
fn a_missing_jupyter_says_how_to_get_it() {
    let (mut state, dir) = fresh_state("notebook-nojupyter");
    open_notebook_file(&mut state, &dir);
    state.code.tools.ext.kernel.program = Some((
        "/bin/sh".into(),
        vec![
            "-c".into(),
            r#"printf '%s\n' '{"fatal": "jupyter_client"}'"#.into(),
        ],
    ));
    state.notebook_run(Some(1));
    wait_for(&mut state, |s| !s.notebook_has_kernel());
    assert!(state.status.contains("jupyter_client"), "{}", state.status);
}
