//! SVG files and PDF pages, drawn in a process of their own.
//!
//! Every document is untrusted: it comes from a repository, a download or a model. A small file
//! can make the libraries ask for any amount of memory, recurse until the stack ends or never
//! finish, and no check made beforehand can match what a parser will do. So each decode runs in
//! a helper process ([`lumen_common::isolate`]) that the system limits and that is gone when it
//! answers, fails or reaches its deadline. Nothing it does can end the app. A failure is an
//! [`Error`] for the viewer to put into words.
//!
//! The helper opens no file: it gets the document over a pipe and asks for the fonts it needs
//! over the same pipe.
#![warn(unreachable_pub, unused_qualifications, rust_2018_idioms)]

mod budget;
mod chain;
mod fonts;
mod helper;
mod pdf;
mod svg;
mod tiles;
mod wire;
mod work;

pub use fonts::set_font_source;
pub use helper::{Cancel, MEMORY_LIMIT_MIB, TIME_LIMIT_SECONDS, helper_main};
#[cfg(any(test, feature = "test-support"))]
pub use helper::{helper_id, use_helper_for_tests};
pub use pdf::{MAX_PDF_BYTES, PdfDocument, PdfPage, load_pdf};
pub use svg::{SvgDocument, load_svg};
#[cfg(any(test, feature = "test-support"))]
pub use work::{Fault, fail_for_tests};

/// Shared bytes of a file or a font.
type Data = std::sync::Arc<dyn AsRef<[u8]> + Send + Sync>;

/// Why a document was not drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// The file is damaged or uses something the library cannot draw.
    Broken,
    /// The document opens only with a password.
    Password,
    /// The input, a page or a picture inside it is over a size limit.
    TooLarge,
    /// The decode was ended after [`TIME_LIMIT_SECONDS`].
    Timeout,
    /// The decode needed more than [`MEMORY_LIMIT_MIB`].
    Memory,
    /// The document is nested too deeply.
    TooDeep,
    /// The helper process failed in a way that names no limit.
    Crashed,
    /// The helper process could not be started. Another try can work.
    Unavailable,
    /// The caller gave up ([`Cancel`]).
    Cancelled,
}

impl Error {
    /// Whether this says nothing about the document, so that it is worth asking again.
    #[must_use]
    pub fn is_passing(self) -> bool {
        matches!(self, Self::Unavailable | Self::Cancelled)
    }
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
