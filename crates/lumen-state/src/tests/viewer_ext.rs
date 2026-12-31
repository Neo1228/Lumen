//! PDF, media and Mermaid viewer state with fake renderers on a private tool directory.

// The tests using these run on Unix only.
#![cfg_attr(
    not(unix),
    allow(unused_imports, dead_code, reason = "not used on this platform")
)]

use std::fs;
use std::path::{Path, PathBuf};

use super::support::*;
use crate::State;

fn png_bytes() -> Vec<u8> {
    lumen_editor::image_decode::encode_png(4, 3, &[200u8; 4 * 3 * 4]).expect("png")
}

#[cfg(unix)]
fn write_tool(dir: &Path, name: &str, script: &str) {
    use std::os::unix::fs::PermissionsExt;
    let path = dir.join(name);
    fs::write(&path, script).expect("write tool");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("chmod");
}

fn make_pdf(pages: usize) -> Vec<u8> {
    let mut bytes = b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\x00\n".to_vec();
    for n in 0..pages {
        bytes.extend(
            format!(
                "{} 0 obj\n<< /Type /Page /Parent 99 0 R >>\nendobj\n",
                n + 1
            )
            .as_bytes(),
        );
    }
    bytes
        .extend(format!("99 0 obj\n<< /Type /Pages /Count {pages} >>\nendobj\n%%EOF\n").as_bytes());
    bytes
}

fn open_pdf(tag: &str, pages: usize) -> (State, TestDir, PathBuf) {
    let (mut state, dir) = fresh_state(tag);
    fs::write(dir.join("workspace").join("doc.pdf"), make_pdf(pages)).expect("pdf");
    let tools = dir.join("tools");
    fs::create_dir_all(&tools).expect("tools dir");
    state.code.tools.ext.search_dirs = Some(vec![tools.clone()]);
    state.open_file("doc.pdf");
    wait_for(&mut state, |s| {
        s.preview
            .viewer
            .as_ref()
            .is_some_and(|v| v.path == "doc.pdf")
    });
    (state, dir, tools)
}

#[cfg(unix)]
#[test]
fn pdf_pages_render_navigate_zoom_and_toggle_thumbnails() {
    let (mut state, dir, tools) = open_pdf("pdf-render", 3);
    let fixture = dir.join("page.png");
    fs::write(&fixture, png_bytes()).expect("fixture");
    write_tool(
        &tools,
        "pdftoppm",
        &format!(
            "#!/bin/sh\nfor last; do :; done\ncp '{}' \"$last.png\"\n",
            fixture.display()
        ),
    );
    wait_for(&mut state, |s| {
        s.viewer_pdf().is_some_and(|p| p.pages == Some(3))
    });
    assert!(state.viewer_pdf().expect("pdf").renderer_available);

    // The first request queues the render; the page arrives on a later tick.
    assert!(state.pdf_page_png(1, 144).is_none());
    wait_for(&mut state, |s| {
        // A failed render is never retried: report its cause instead of waiting out the ceiling.
        let error = s.viewer_pdf().and_then(|p| p.error);
        assert_eq!(error, None, "pdf render failed");
        s.pdf_page_png(1, 144).is_some()
    });
    assert_eq!(state.viewer_pdf().expect("pdf").renderer, Some("pdftoppm"));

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
    assert_eq!(state.pdf_dpi(), 144);
    state.pdf_zoom_actual();
    assert_eq!(
        state.pdf_dpi(),
        144,
        "100% renders at twice the natural size"
    );

    assert!(!state.viewer_pdf().expect("pdf").thumbs);
    state.pdf_toggle_thumbs();
    assert!(state.viewer_pdf().expect("pdf").thumbs);
}

#[cfg(unix)]
#[test]
fn a_failing_renderer_reports_an_error_once() {
    let (mut state, _dir, tools) = open_pdf("pdf-fail", 1);
    write_tool(&tools, "pdftoppm", "#!/bin/sh\nexit 3\n");
    wait_for(&mut state, |s| {
        s.viewer_pdf().is_some_and(|p| p.pages.is_some())
    });
    let _ = state.pdf_page_png(1, 144);
    wait_for(&mut state, |s| {
        s.viewer_pdf().is_some_and(|p| p.error.is_some())
    });
    assert!(
        state
            .viewer_pdf()
            .expect("pdf")
            .error
            .expect("error")
            .contains("exited")
    );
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
