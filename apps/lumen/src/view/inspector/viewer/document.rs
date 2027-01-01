//! What the viewers of drawn documents share: the words for a failure and the picture cache.

use super::*;
use crate::state::{DocumentBitmap, DocumentError};

/// Pictures kept, so a repaint does not copy the pixels again.
const KEPT: usize = 16;

pub(in crate::view) fn document_error_text(error: DocumentError) -> String {
    tr(match error {
        DocumentError::Broken => "viewer.document.broken",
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
        if kept.len() > KEPT {
            kept.remove(0);
        }
        Some(image)
    })
}
