//! Scenes of the workbench viewers: PDF pages, media cards, editable tables, Mermaid blocks, the
//! minimap, inline blame, the disk-conflict banner and the terminal chip row. Pictures are drawn
//! from fixed numbers, so a capture never depends on a renderer or a file on the machine.

use std::sync::Arc;

use lumen_documents::PageSize;
use lumen_editor::image_decode::encode_png;
use lumen_editor::media_info::{MediaInfo, MediaKind};
use lumen_workspace::worktree_scan::Blame;

use crate::State;
use crate::types::{FocusArea, ViewerState};
use crate::viewer_ext::PdfSize;

type Rgba = [u8; 4];

/// A canvas of straight-alpha RGBA pixels.
struct Canvas {
    w: u32,
    h: u32,
    px: Vec<u8>,
}

impl Canvas {
    fn new(w: u32, h: u32, fill: Rgba) -> Self {
        let mut px = Vec::with_capacity((w * h * 4) as usize);
        for _ in 0..w * h {
            px.extend_from_slice(&fill);
        }
        Self { w, h, px }
    }

    fn rect(&mut self, x: u32, y: u32, w: u32, h: u32, color: Rgba) {
        for yy in y..(y + h).min(self.h) {
            for xx in x..(x + w).min(self.w) {
                let at = ((yy * self.w + xx) * 4) as usize;
                self.px[at..at + 4].copy_from_slice(&color);
            }
        }
    }

    fn frame(&mut self, x: u32, y: u32, w: u32, h: u32, color: Rgba) {
        self.rect(x, y, w, 1, color);
        self.rect(x, y + h.saturating_sub(1), w, 1, color);
        self.rect(x, y, 1, h, color);
        self.rect(x + w.saturating_sub(1), y, 1, h, color);
    }

    fn png(&self) -> Vec<u8> {
        encode_png(self.w, self.h, &self.px).unwrap_or_default()
    }
}

/// A document of `count` letter-like pages: a heading, grey paragraph bars and a figure.
fn scene_pdf(count: usize) -> Vec<u8> {
    let kids: Vec<String> = (0..count).map(|at| format!("{} 0 R", 5 + at * 2)).collect();
    let mut objects = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        format!(
            "<< /Type /Pages /Kids [{}] /Count {count} >>",
            kids.join(" ")
        ),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_owned(),
        "<< /Title (Lumen architecture overview) >>".to_owned(),
    ];
    for page in 0..count {
        let content = scene_page(page + 1);
        objects.push(format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 306 396] /Contents {} 0 R \
             /Resources << /Font << /F1 3 0 R >> >> >>",
            6 + page * 2
        ));
        objects.push(format!(
            "<< /Length {} >>\nstream\n{content}\nendstream",
            content.len()
        ));
    }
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
        "trailer\n<< /Size {} /Root 1 0 R /Info 4 0 R >>\nstartxref\n{table}\n%%EOF\n",
        objects.len() + 1
    ));
    out.into_bytes()
}

fn scene_page(page: usize) -> String {
    let mut content = format!("BT /F1 16 Tf 34 350 Td (Section {page}) Tj ET\n0.62 g\n");
    for line in 0..14 {
        let width = 150 + (page * 31 + line * 47) % 90;
        content.push_str(&format!("34 {} {width} 5 re f\n", 326 - line * 12));
    }
    content.push_str("0.85 0.9 0.96 rg\n34 60 238 90 re f\n");
    content
}

/// A small flowchart: three boxes joined by arrows, transparent around them (2x of 360x120).
fn diagram_png() -> Vec<u8> {
    let (w, h) = (720u32, 240u32);
    let mut canvas = Canvas::new(w, h, [0, 0, 0, 0]);
    let fill = [218, 232, 252, 255];
    let edge = [108, 142, 191, 255];
    let line = [140, 146, 156, 255];
    for (index, x) in [40u32, 300, 560].into_iter().enumerate() {
        canvas.rect(x, 80, 120, 80, fill);
        canvas.frame(x, 80, 120, 80, edge);
        canvas.frame(x + 1, 81, 118, 78, edge);
        canvas.rect(x + 28, 112, 64, 8, [120, 130, 150, 255]);
        canvas.rect(x + 28, 130, 40 + index as u32 * 8, 8, [120, 130, 150, 255]);
    }
    for (from, to) in [(160u32, 300u32), (420, 560)] {
        canvas.rect(from, 119, to - from - 8, 2, line);
        canvas.rect(to - 10, 113, 2, 14, line);
        canvas.rect(to - 8, 116, 2, 8, line);
    }
    canvas.png()
}

/// Straight-alpha pixels of a coloured test card, for the image diff scenes.
fn card_image(
    w: u32,
    h: u32,
    tint: [u8; 3],
    bars: u32,
) -> lumen_editor::image_decode::DecodedImage {
    let mut canvas = Canvas::new(w, h, [tint[0], tint[1], tint[2], 255]);
    for index in 0..bars {
        let bar_h = h / (bars * 2).max(1);
        let y = bar_h + index * bar_h * 2;
        canvas.rect(
            w / 8,
            y,
            w * 3 / 4 - index * (w / 12),
            bar_h,
            [250, 250, 250, 235],
        );
    }
    canvas.rect(w - w / 5, h / 8, w / 8, w / 8, [240, 190, 70, 255]);
    lumen_editor::image_decode::DecodedImage {
        width: w,
        height: h,
        rgba: canvas.px,
    }
}

/// A small bar chart, as a notebook cell would draw it.
const CHART_PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAUAAAACWCAYAAACvgFEsAAADjElEQVR42u3UsQ2AMBAEwa+SwBEFUAY1up0nduYM0M1KFLCcf6sBIJTyCwAIIAAIIACsHPf8xCeAAARQAAEIoAACEEABBCCAAghAAAUQgAAKIAABFEAAAiiAAATQtAAEEAAEEAAEEAAEEIAACiDg4OwhgICDs4cAAg7OHgIIODh7CCDg4OwhgICDs4cAAg7OHgIICKA9BBAQQHsIICCA9hBAQADtIYCAANpDAOHgBNAeAggHJ4D2EEA4OAG0hwDCwQmgPQQQDk4A7SGAcHACaA8BhIMTQHsIIBycANpDAOHgXjw4HgIICAcPAQSEg4cAAsLBQwAB4eAhgIBw8BBAQDh4CCAEUDh4CCAEUDh4CCAEUDh4CKCDs4dw8BBAB2cP4eAhgA7OHsLBQwANbA/h4CGABraHcPAQQAG0h3DwEEABtIdwuA8BFEB7CIf7EEABtIdwCCAE0B7CIYAOTgDtIRwC6OAE0B7CIYAOTgDtwUMAHZwA2oOHADo4AbQHDwF0cAJoDx4C6OAE0B48BNDBCaA9eAiggxNAe/AQQAcngMLBQwAdnIfKg4cACqCHyoOHAAqgh8qDhwAKoIfKg4cACqCHyoOHAAogDx48BFAAefDgIYACyIMHDwEUQB48eAigAPLgwUMABZAHDx4CaGAePHgIoIfKgwcPAfRQefDgIYAeKg8ePATQQ+XBQwAF0EPlwUMABdBD5cFDAOGh8uAhgALoofLgIYAG5sGDhwAamAcPHgJoYB48eAiggXnw4CGABubBg4cAGpgHDx4CaGAePHgIoIF58OAhgAbmwYOHABqYBw8eAmhgHjx4CKCBefDgIYAG5sGDhwAamAcPHgJoYB48eAiggXnw4CGABubBg4cAGpgHDx4CaGAePHgIoIF58OAhgDx48OAhgDx48OAhgDx48OAhgDx48OAhgDx48BBAAeTBg4cA+jE8ePAQQAPz4MFDAA3MgwcPATQwDx48BNDAPHjwEEAD8+DBQwANzIMHDwE0MA8ePATQwDx48BBAA/PgwUMADcyDBw8BNDAPHjwE0MA8ePAQQAPz4MFDAA3MgwcPATQwDx48BNDAPHjwEEAD8+DBQwANzIMHDwE0MA8ePATQwDx48BBAA/PgwUMADcyDBw8B5MGDB4/9AI7zap/P50v8BNDn8+UGsAEgFAEEIIAAIIAAIIAAIIAAIIAAIIAAIIAAIIAA8DsejuICSiVgwIwAAAAASUVORK5CYII=";

fn plain_viewer(path: &str, binary: bool, size: u64, lines: Vec<String>) -> ViewerState {
    ViewerState {
        rev: 1,
        path: path.to_owned(),
        is_binary: binary,
        size,
        lines: Arc::new(lines.into()),
        image_png: None,
        encoding: None,
        eol: None,
        truncated: false,
        search: String::new(),
        search_matches: Vec::new(),
        search_index: 0,
        selected_line: None,
    }
}

impl State {
    fn scene_viewer_file(&mut self, viewer: ViewerState) {
        self.preview.viewer = Some(viewer);
        self.layout.inspector_open = true;
        self.preview.viewer_preview = false;
        self.set_focus(FocusArea::Viewer);
        self.scene_adopt_viewer();
    }

    /// A notebook with rendered Markdown, run code cells, a picture and a failing cell.
    pub(crate) fn scene_viewer_notebook(&mut self) {
        let book = serde_json::json!({
            "nbformat": 4,
            "nbformat_minor": 5,
            "metadata": {"kernelspec": {"name": "python3", "language": "python"}},
            "cells": [
                {"cell_type": "markdown", "id": "a", "metadata": {},
                 "source": "## Weekly retries\n\nRetries per day after the **backoff fix**."},
                {"cell_type": "code", "id": "b", "metadata": {}, "execution_count": 1,
                 "source": "retries = [50, 90, 70, 120, 100, 135]\nprint(sum(retries))",
                 "outputs": [{"output_type": "stream", "name": "stdout", "text": "565\n"}]},
                {"cell_type": "code", "id": "c", "metadata": {}, "execution_count": 2,
                 "source": "plt.bar(range(6), retries)",
                 "outputs": [{"output_type": "display_data", "metadata": {},
                              "data": {"image/png": CHART_PNG}}]},
                {"cell_type": "code", "id": "d", "metadata": {}, "execution_count": null,
                 "source": "mean(retries)", "outputs": []},
            ],
        });
        let text = serde_json::to_string_pretty(&book).unwrap_or_default();
        self.scene_viewer_file(plain_viewer(
            "analysis/retries.ipynb",
            false,
            text.len() as u64,
            text.lines().map(str::to_owned).collect(),
        ));
        self.preview.viewer_preview = true;
    }

    /// A PDF with thumbnails open on page 3 of 12, drawn by the same code as a real file;
    /// `locked` shows the card of a file that needs a password.
    pub(crate) fn scene_viewer_pdf(&mut self, locked: bool, thumbs: bool) {
        self.scene_viewer_file(plain_viewer(
            "docs/architecture-overview.pdf",
            true,
            482_113,
            vec![
                "00000000  25 50 44 46 2d 31 2e 37  0a 25 b5 b5 b5 b5 0a 31  |%PDF-1.7.%.....1|"
                    .into(),
            ],
        ));
        let document = if locked {
            Err(lumen_documents::Error::Password)
        } else {
            lumen_documents::load_pdf(scene_pdf(12), &lumen_documents::Cancel::default())
        };
        let mut pages = Vec::new();
        if let Ok(document) = &document {
            let full = PdfSize::Page(PageSize {
                dpi: 144,
                width: 2048,
                height: lumen_documents::MAX_SIDE,
            });
            let shown = std::iter::once((3, full));
            let thumbnails = (1..=12).map(|page| (page, PdfSize::Thumb));
            for (page, size) in shown.chain(thumbnails) {
                if let Ok(drawn) =
                    document.render(page, size.pixels(), &lumen_documents::Cancel::default())
                {
                    pages.push(((page, size), Arc::new(drawn)));
                }
            }
        }
        self.code
            .tools
            .ext
            .pdf
            .seed("docs/architecture-overview.pdf", document, 3, thumbs, pages);
    }

    /// A PDF that Lumen closed on, which waits for the person.
    pub(crate) fn scene_viewer_held(&mut self) {
        self.scene_viewer_pdf(true, false);
        self.hold_viewed_document();
    }

    /// Audio or video file card with header metadata.
    pub(crate) fn scene_viewer_media(&mut self, video: bool) {
        let (path, size, info) = if video {
            (
                "media/release-walkthrough.mp4",
                48_318_204,
                MediaInfo {
                    kind: Some(MediaKind::Video),
                    format: "MP4 (H.264)".into(),
                    duration_ms: Some(184_000),
                    width: Some(1920),
                    height: Some(1080),
                    title: Some("Release walkthrough".into()),
                    ..MediaInfo::default()
                },
            )
        } else {
            (
                "media/standup-notes.wav",
                5_292_044,
                MediaInfo {
                    kind: Some(MediaKind::Audio),
                    format: "WAV".into(),
                    duration_ms: Some(30_000),
                    rate_hz: Some(44_100),
                    channels: Some(2),
                    ..MediaInfo::default()
                },
            )
        };
        self.scene_viewer_file(plain_viewer(
            path,
            true,
            size,
            vec!["00000000  52 49 46 46".into()],
        ));
        self.code.tools.ext.media.seed(path, Some(info));
    }

    /// An editable CSV with one selected cell, or (`editing`) one being typed into.
    pub(crate) fn scene_viewer_csv(&mut self, editing: bool) {
        let rows = [
            "name,role,team,city",
            "Ada Lovelace,Engineer,Core,London",
            "Grace Hopper,Admiral,Compilers,New York",
            "Katherine Johnson,Analyst,Orbits,Hampton",
            "Margaret Hamilton,Lead,Flight,Boston",
            "Radia Perlman,Architect,Network,Seattle",
        ];
        self.scene_viewer_file(plain_viewer(
            "data/people.csv",
            false,
            rows.iter().map(|row| row.len() as u64 + 1).sum(),
            rows.iter().map(|row| (*row).to_owned()).collect(),
        ));
        self.toggle_table_view();
        self.table_select(2, 1);
        if editing {
            self.table_begin_edit();
            if let Some(edit) = self.code.tools.table.editing.as_mut() {
                edit.field.set_text("Rear Admiral");
                edit.field.move_line_end(false);
            }
        }
    }

    /// Markdown preview with a rendered diagram and a diagram the tool could not render.
    pub(crate) fn scene_viewer_mermaid(&mut self) {
        let drawn = "graph LR\n  Editor --> State --> View";
        let kept = "sequenceDiagram\n  User->>Lumen: open file";
        let lines: Vec<String> = [
            "# Rendering pipeline",
            "",
            "The editor hands text to state, and state hands rows to the view:",
            "",
            "```mermaid",
            "graph LR",
            "  Editor --> State --> View",
            "```",
            "",
            "Where `mmdc` is not installed the fence stays a code block:",
            "",
            "```mermaid",
            "sequenceDiagram",
            "  User->>Lumen: open file",
            "```",
        ]
        .iter()
        .map(|line| (*line).to_owned())
        .collect();
        self.code.tools.ext.search_dirs = Some(Vec::new());
        self.code
            .tools
            .ext
            .mermaid
            .set(drawn, Ok(Some(diagram_png())));
        self.code.tools.ext.mermaid.set(kept, Ok(None));
        self.scene_viewer_file(plain_viewer("docs/pipeline.md", false, 330, lines));
        self.preview.viewer_preview = true;
    }

    /// A Markdown preview holding one already drawn Mermaid diagram of `source`.
    #[cfg(any(test, feature = "test-support"))]
    pub fn preview_drawn_diagram(&mut self, source: &str) {
        let lines: Vec<String> = std::iter::once("```mermaid")
            .chain(source.lines())
            .chain(std::iter::once("```"))
            .map(str::to_owned)
            .collect();
        self.code.tools.ext.search_dirs = Some(Vec::new());
        self.code
            .tools
            .ext
            .mermaid
            .set(source, Ok(Some(diagram_png())));
        self.scene_viewer_file(plain_viewer("docs/diagram.md", false, 330, lines));
        self.preview.viewer_preview = true;
    }

    /// A source file in the editor with the minimap and the inline blame of the caret line.
    pub(crate) fn scene_editor_minimap_blame(&mut self, blame: bool) {
        self.set_editor_minimap(true);
        if blame {
            self.set_editor_inline_blame(true);
        }
        self.scene_open_file("crates/framework/src/lib.rs");
        if blame
            && let Some(path) = self
                .preview
                .viewer
                .as_ref()
                .map(|viewer| viewer.path.clone())
        {
            if let Some(viewer) = self.preview.viewer.as_mut() {
                viewer.selected_line = Some(24);
            }
            let when = self.display_now_secs().saturating_sub(3 * 86_400 + 600);
            self.seed_inline_blame(
                &path,
                25,
                Blame {
                    author: "Ada Lovelace".into(),
                    time: when,
                    summary: "Keep the frame loop allocation free".into(),
                    commit: "a1b2c3d".into(),
                },
            );
        }
    }

    /// A dirty buffer whose file changed on disk: the banner with Compare, Reload, Overwrite
    /// and Keep.
    pub(crate) fn scene_editor_conflict(&mut self) {
        self.scene_open_file("crates/framework/src/lib.rs");
        self.enter_edit_mode();
        self.handle_key(lumen_input::KeyInput::Text("// local edit ".into()));
        self.code.tools.prompt = Some(crate::EditPrompt::Conflict);
    }

    /// The line that asks about a language server of the project.
    pub(crate) fn scene_editor_tool_question(&mut self) {
        self.scene_open_file("crates/framework/src/lib.rs");
        self.scene_tool_question();
    }

    /// The line that says that dependencies are missing.
    pub(crate) fn scene_editor_tool_notice(&mut self) {
        self.scene_open_file("crates/framework/src/lib.rs");
        self.scene_tool_notice();
    }

    /// Recent pasted images as chips above the terminal grid.
    pub(crate) fn scene_terminal_chips(&mut self) {
        self.scene_terminal_empty();
        let dir = crate::terminal::images::pasted_images_dir(&self.host.data_dir);
        let _ = std::fs::create_dir_all(&dir);
        let mut chips = Vec::new();
        for (name, tint, bars) in [
            ("screenshot-checkout.png", [56, 94, 160], 3),
            ("error-dialog.png", [150, 60, 60], 2),
            ("mockup.png", [60, 120, 90], 4),
        ] {
            let image = card_image(96, 64, tint, bars);
            let path = dir.join(name);
            if std::fs::write(&path, encode_png(96, 64, &image.rgba).unwrap_or_default()).is_ok() {
                chips.push(crate::terminal::images::TerminalImageChip {
                    path,
                    label: name.to_owned(),
                });
            }
        }
        self.terms.term.recent_images = chips;
    }
}

/// Before and after pictures of the image diff scenes: a card that gained a bar and changed hue.
pub(crate) fn image_diff_pair() -> (
    lumen_editor::image_decode::DecodedImage,
    lumen_editor::image_decode::DecodedImage,
) {
    (
        card_image(240, 160, [58, 96, 150], 3),
        card_image(280, 160, [48, 122, 120], 4),
    )
}
