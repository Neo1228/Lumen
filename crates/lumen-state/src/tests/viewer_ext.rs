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

fn sample_pdf(pages: usize) -> Vec<u8> {
    let mut bytes = b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\x00\n".to_vec();
    for n in 0..pages {
        bytes.extend(format!("{} 0 obj\n<< /Type /Page /Parent 99 0 R >>\nendobj\n", n + 1).as_bytes());
    }
    bytes.extend(b"99 0 obj\n<< /Type /Pages /Count 3 >>\nendobj\n%%EOF\n");
    bytes
}

fn open_pdf(tag: &str, pages: usize) -> (State, TestDir, PathBuf) {
    let (mut state, dir) = fresh_state(tag);
    fs::write(dir.join("workspace").join("doc.pdf"), sample_pdf(pages)).expect("pdf");
    let tools = dir.join("tools");
    fs::create_dir_all(&tools).expect("tools dir");
    state.tools.ext.search_dirs = Some(vec![tools.clone()]);
    state.open_file("doc.pdf");
    wait_for(&mut state, |s| s.viewer.as_ref().is_some_and(|v| v.path == "doc.pdf"));
    (state, dir, tools)
}

#[test]
fn pdf_without_a_renderer_shows_metadata_and_no_pages() {
    let (mut state, _dir, _tools) = open_pdf("pdf-no-tool", 3);
    wait_for(&mut state, |s| s.viewer_pdf().is_some_and(|p| p.pages.is_some()));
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
        &format!("#!/bin/sh\nfor last; do :; done\ncp '{}' \"$last.png\"\n", fixture.display()),
    );
    wait_for(&mut state, |s| s.viewer_pdf().is_some_and(|p| p.pages == Some(3)));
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
    assert_eq!(state.viewer_pdf().expect("pdf").page, 3, "clamped at the last page");
    state.pdf_first();
    state.pdf_prev();
    assert_eq!(state.viewer_pdf().expect("pdf").page, 1);
    state.pdf_goto(99);
    assert_eq!(state.viewer_pdf().expect("pdf").page, 3);

    state.pdf_zoom_in();
    assert_eq!(state.viewer_pdf().expect("pdf").zoom, crate::PdfZoom::Percent(125));
    state.pdf_zoom_out();
    state.pdf_zoom_out();
    assert_eq!(state.viewer_pdf().expect("pdf").zoom, crate::PdfZoom::Percent(75));
    state.pdf_zoom_fit_page();
    assert_eq!(state.viewer_pdf().expect("pdf").zoom, crate::PdfZoom::FitPage);
    state.pdf_zoom_fit_width();
    assert_eq!(state.pdf_dpi(), 144);
    state.pdf_zoom_actual();
    assert_eq!(state.pdf_dpi(), 144, "100% renders at twice the natural size");

    assert!(!state.viewer_pdf().expect("pdf").thumbs);
    state.pdf_toggle_thumbs();
    assert!(state.viewer_pdf().expect("pdf").thumbs);
}

#[cfg(unix)]
#[test]
fn a_failing_renderer_reports_an_error_once() {
    let (mut state, _dir, tools) = open_pdf("pdf-fail", 1);
    write_tool(&tools, "pdftoppm", "#!/bin/sh\nexit 3\n");
    wait_for(&mut state, |s| s.viewer_pdf().is_some_and(|p| p.pages.is_some()));
    let _ = state.pdf_page_png(1, 144);
    wait_for(&mut state, |s| s.viewer_pdf().is_some_and(|p| p.error.is_some()));
    assert!(state.viewer_pdf().expect("pdf").error.expect("error").contains("exited"));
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
    wait_for(&mut state, |s| s.viewer_media().is_some_and(|m| m.info.is_some()));
    let card = state.viewer_media().expect("card");
    let info = card.info.expect("read").expect("recognised");
    assert_eq!(info.format, "WAV");
    assert_eq!(info.duration_ms, Some(3000));
    assert_eq!(info.sample_rate, Some(8000));
    assert!(state.media_play());
    let launched = LAUNCHED.lock().expect("lock");
    assert!(launched.iter().any(|line| line.ends_with("clip.wav")), "{launched:?}");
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
    assert!(matches!(state.mermaid_block(source), crate::MermaidBlockView::Pending));
    wait_for(&mut state, |s| matches!(s.mermaid_block(source), crate::MermaidBlockView::Unavailable));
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
    assert!(matches!(state.mermaid_block(other), crate::MermaidBlockView::Pending));
    wait_for(&mut state, |s| matches!(s.mermaid_block(other), crate::MermaidBlockView::Ready(_)));
    assert!(state.mermaid_revision() > before);
}
