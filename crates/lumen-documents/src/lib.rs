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
//!
//! On Windows the helper is not kept from files and the network, and its memory is watched, not
//! limited by the system: there is no safe wrapper for either.
#![warn(unreachable_pub, unused_qualifications, rust_2018_idioms)]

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
pub use helper::{font_questions, helper_id, use_helper_for_tests};
pub use pdf::{MAX_PDF_BYTES, PageSize, PdfDocument, PdfPage, load_pdf};
pub use svg::{MAX_SVG_BYTES, SvgDocument, load_svg};
#[cfg(any(test, feature = "test-support"))]
pub use work::{Fault, fail_for_tests};

/// The bytes of a file, never copied: one can be a quarter of what a helper may use.
struct Document(Vec<u8>);

impl AsRef<[u8]> for Document {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

/// Shared bytes of a file or a font.
type Data = std::sync::Arc<dyn AsRef<[u8]> + Send + Sync>;

/// Why a document was not drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// The file is damaged or uses something the library cannot draw.
    Broken,
    /// The document opens only with a password.
    Password,
    /// The file, or the size asked for or declared, is more than any helper could hold.
    TooLarge,
    /// The decode was ended after [`TIME_LIMIT_SECONDS`].
    Timeout,
    /// The page or drawing needed more than [`MEMORY_LIMIT_MIB`].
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

/// RGBA pixels, premultiplied: what the graphics card takes, so the app copies none of them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bitmap {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl AsRef<[u8]> for Bitmap {
    fn as_ref(&self) -> &[u8] {
        &self.rgba
    }
}

/// Longest side of a bitmap, in pixels.
pub const MAX_SIDE: u32 = 4096;
