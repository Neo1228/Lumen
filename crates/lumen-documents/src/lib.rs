//! SVG files, PDF pages and Mermaid diagrams drawn in process.
//!
//! Every document is untrusted: it comes from a repository, a download or a model. Each decode runs
//! on a thread of its own with a large stack, under a time limit, with limits on the input and on
//! the pixels, and a panic in a library ends that thread only. A failure is an [`Error`] for the
//! viewer to put into words; nothing here is a crash. Nothing is read from disk or the network.

#![warn(unreachable_pub, unused_qualifications, rust_2018_idioms)]

mod budget;
mod fonts;
mod guard;
mod mermaid;
mod pdf;
mod svg;

pub use fonts::set_font_source;
pub use mermaid::{Diagram, Palette, render_mermaid};
pub use pdf::{MAX_PDF_BYTES, PdfDocument, PdfPage, load_pdf};
pub use svg::{SvgDocument, load_svg};

/// Shared bytes of a file or a font.
type Data = std::sync::Arc<dyn AsRef<[u8]> + Send + Sync>;

/// Why a document was not drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// The file is damaged or uses something the library cannot draw.
    Broken,
    /// The input, a page or a picture inside it is over a size limit.
    TooLarge,
    /// The document opens only with a password.
    Password,
    /// The decode did not finish in time.
    Timeout,
    /// Earlier decodes that ran out of time are still running.
    Busy,
}

/// Straight (not premultiplied) RGBA pixels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bitmap {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Longest side of a bitmap, in pixels.
pub const MAX_SIDE: u32 = 4096;
