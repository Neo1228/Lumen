//! A group body that is only a segmented control: the reference's Terminal shell group puts the
//! options alone in the card (`space-y-3 py-3`), left aligned, with the group heading and
//! description above carrying the title.

use crate::view::prelude::*;
use crate::view::settings::i18n::tr;
use crate::view::settings::rows::SettingsCols;
use crate::view::widgets::{
    blank, segment_group, segment_group_height, segment_group_natural_width,
};

/// `py-3` above and below the control.
const PAD_Y_PX: f32 = 12.0;

/// One card row holding only the segmented `options`, headed for screen readers by `label`.
/// The control takes its natural width and wraps onto more lines only when the card is narrower.
pub(in crate::view) fn bare_segment_row<T: Copy + 'static>(
    state: &State,
    cols: SettingsCols,
    label: &str,
    options: &[(&str, &str, bool, T)],
    key_prefix: &str,
    action: fn(&mut State, T),
) -> El {
    let label = tr(label);
    let labels: Vec<String> = options.iter().map(|&(text, ..)| tr(text)).collect();
    let options: Vec<(&str, &str, bool, T)> = options
        .iter()
        .zip(&labels)
        .map(|(&(_, key, selected, value), text)| (text.as_str(), key, selected, value))
        .collect();
    let width = segment_group_natural_width(&options, false).min((cols.content_w - 8.0).max(120.0));
    let height = segment_group_height(&options, width, false);
    let group = segment_group(state, &label, &options, width, key_prefix, false, action);
    // The card's `-mt-px` hides the first pixel of the row, so its content starts 11 px down.
    col()
        .size(Size::Grow(1.0), Size::Fixed(height + 2.0 * PAD_Y_PX))
        .child(blank(PAD_Y_PX))
        .child(group)
}
