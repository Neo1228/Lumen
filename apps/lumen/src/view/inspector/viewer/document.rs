//! What the viewers of drawn documents share: the words for a failure and the picture cache.

use super::*;
use crate::state::{DOCUMENT_MEMORY_MIB, DOCUMENT_SECONDS, DocumentBitmap, DocumentError};
use crate::view::theme::{CONTROL_COMPACT, FS_CAPTION, FS_SMALL, SPACE_MD, muted, reading_line};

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
    let line_h = reading_line(FS_SMALL, lines.len());
    for line in lines {
        text = text.child(El::text(line, FS_SMALL, muted()).size(Size::Auto, Size::Fixed(line_h)));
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

/// Height of [`failure_line`].
pub(in crate::view) const FAILURE_H: f32 = CONTROL_COMPACT;

/// Under a picture that is still good: why there is none of the size asked for.
pub(in crate::view) fn failure_line(text: &str, width: f32) -> El {
    row()
        .key("viewer.document.failure")
        .role("status")
        .size(Size::Grow(1.0), Size::Fixed(FAILURE_H))
        .align(Align::Center)
        .padding(Edges::xy(SPACE_MD, 0.0))
        .child(
            El::text(
                fit_text(text, FS_CAPTION, (width - 24.0).max(40.0), false),
                FS_CAPTION,
                muted(),
            )
            .fit_content(),
        )
}

type Known = (Arc<DocumentBitmap>, Arc<Image>);

thread_local! {
    static IMAGES: RefCell<Vec<Known>> = const { RefCell::new(Vec::new()) };
}

/// The picture of `bitmap`, made once: its name is a hash of all pixels. It shares them.
pub(in crate::view) fn document_image(bitmap: &Arc<DocumentBitmap>) -> Option<Arc<Image>> {
    IMAGES.with(|cell| {
        let mut known = cell.borrow_mut();
        if let Some((_, image)) = known.iter().find(|(of, _)| Arc::ptr_eq(of, bitmap)) {
            return Some(Arc::clone(image));
        }
        let pixels: Arc<DocumentBitmap> = Arc::clone(bitmap);
        let image = Image::shared(bitmap.width, bitmap.height, pixels)?;
        known.push((Arc::clone(bitmap), Arc::clone(&image)));
        Some(image)
    })
}

/// Let go of pictures that the state holds no more; what it holds has one limit. Called before
/// each view.
pub(in crate::view) fn forget_document_images() {
    // Here once by itself and once in the picture.
    IMAGES.with(|cell| {
        cell.borrow_mut()
            .retain(|(of, _)| Arc::strong_count(of) > 2)
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The view adds nothing to what the state holds, and lets go when the state does.
    #[test]
    fn a_picture_shares_its_pixels_and_goes_with_them() {
        let bitmap = Arc::new(DocumentBitmap {
            width: 2,
            height: 1,
            rgba: vec![9; 8],
        });
        let image = document_image(&bitmap).expect("picture");
        assert!(std::ptr::eq(image.rgba(), bitmap.rgba.as_slice()));
        assert!(Arc::ptr_eq(
            &image,
            &document_image(&bitmap).expect("known")
        ));
        drop(image);
        let held = Arc::downgrade(&bitmap);
        forget_document_images();
        assert!(held.upgrade().is_some(), "the state still has it");
        drop(bitmap);
        forget_document_images();
        assert!(held.upgrade().is_none());
    }
}
