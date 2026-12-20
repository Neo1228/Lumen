//! PDF, media and Mermaid viewer state with fake renderers on a private tool directory.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use lumen_editor::media_info::PlayerCommand;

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
    state.tools.ext.search_dirs = Some(vec![tools.clone()]);
    state.open_file("doc.pdf");
    wait_for(&mut state, |s| {
        s.viewer.as_ref().is_some_and(|v| v.path == "doc.pdf")
    });
    (state, dir, tools)
}

#[test]
fn pdf_without_a_renderer_shows_metadata_and_no_pages() {
    let (mut state, _dir, _tools) = open_pdf("pdf-no-tool", 3);
    wait_for(&mut state, |s| {
        s.viewer_pdf().is_some_and(|p| p.pages.is_some())
    });
    let pdf = state.viewer_pdf().expect("pdf");
    assert_eq!(pdf.pages, Some(3));
    assert!(!pdf.renderer_available);
    assert_eq!(pdf.version.as_deref(), Some("1.4"));
    assert!(state.pdf_page_png(1, 144).is_none());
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
    wait_for(&mut state, |s| s.pdf_page_png(1, 144).is_some());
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

static LAUNCHED: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn record_launch(command: &PlayerCommand) -> Result<(), String> {
    LAUNCHED
        .lock()
        .map_err(|err| err.to_string())?
        .push(format!("{} {}", command.program, command.args.join(" ")));
    Ok(())
}

fn wav(seconds: u32) -> Vec<u8> {
    let rate = 8000u32;
    let data = vec![0u8; (rate * seconds) as usize];
    let mut out = b"RIFF".to_vec();
    out.extend((36 + data.len() as u32).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(rate.to_le_bytes());
    out.extend(rate.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(8u16.to_le_bytes());
    out.extend(b"data");
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(data);
    out
}

#[test]
fn media_card_reads_the_header_and_play_uses_the_default_player() {
    let (mut state, dir) = fresh_state("media-card");
    fs::write(dir.join("workspace").join("clip.wav"), wav(3)).expect("wav");
    state.tools.ext.launcher = record_launch;
    state.open_file("clip.wav");
    wait_for(&mut state, |s| {
        s.viewer_media().is_some_and(|m| m.info.is_some())
    });
    let card = state.viewer_media().expect("card");
    let info = card.info.expect("read").expect("recognised");
    assert_eq!(info.format, "WAV");
    assert_eq!(info.duration_ms, Some(3000));
    assert_eq!(info.rate_hz, Some(8000));
    assert!(state.media_play());
    let launched = LAUNCHED.lock().expect("lock");
    assert!(
        launched.iter().any(|line| line.ends_with("clip.wav")),
        "{launched:?}"
    );
}

#[cfg(unix)]
#[test]
fn mermaid_blocks_render_through_mmdc_and_fall_back_without_it() {
    let (mut state, dir) = fresh_state("mermaid-view");
    let tools = dir.join("tools");
    fs::create_dir_all(&tools).expect("tools");
    state.tools.ext.search_dirs = Some(vec![tools.clone()]);
    let source = "graph TD\n  A-->B";

    // No mmdc: the block asks once, learns the tool is missing and keeps the code block.
    assert!(matches!(
        state.mermaid_block(source),
        crate::MermaidBlockView::Pending
    ));
    wait_for(&mut state, |s| {
        matches!(
            s.mermaid_block(source),
            crate::MermaidBlockView::Unavailable
        )
    });
    let before = state.mermaid_revision();

    let fixture = dir.join("diagram.png");
    fs::write(&fixture, png_bytes()).expect("fixture");
    write_tool(
        &tools,
        "mmdc",
        &format!(
            "#!/bin/sh\nwhile [ $# -gt 0 ]; do if [ \"$1\" = \"-o\" ]; then out=\"$2\"; fi; shift; done\ncp '{}' \"$out\"\n",
            fixture.display()
        ),
    );
    let other = "graph LR\n  X-->Y";
    assert!(matches!(
        state.mermaid_block(other),
        crate::MermaidBlockView::Pending
    ));
    wait_for(&mut state, |s| {
        matches!(s.mermaid_block(other), crate::MermaidBlockView::Ready(_))
    });
    assert!(state.mermaid_revision() > before);
}

fn open_csv(tag: &str, text: &str) -> (State, TestDir) {
    let (mut state, dir) = fresh_state(tag);
    fs::write(dir.join("workspace").join("rows.csv"), text).expect("csv");
    state.open_file("rows.csv");
    wait_for(&mut state, |s| {
        s.viewer.as_ref().is_some_and(|v| v.path == "rows.csv")
    });
    state.toggle_table_view();
    assert!(state.viewer_table_active());
    (state, dir)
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
    assert_eq!(state.viewer_table_cell(0, 1).as_deref(), Some("first!"));

    // Typing on a selected cell replaces it; Escape drops a half-typed value.
    state.handle_key(lumen_input::KeyInput::Text("x".into()));
    assert_eq!(state.table_cell_edit().expect("editing").text, "x");
    state.handle_key(lumen_input::KeyInput::Escape);
    assert_eq!(state.viewer_table_cell(1, 1).as_deref(), Some("second"));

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
    wait_for(&mut state, |s| s.editor.as_ref().is_some_and(|e| !e.dirty));
    let disk = fs::read_to_string(dir.join("workspace/rows.csv")).expect("saved");
    assert_eq!(disk, "nameZ,note\nAda,first!\nGrace,second\n");
}

#[test]
fn table_rows_and_columns_are_added_and_removed_around_the_selection() {
    let (mut state, _dir) = open_csv("table-shape", "a,b\n1,2\n3,4\n");
    state.table_select(1, 0);
    assert!(state.table_add_row());
    let table = state.viewer_table_editable().expect("table");
    assert_eq!(table.rows.len(), 3);
    assert_eq!(
        table.rows[1],
        vec!["", ""],
        "a new row follows the selected one"
    );
    assert!(state.table_add_column());
    let table = state.viewer_table_editable().expect("table");
    assert_eq!(table.columns.len(), 3);
    assert_eq!(table.columns[1], "column3");
    assert!(state.table_remove_column());
    assert_eq!(
        state.viewer_table_editable().expect("table").columns.len(),
        2
    );
    let (row, _) = state.table_selection().expect("selection");
    state.table_select(row, 0);
    assert!(state.table_remove_row());
    assert_eq!(state.viewer_table_editable().expect("table").rows.len(), 2);
    state.table_select(0, 0);
    assert!(!state.table_remove_row(), "the header row stays");
}

#[test]
fn json_tables_stay_read_only() {
    let (mut state, dir) = fresh_state("table-json");
    fs::write(dir.join("workspace/d.json"), r#"[{"a":1}]"#).expect("json");
    state.open_file("d.json");
    wait_for(&mut state, |s| {
        s.viewer.as_ref().is_some_and(|v| v.path == "d.json")
    });
    state.toggle_table_view();
    assert!(state.viewer_table_active());
    assert!(!state.table_cells_editable());
    state.table_select(0, 0);
    assert!(!state.table_begin_edit());
}

#[cfg(unix)]
#[test]
fn pdf_scroll_pages_at_edges_and_the_thumbnail_strip_scrolls() {
    let (mut state, dir, tools) = open_pdf("pdf-scroll", 6);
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
        s.viewer_pdf().is_some_and(|p| p.pages == Some(6))
    });
    state.pdf_goto(2);
    // 4x as tall as the viewport: 2000 content in an 800 window leaves 1200 of scroll.
    state.report_viewer_extent("doc.pdf", 2000.0, 800.0);
    // Scrolling down past the page bottom turns to page 3 (and its scroll restarts at the top).
    state.scroll_viewer_wheel(-1400.0);
    assert_eq!(state.viewer_pdf().expect("pdf").page, 3);
    assert_eq!(state.viewer_scroll, 0.0);
    // Scrolling up at the top of page 3 lands at the bottom of page 2.
    state.report_viewer_extent("doc.pdf", 2000.0, 800.0);
    state.scroll_viewer_wheel(20.0);
    assert_eq!(state.viewer_pdf().expect("pdf").page, 2);
    assert!(state.pdf_bottom_pending());
    // The next wheel consumes the bottom anchor before scrolling up from there.
    state.report_viewer_extent("doc.pdf", 2000.0, 800.0);
    state.scroll_viewer_wheel(100.0);
    assert!(!state.pdf_bottom_pending());
    assert_eq!(state.viewer_pdf().expect("pdf").page, 2);
    assert_eq!(state.viewer_scroll, 1100.0);
    // A downward wheel from the bottom turns forward again.
    state.scroll_viewer_wheel(-200.0);
    assert_eq!(state.viewer_pdf().expect("pdf").page, 3);
    assert_eq!(state.viewer_scroll, 0.0);
    // The thumbnail strip follows the page (page 3 at the top until the view reports its height).
    assert_eq!(state.viewer_pdf().expect("pdf").thumb_top, 2);
    state.report_pdf_thumbs_visible(2);
    assert!(state.pdf_scroll_thumbs(-40.0));
    assert_eq!(state.viewer_pdf().expect("pdf").thumb_top, 3);
    for _ in 0..8 {
        state.pdf_scroll_thumbs(-40.0);
    }
    assert_eq!(
        state.viewer_pdf().expect("pdf").thumb_top,
        4,
        "clamped at the last window"
    );
    assert!(!state.pdf_scroll_thumbs(-40.0));
    assert!(state.pdf_scroll_thumbs(40.0));
    assert_eq!(state.viewer_pdf().expect("pdf").thumb_top, 3);
    // Going to the last page brings the strip window along.
    state.pdf_goto(6);
    assert_eq!(state.viewer_pdf().expect("pdf").thumb_top, 4);
    state.pdf_goto(1);
    assert_eq!(state.viewer_pdf().expect("pdf").thumb_top, 0);
}
