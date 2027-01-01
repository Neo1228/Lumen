//! What the viewers of drawn documents share: the words for a failure and the picture cache.

use super::*;
use crate::state::{DOCUMENT_MEMORY_MIB, DOCUMENT_SECONDS, DocumentBitmap, DocumentError};
use crate::view::theme::SPACE_MD;

/// Pictures kept, so a repaint does not copy the pixels again.
const KEPT: usize = 128;
const KEPT_BYTES: usize = 128 * 1024 * 1024;

pub(in crate::view) fn document_error_text(error: DocumentError) -> String {
    match error {
        DocumentError::Broken => tr("viewer.document.broken"),
        DocumentError::Password => tr("viewer.document.password"),
        DocumentError::TooLarge => tr("viewer.document.too_large"),
        DocumentError::TooDeep => tr("viewer.document.too_deep"),
        DocumentError::Crashed => tr("viewer.document.crashed"),
        DocumentError::Unavailable => tr("viewer.document.unavailable"),
        DocumentError::Cancelled => tr("viewer.document.drawing"),
        DocumentError::Timeout => tr_args(
            "viewer.document.timeout",
            &[("seconds", Arg::Usize(DOCUMENT_SECONDS as usize))],
        ),
        DocumentError::Memory => tr_args(
            "viewer.document.memory",
            &[("mib", Arg::Usize(DOCUMENT_MEMORY_MIB as usize))],
        ),
    }
}

/// Instead of a document that Lumen closed on: one line that says so, and the way to open it.
pub(super) fn held_document(state: &State, width: f32, body_h: f32) -> El {
    let label = tr("viewer.document.held_open");
    let button_w = text_width_px(&label, FS_SMALL, true) + 24.0;
    let lines = wrap_to_width(
        &tr("viewer.document.held"),
        FS_SMALL,
        (width - 48.0).clamp(80.0, 520.0),
        false,
    );
    let mut text = col().align(Align::Center).fit_content();
    for line in lines {
        text = text.child(El::text(line, FS_SMALL, muted()).fit_content());
    }
    col()
        .key("viewer.document.held")
        .size(Size::Grow(1.0), Size::Fixed(body_h))
        .center()
        .gap(SPACE_MD)
        .child(text)
        .child(
            small_button(state, &label, "viewer.document.held_open", button_w)
                .on_press(|s: &mut State| s.open_held_document()),
        )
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
