//! Mermaid diagrams through `merman`, drawn by the SVG code.
//!
//! The limits: the source, the model and layout work (`merman`'s interactive resource profile),
//! the SVG it gives, the pixels of the picture and the time.

use std::sync::Arc;
use std::time::Duration;

use merman::svg::{RenderResourcePolicy, TextMeasurementPolicy};
use merman::{
    MermaidEngine, OperationControl, RenderError, RenderOutput, RenderRequest, Renderer,
    SourcePresentationConfig, SvgEnvironment,
};

use crate::fonts::{SANS, line_width};
use crate::guard::guarded;
use crate::{Bitmap, Error, MAX_SIDE, svg};

/// Longest diagram source.
const MAX_SOURCE: usize = 64 * 1024;
/// Pixels of one drawn diagram; a larger one is drawn smaller.
const MAX_PIXELS: f32 = 16_000_000.0;
/// Device pixels a diagram is drawn with for each of its own.
const DENSITY: f32 = 2.0;
/// `merman` stops itself after the first limit; the thread is given up after the second.
const LAYOUT_LIMIT: Duration = Duration::from_secs(5);
const TIME_LIMIT: Duration = Duration::from_secs(10);

/// The colours a diagram is drawn with, from the interface theme.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Palette {
    pub dark: bool,
    /// What the diagram is drawn on.
    pub background: [u8; 3],
    /// Fill of a node and of a secondary one.
    pub node: [u8; 3],
    pub alternate: [u8; 3],
    pub border: [u8; 3],
    pub text: [u8; 3],
    pub line: [u8; 3],
}

/// A drawn diagram on a transparent ground.
#[derive(Clone, Debug, PartialEq)]
pub struct Diagram {
    pub bitmap: Arc<Bitmap>,
    /// The diagram's own size; the bitmap is finer.
    pub width: f32,
    pub height: f32,
}

/// Draw `source`. A diagram `merman` cannot read or draw is [`Error::Broken`].
pub fn render_mermaid(source: &str, palette: Palette) -> Result<Diagram, Error> {
    if source.len() > MAX_SOURCE {
        return Err(Error::TooLarge);
    }
    let source = source.to_owned();
    guarded(TIME_LIMIT, move || draw(&source, palette))
}

fn draw(source: &str, palette: Palette) -> Result<Diagram, Error> {
    let text = to_svg(source, palette)?;
    let document = svg::parse(text.as_bytes(), None)?;
    let (width, height) = document.size();
    let (width, height) = (width.max(1) as f32, height.max(1) as f32);
    let scale = DENSITY
        .min(MAX_SIDE as f32 / width.max(height))
        .min((MAX_PIXELS / (width * height)).sqrt());
    let pixels = |side: f32| (side * scale).floor().max(1.0) as u32;
    let bitmap = document.draw(pixels(width), pixels(height))?;
    Ok(Diagram {
        bitmap: Arc::new(bitmap),
        width,
        height,
    })
}

fn to_svg(source: &str, palette: Palette) -> Result<String, Error> {
    let site = SourcePresentationConfig::from_value(theme(palette));
    let renderer =
        Renderer::new().with_presentation_engine(MermaidEngine::new().with_site_config(site));
    let environment = SvgEnvironment::deterministic()
        .with_resource_policy(RenderResourcePolicy::interactive())
        .with_text_measurement_policy(TextMeasurementPolicy::line_width_fn(|text, style| {
            line_width(text, style.font_size)
        }));
    // The default request picks the compact producer, which writes SVG text, not HTML labels.
    let mut request = renderer.default_svg_request();
    request.environment = environment;
    let control = OperationControl::new().with_deadline(LAYOUT_LIMIT);
    let output = renderer
        .render(RenderRequest::svg(source, control, request))
        .map_err(|err| match err {
            RenderError::ResourceLimitExceeded(_) => Error::TooLarge,
            RenderError::Cancelled(_) => Error::Timeout,
            _ => Error::Broken,
        })?;
    match output {
        RenderOutput::Svg(Some(svg)) => Ok(svg.into_parts().0),
        _ => Err(Error::Broken),
    }
}

/// Mermaid's `base` theme in the interface's colours and face.
fn theme(palette: Palette) -> serde_json::Value {
    let hex = |[r, g, b]: [u8; 3]| format!("#{r:02x}{g:02x}{b:02x}");
    let (background, node, alternate) = (
        hex(palette.background),
        hex(palette.node),
        hex(palette.alternate),
    );
    let (border, text, line) = (hex(palette.border), hex(palette.text), hex(palette.line));
    serde_json::json!({
        "theme": "base",
        "fontFamily": SANS,
        "themeVariables": {
            "darkMode": palette.dark,
            "fontFamily": SANS,
            "background": background,
            "mainBkg": node,
            "primaryColor": node,
            "primaryTextColor": text,
            "primaryBorderColor": border,
            "secondaryColor": alternate,
            "secondaryTextColor": text,
            "secondaryBorderColor": border,
            "tertiaryColor": alternate,
            "tertiaryTextColor": text,
            "tertiaryBorderColor": border,
            "nodeBorder": border,
            "textColor": text,
            "titleColor": text,
            "lineColor": line,
            "edgeLabelBackground": background,
            "clusterBkg": alternate,
            "clusterBorder": border,
            "noteBkgColor": alternate,
            "noteTextColor": text,
            "noteBorderColor": border,
            "actorBkg": node,
            "actorBorder": border,
            "actorTextColor": text,
            "actorLineColor": line,
            "signalColor": line,
            "signalTextColor": text,
            "labelBoxBkgColor": node,
            "labelTextColor": text,
            "loopTextColor": text,
        }
    })
}

#[cfg(test)]
#[path = "mermaid_tests.rs"]
mod tests;
