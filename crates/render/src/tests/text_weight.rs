#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "tests assert by unwrapping"
)]

use std::fmt::Write as _;

use lumen_ui::{Color, El, Size, build_scene};

use crate::headless::render_headless;

/// Canvas and body text of the stock palettes: (name, background, text).
const THEMES: [(&str, u8, u8); 2] = [("dark", 10, 218), ("light", 255, 46)];
const LINES: [&str; 4] = [
    "illilil hnmu minimum hill",
    "The quick brown fox, 0123456789",
    "다람쥐 헌 쳇바퀴에 타고파 작업 검토",
    "Lumen 편집기에서 agent 작업을 검토합니다",
];
const WIDTH: u32 = 300;

/// The paragraph drawn at `px` logical pixels and `scale`, as one grey byte per pixel.
fn paragraph(bg: u8, fg: u8, px: f32, scale: f32) -> Option<(u32, u32, Vec<u8>)> {
    let size = px * scale;
    let width = (WIDTH as f32 * scale) as u32;
    let height = (size * 2.0) as u32 * LINES.len() as u32;
    let grey = |v: u8| Color::rgb(v, v, v);
    let mut root = El::column()
        .size(Size::Fixed(width as f32), Size::Fixed(height as f32))
        .fill(grey(bg));
    for line in LINES {
        root = root.child(
            El::text(line, size, grey(fg))
                .size(Size::Fixed(width as f32), Size::Fixed((size * 2.0).floor())),
        );
    }
    let scene = build_scene(&root, width as f32, height as f32);
    let snap = render_headless(&scene, width, height).ok()?;
    let pixels = snap
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| p[1])
        .collect();
    Some((width, height, pixels))
}

/// Writes the paragraphs for measuring to `$LUMEN_TEXT_PROBE` (see
/// `scripts/perf/text_weight.py`).
#[test]
#[ignore = "writes pictures for scripts/perf/text_weight.py"]
fn write_text_weight_probe() {
    let dir =
        std::path::PathBuf::from(lumen_common::proc::login_env::var("LUMEN_TEXT_PROBE").unwrap());
    let mut index = String::new();
    for (theme, bg, fg) in THEMES {
        for px in [11.0, 12.0, 13.0, 14.0] {
            for scale in [1.0, 2.0] {
                let (w, h, pixels) = paragraph(bg, fg, px, scale).expect("a GPU adapter");
                let name = format!("{theme}-{px}-{scale}");
                std::fs::write(dir.join(format!("{name}.gray")), pixels).unwrap();
                writeln!(index, "{name} {w} {h} {bg} {fg}").unwrap();
            }
        }
    }
    std::fs::write(dir.join("index.txt"), index).unwrap();
}

/// Light text on dark gets more coverage than the same strokes dark on light, which is what
/// makes the two themes look alike once coverage is blended over sRGB values. Without the
/// correction in the glyph shader both cover exactly the same.
#[test]
fn light_text_is_thickened_more_than_dark_text() {
    let covered = |bg: u8, fg: u8| -> Option<f64> {
        let (_, _, pixels) = paragraph(bg, fg, 12.0, 1.0)?;
        let span = f64::from(fg) - f64::from(bg);
        Some(
            pixels
                .iter()
                .map(|&v| ((f64::from(v) - f64::from(bg)) / span).clamp(0.0, 1.0))
                .sum(),
        )
    };
    let [(_, dark_bg, dark_fg), (_, light_bg, light_fg)] = THEMES;
    let (Some(dark), Some(light)) = (covered(dark_bg, dark_fg), covered(light_bg, light_fg)) else {
        let required = lumen_common::proc::login_env::var_os("LUMEN_REQUIRE_GPU");
        assert!(
            required.is_none_or(|value| value != "1"),
            "no GPU adapter, and LUMEN_REQUIRE_GPU says this machine has one"
        );
        eprintln!("skipped: no GPU adapter");
        return;
    };
    let ratio = dark / light;
    assert!(
        (1.05..1.3).contains(&ratio),
        "dark/light coverage {ratio:.3}"
    );
}

/// A mapping that fails is an error of `prepare`, so the renderer keeps `prepared_size` unset and
/// the next frame prepares again. The mapping stands in: a working device does not fail one.
#[test]
fn a_failed_buffer_mapping_is_an_error_and_writes_nothing() {
    let mut written = false;
    let failed = glyphon::write_mapped(Err::<(), &str>("lost"), |()| written = true);
    assert_eq!(failed, Err(glyphon::PrepareError::BufferMap));
    assert!(!written);
    assert_eq!(
        glyphon::write_mapped(Ok::<(), &str>(()), |()| written = true),
        Ok(())
    );
    assert!(written);
}
