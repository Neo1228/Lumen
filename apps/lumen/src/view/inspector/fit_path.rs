//! Middle-ellipsis fitting for file names and paths: the head and the tail (the extension, the
//! last folder) both stay readable, and the hover tooltip carries the full text.

use unicode_segmentation::UnicodeSegmentation;

use crate::view::text::text_width as raw_text_width;

/// Measured width rounded up to a whole pixel: boxes and buttons sized from it stay on the pixel
/// grid at 1x and 2x instead of drifting by a fraction per sibling.
pub(in crate::view) fn text_width(text: &str, size: f32, bold: bool) -> f32 {
    raw_text_width(text, size, bold).ceil()
}

/// `text` cut in the middle with `…` so that it measures at most `max_width` px; the tail keeps
/// the larger share because the end of a name or path says more than its start.
pub(in crate::view) fn fit_middle(text: &str, size: f32, max_width: f32, bold: bool) -> String {
    let cap = max_width * 0.97;
    // A file name can carry a direction override that makes `exe.txt` of `txt.exe`.
    let text = &*lumen_core::visible::reveal(text);
    if cap <= 1.0 {
        return String::new();
    }
    if raw_text_width(text, size, bold) <= cap {
        return text.to_owned();
    }
    let clusters: Vec<&str> = text.graphemes(true).collect();
    let ellipsis_w = raw_text_width("…", size, bold);
    if ellipsis_w > cap {
        return String::new();
    }
    // Largest kept count that fits: the search is over the number of clusters kept.
    let build = |kept: usize| -> String {
        let tail = (kept * 11).div_ceil(20).min(kept);
        let head = kept - tail;
        let mut out: String = clusters[..head].concat();
        out.push('…');
        out.push_str(&clusters[clusters.len() - tail..].concat());
        out
    };
    let (mut low, mut high) = (0, clusters.len().saturating_sub(1));
    while low < high {
        let mid = (low + high).div_ceil(2);
        if raw_text_width(&build(mid), size, bold) <= cap {
            low = mid;
        } else {
            high = mid - 1;
        }
    }
    build(low)
}

#[cfg(test)]
mod tests {
    use super::{fit_middle, raw_text_width};
    use crate::view::theme::FS_SMALL;

    #[test]
    fn short_text_is_untouched_and_long_text_keeps_both_ends() {
        assert_eq!(fit_middle("lib.rs", FS_SMALL, 200.0, false), "lib.rs");
        let long = "very_long_generated_file_name_for_the_provider_layer.rs";
        let cut = fit_middle(long, FS_SMALL, 120.0, false);
        assert!(cut.contains('…') && cut.starts_with("very") && cut.ends_with(".rs"));
        assert!(raw_text_width(&cut, 12.0, false) <= 120.0);
        assert_eq!(fit_middle(long, FS_SMALL, 0.5, false), "");
    }

    #[test]
    fn wide_korean_text_fits_too() {
        let text = "아주_긴_파일_이름이_들어가는_설정_문서_초안_최종본.md";
        let cut = fit_middle(text, FS_SMALL, 100.0, false);
        assert!(raw_text_width(&cut, 12.0, false) <= 100.0);
        assert!(cut.ends_with(".md"));
    }
}
