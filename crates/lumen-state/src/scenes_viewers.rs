//! Scenes of the workbench viewers: PDF pages, media cards, editable tables, Mermaid blocks, the
//! minimap, inline blame, the disk-conflict banner and the terminal chip row. Pictures are drawn
//! from fixed numbers, so a capture never depends on a renderer or a file on the machine.

use std::sync::Arc;

use lumen_editor::image_decode::encode_png;
use lumen_editor::media_info::{MediaInfo, MediaKind};
use lumen_editor::pdf::PdfInfo;
use lumen_workspace::worktree_scan::Blame;

use crate::State;
use crate::types::{FocusArea, ViewerState};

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

/// A page of a document: a heading bar, paragraphs as grey bars and one figure block.
fn page_png(w: u32, h: u32, page: usize) -> Vec<u8> {
    let mut canvas = Canvas::new(w, h, [252, 251, 248, 255]);
    let margin = w / 9;
    let line_h = (h / 66).max(2);
    canvas.rect(margin, margin, w * 5 / 9, line_h * 3, [52, 58, 70, 255]);
    let mut y = margin + line_h * 6;
    let mut seed = page as u32 * 7 + 3;
    while y + line_h * 2 < h - margin {
        seed = seed.wrapping_mul(1103515245).wrapping_add(12345);
        if (seed >> 16).is_multiple_of(9) {
            // A paragraph break and sometimes a figure.
            y += line_h * 2;
            if (seed >> 20).is_multiple_of(3) && y + line_h * 14 < h - margin {
                canvas.rect(margin, y, w - 2 * margin, line_h * 12, [218, 230, 246, 255]);
                canvas.frame(margin, y, w - 2 * margin, line_h * 12, [108, 142, 191, 255]);
                y += line_h * 14;
            }
            continue;
        }
        let length = (w - 2 * margin) * (60 + (seed >> 8) % 41) / 100;
        canvas.rect(margin, y, length, line_h, [150, 156, 166, 255]);
        y += line_h * 2;
    }
    canvas.png()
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

fn plain_viewer(path: &str, binary: bool, size: u64, lines: Vec<String>) -> ViewerState {
    ViewerState {
        rev: 1,
        path: path.to_owned(),
        is_binary: binary,
        size,
        lines: Arc::new(lines),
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
        self.viewer = Some(viewer);
        self.inspector_open = true;
        self.viewer_preview = false;
        self.set_focus(FocusArea::Viewer);
        self.scene_adopt_viewer();
    }

    /// A PDF with thumbnails open on page 3 of 12; `rendered` false leaves no renderer.
    pub(crate) fn scene_viewer_pdf(&mut self, rendered: bool, thumbs: bool) {
        self.tools.ext.search_dirs = Some(Vec::new());
        self.scene_viewer_file(plain_viewer(
            "docs/architecture-overview.pdf",
            true,
            482_113,
            vec![
                "00000000  25 50 44 46 2d 31 2e 37  0a 25 b5 b5 b5 b5 0a 31  |%PDF-1.7.%.....1|"
                    .into(),
            ],
        ));
        let info = PdfInfo {
            pages: 12,
            title: Some("Lumen architecture overview".into()),
            version: Some("1.7".into()),
            encrypted: false,
        };
        let mut pages = Vec::new();
        if rendered {
            pages.push(((3, 144), Arc::new(page_png(306, 396, 3))));
            for page in 1..=12 {
                pages.push((
                    (page, crate::viewer_ext::THUMB_DPI),
                    Arc::new(page_png(51, 66, page)),
                ));
            }
        }
        self.tools
            .ext
            .pdf
            .seed("docs/architecture-overview.pdf", info, 3, thumbs, pages);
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
        self.tools.ext.media.seed(path, Some(info));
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
            if let Some(edit) = self.tools.table.editing.as_mut() {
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
        self.tools.ext.search_dirs = Some(Vec::new());
        self.tools.ext.mermaid.set(drawn, Ok(Some(diagram_png())));
        self.tools.ext.mermaid.set(kept, Ok(None));
        self.scene_viewer_file(plain_viewer("docs/pipeline.md", false, 330, lines));
        self.viewer_preview = true;
    }

    /// A source file in the editor with the minimap and the inline blame of the caret line.
    pub(crate) fn scene_editor_minimap_blame(&mut self, blame: bool) {
        self.set_editor_minimap(true);
        if blame {
            self.set_editor_inline_blame(true);
        }
        self.scene_open_file("crates/framework/src/lib.rs");
        if blame && let Some(path) = self.viewer.as_ref().map(|viewer| viewer.path.clone()) {
            if let Some(viewer) = self.viewer.as_mut() {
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
        self.tools.prompt = Some(crate::EditPrompt::Conflict);
    }

    /// Recent pasted images as chips above the terminal grid.
    pub(crate) fn scene_terminal_chips(&mut self) {
        self.scene_terminal_empty();
        let dir = crate::terminal::images::pasted_images_dir(&self.data_dir);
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
        self.term.recent_images = chips;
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
