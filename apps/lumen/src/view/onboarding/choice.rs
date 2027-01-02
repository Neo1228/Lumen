//! The words under a choice of the last step.

use super::*;
use crate::view::theme::{FS_SMALL, LINE_H_SMALL, SPACE_MD, reading_height, reading_line};

/// The sentence of a choice, in as many lines as it needs, and their height beyond the first.
pub(super) fn choice_words(text: &str, width: f32) -> (El, f32) {
    // Padding, the gap and the mark of the choice leave this much.
    let lines = wrap_to_width(
        text,
        FS_SMALL,
        width - 2.0 * SPACE_MD - SPACE_MD - 12.0,
        false,
    );
    let height = reading_height(FS_SMALL, lines.len());
    let words = col().size(Size::Grow(1.0), Size::Fixed(height)).children(
        lines
            .iter()
            .map(|line| fixed_label(line, FS_SMALL, muted(), reading_line(FS_SMALL, lines.len()))),
    );
    (words, height - LINE_H_SMALL)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The three sentences are read whole in every language: the step keeps its height.
    #[test]
    fn the_sentences_of_the_permissions_fit_the_step() {
        for language in lumen_i18n::Language::ALL {
            lumen_i18n::set_current(language);
            let used: f32 = [PermissionRow::ASK, PermissionRow::PLAN, PermissionRow::EDIT]
                .iter()
                .map(|row| 44.0 + choice_words(&row.sentence(), 532.0).1)
                .sum();
            let used = used + 2.0 * SPACE_SM;
            assert!(used <= BODY_STEP_H, "{}: {used}", language.code());
        }
    }
}
