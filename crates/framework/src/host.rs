//! The real clipboard and text measure, installed for logic crates that only know the
//! `lumen-input` traits.

use std::sync::Arc;

use lumen_input::{Clipboard, TextMeasure};

#[derive(Debug)]
struct SystemClipboard;

impl Clipboard for SystemClipboard {
    fn set_text(&self, text: &str) -> bool {
        crate::set_clipboard(text)
    }

    fn text(&self) -> Option<String> {
        arboard::Clipboard::new().ok()?.get_text().ok()
    }
}

#[derive(Debug)]
struct RendererMeasure;

impl TextMeasure for RendererMeasure {
    fn width(&self, text: &str, size: f32, mono: bool, bold: bool) -> f32 {
        lumen_render::measure_text(text, size, mono, bold)
    }

    fn width_weight(&self, text: &str, size: f32, mono: bool, weight: u16) -> f32 {
        lumen_render::measure_text_numeric(text, size, mono, weight)
    }

    fn width_family(&self, text: &str, size: f32, mono: bool, weight: u16, family: &str) -> f32 {
        lumen_render::measure_text_in_family(text, size, mono, weight >= 600, family)
    }
}

/// Install the OS clipboard and the renderer's text measure as the `lumen-input` services.
/// `run` calls it; call it yourself before driving app state without `run` (tests, tools).
pub fn install_host_services() {
    lumen_input::install_clipboard(Arc::new(SystemClipboard));
    install_renderer_measure();
}

/// Install only the renderer's text measure, so headless layout (scenes, tests) sizes text
/// exactly as the window does without touching the OS clipboard.
pub fn install_renderer_measure() {
    lumen_input::install_text_measure(Arc::new(RendererMeasure));
}
