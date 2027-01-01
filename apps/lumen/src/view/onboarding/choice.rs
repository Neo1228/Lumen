//! The words under a choice of the last step.

use super::*;

/// The sentence of a choice, in as many lines as it needs, and their height beyond the first.
pub(super) fn choice_words(text: &str, width: f32) -> (El, f32) {
    // Padding, the gap and the mark of the choice leave this much.
    let lines = wrap_to_width(
        text,
        FS_CAPTION,
        width - 2.0 * SPACE_LG - SPACE_MD - 12.0,
        false,
    );
    let height = 16.0 * lines.len().max(1) as f32;
    let words = col().size(Size::Grow(1.0), Size::Fixed(height)).children(
        lines
            .iter()
            .map(|line| fixed_label(line, FS_CAPTION, muted(), 16.0)),
    );
    (words, height - 16.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The three sentences are read whole in every language: the step keeps its height.
    #[test]
    fn the_sentences_of_the_permissions_fit_the_step() {
        for language in lumen_i18n::Language::ALL {
            let used: f32 = [Permission::Ask, Permission::Plan, Permission::Edit]
                .iter()
                .map(|value| {
                    let text = lumen_i18n::text(language, value.desc_id());
                    44.0 + choice_words(&text, 532.0).1
                })
                .sum();
            let used = used + 2.0 * SPACE_SM;
            assert!(used <= BODY_STEP_H, "{}: {used}", language.code());
        }
    }
}
