//! What the viewers of drawn documents share: the words for a failure and the picture cache.

use super::*;
use crate::state::{DocumentBitmap, DocumentError};

/// Pictures kept, so a repaint does not copy the pixels again.
const KEPT: usize = 128;
const KEPT_BYTES: usize = 128 * 1024 * 1024;

pub(in crate::view) fn document_error_text(error: DocumentError) -> String {
    tr(match error {
        DocumentError::Broken => "viewer.document.broken",
        DocumentError::Password => "viewer.document.password",
        DocumentError::TooLarge => "viewer.document.too_large",
        DocumentError::Timeout => "viewer.document.timeout",
        DocumentError::Busy => "viewer.document.busy",
    })
}

type Kept = (Arc<DocumentBitmap>, Arc<Image>);

thread_local! {
    static IMAGES: RefCell<Vec<Kept>> = const { RefCell::new(Vec::new()) };
}

/// The picture of `bitmap`, made once.
pub(in crate::view) fn document_image(bitmap: &Arc<DocumentBitmap>) -> Option<Arc<Image>> {
    IMAGES.with(|cell| {
        let mut kept = cell.borrow_mut();
        if let Some((_, image)) = kept.iter().find(|(known, _)| Arc::ptr_eq(known, bitmap)) {
            return Some(Arc::clone(image));
        }
        let image = Image::new(bitmap.width, bitmap.height, bitmap.rgba.clone())?;
        kept.push((Arc::clone(bitmap), Arc::clone(&image)));
        let mut bytes: usize = kept.iter().map(|(known, _)| known.rgba.len()).sum();
        while kept.len() > KEPT || (bytes > KEPT_BYTES && kept.len() > 1) {
            bytes -= kept.remove(0).0.rgba.len();
        }
        Some(image)
    })
}
