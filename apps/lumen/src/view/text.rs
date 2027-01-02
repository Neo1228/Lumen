//! Pure text helpers of the view: width, wrapping, truncation, tab and table width distribution, human-readable formats.

use crate::view::theme::{FS_SMALL, TAB_MAX_W_PX, TAB_MIN_W_PX};
use unicode_segmentation::UnicodeSegmentation;

/// Painted width of a tab title at the weight the pill uses (Medium when active, Regular when not).
pub(super) fn tab_title_width(title: &str, active: bool) -> f32 {
    let weight = if active {
        lumen_framework::FontWeight::Medium
    } else {
        lumen_framework::FontWeight::Regular
    };
    text_width_px_weight(title, FS_SMALL, weight)
}

pub(super) fn tab_desired_width(title: &str, active: bool) -> f32 {
    // Tab pill: 8px padding each side, 12px icon + 4px gap, label + 4px gap, 24px close slot.
    (60.0 + tab_title_width(title, active)).clamp(TAB_MIN_W_PX, TAB_MAX_W_PX)
}

/// Share the strip between the tabs from a zero basis: short tabs keep their content width while
/// longer tabs share the remaining width and shrink toward 88.
pub(super) fn distribute_tab_widths(desired: &[f32], available: f32) -> Vec<f32> {
    let n = desired.len();
    if n == 0 {
        return Vec::new();
    }
    let mut widths = vec![0.0_f32; n];
    let mut remaining: Vec<usize> = (0..n).collect();
    let mut rem_avail = available.max(0.0);
    loop {
        if remaining.is_empty() {
            break;
        }
        let share = rem_avail / remaining.len() as f32;
        let mut fixed_any = false;
        let mut next = Vec::new();
        for &index in &remaining {
            let want = desired[index].clamp(TAB_MIN_W_PX, TAB_MAX_W_PX);
            if want <= share + 0.01 {
                widths[index] = want;
                rem_avail -= want;
                fixed_any = true;
            } else {
                next.push(index);
            }
        }
        if !fixed_any {
            let share = (rem_avail / remaining.len() as f32).clamp(44.0, TAB_MAX_W_PX);
            for &index in &remaining {
                widths[index] = share;
            }
            break;
        }
        remaining = next;
    }
    widths
}

pub(super) fn distribute_table_widths(desired: &[f32], available: f32) -> Vec<f32> {
    let n = desired.len();
    if n == 0 {
        return Vec::new();
    }
    let avail = available.max(0.0);
    let min_total = 24.0 * n as f32;
    if avail <= min_total {
        return vec![avail / n as f32; n];
    }
    let total: f32 = desired.iter().sum::<f32>().max(1.0);
    let min_w = 48.0_f32.min(avail / n as f32);
    let mut widths = vec![0.0_f32; n];
    let mut remaining: Vec<usize> = (0..n).collect();
    let mut rem = avail;
    loop {
        if remaining.is_empty() {
            break;
        }
        let share = rem / remaining.len() as f32;
        let mut fixed_any = false;
        let mut next = Vec::new();
        for &index in &remaining {
            let want = (desired[index] / total * avail).max(min_w);
            if want <= share + 0.01 {
                widths[index] = want;
                rem -= want;
                fixed_any = true;
            } else {
                next.push(index);
            }
        }
        if !fixed_any {
            let share = rem / remaining.len() as f32;
            for &index in &remaining {
                widths[index] = share;
            }
            break;
        }
        remaining = next;
    }
    let sum: f32 = widths.iter().sum();
    if sum > 0.0 && (sum - avail).abs() > 0.01 {
        for width in &mut widths {
            *width = *width * avail / sum;
        }
    }
    widths
}

/// Key slug of a heading: lowercase, spaces turned into `-` (`"Editor font size"` -> `"editor-font-size"`).
pub(super) fn slug(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        if ch == ' ' {
            out.push('-');
        } else {
            out.extend(ch.to_lowercase());
        }
    }
    out
}

pub(super) fn fit_text_exact(text: &str, size: f32, max_width: f32, bold: bool) -> String {
    if text_width(text, size, bold) <= max_width.max(0.0) {
        text.to_owned()
    } else {
        fit_text(text, size, max_width, bold)
    }
}

pub(super) fn humanize_tool(name: &str) -> String {
    let id = format!("tool.name.{name}");
    let known = crate::view::i18n::tr(&id);
    if known != id {
        return known;
    }
    let mut out = String::new();
    for (index, part) in name
        .split(['_', '-'])
        .filter(|part| !part.is_empty())
        .enumerate()
    {
        if index > 0 {
            out.push(' ');
        }
        let mut chars = part.chars();
        if let Some(first) = chars.next() {
            if index == 0 {
                out.extend(first.to_uppercase());
            } else {
                out.push(first);
            }
            out.push_str(chars.as_str());
        }
    }
    if out.is_empty() { name.to_owned() } else { out }
}

/// Compact `now / 5m / 3h / 2d` age.
pub(super) fn short_time_ago(ts: u64, now: u64) -> String {
    let secs = now.saturating_sub(ts);
    if secs < 60 {
        return lumen_i18n::tr_source("now");
    }
    let minutes = secs / 60;
    if minutes < 60 {
        return unit("visual_fix.unit.minutes", minutes);
    }
    let hours = minutes / 60;
    if hours < 24 {
        return unit("visual_fix.unit.hours", hours);
    }
    unit("visual_fix.unit.days", hours / 24)
}

/// `5m`, `5분`: a count with its compact time unit in the interface language.
fn unit(id: &str, n: u64) -> String {
    crate::view::i18n::tr_args(id, &[("n", lumen_i18n::Arg::Usize(n as usize))])
}

pub(super) fn file_lang(path: &str) -> &str {
    if path.starts_with("git diff") {
        return "diff";
    }
    let name = path.rsplit('/').next().unwrap_or(path);
    if name.eq_ignore_ascii_case("dockerfile")
        || name.to_ascii_lowercase().starts_with("dockerfile.")
    {
        return "dockerfile";
    }
    if name.eq_ignore_ascii_case("makefile") {
        return "makefile";
    }
    path.rsplit_once('.').map(|(_, ext)| ext).unwrap_or("text")
}

pub(super) fn format_bytes(size: u64) -> String {
    if size >= 1_048_576 {
        format!("{:.1} MB", size as f64 / 1_048_576.0)
    } else if size >= 1024 {
        format!("{:.1} KB", size as f64 / 1024.0)
    } else {
        format!("{size} B")
    }
}

// One implementation for chat code blocks, approvals, the viewer and the editor's click mapping.
pub(super) use lumen_core::textfield::code::wrap_code_line;
pub(super) use lumen_core::textfield::code::wrap_code_line_count;

/// Every emphasised run is painted semibold (weight 600), so "bold" measures at 600.
pub(super) fn text_width(text: &str, size: f32, bold: bool) -> f32 {
    let weight = if bold {
        lumen_framework::FontWeight::SemiBold
    } else {
        lumen_framework::FontWeight::Regular
    };
    lumen_framework::render::measure_text_weight(text, size, false, weight)
}

/// The mark of a small badge or avatar: the first letter or digit of `name`, in upper case. One
/// letter, so it keeps air on every side.
pub(in crate::view) fn monogram(name: &str) -> String {
    name.chars()
        .find(|c| c.is_alphanumeric())
        .map_or_else(|| "#".to_owned(), |c| c.to_uppercase().take(1).collect())
}

/// Whole-pixel width of `text` set at an exact `weight` (the face the run is painted with).
pub(super) fn text_width_px_weight(
    text: &str,
    size: f32,
    weight: lumen_framework::FontWeight,
) -> f32 {
    lumen_framework::render::measure_text_weight(text, size, false, weight).ceil()
}

/// Measured width rounded up to a whole pixel: boxes sized from it stay on the pixel grid.
pub(super) fn text_width_px(text: &str, size: f32, bold: bool) -> f32 {
    text_width(text, size, bold).ceil()
}

pub(super) fn mono_width(text: &str, size: f32) -> f32 {
    lumen_framework::render::measure_text(text, size, true, false)
}

/// Monospace advance in a named terminal family (`None` keeps the built-in mono face).
pub(super) fn mono_width_family(text: &str, size: f32, family: Option<&str>) -> f32 {
    match family {
        Some(family) => {
            lumen_framework::render::measure_text_in_family(text, size, true, false, family)
        }
        None => mono_width(text, size),
    }
}

/// Kana and Han, which are written without spaces and may break between any two characters.
/// Hangul has spaces and breaks at them.
fn ideographic(c: char) -> bool {
    matches!(c, '\u{3000}'..='\u{30ff}' | '\u{3400}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{ff00}'..='\u{ff60}')
}

/// Closing punctuation, the long-vowel mark and small kana, which never start a line.
#[rustfmt::skip]
fn not_first(c: char) -> bool {
    matches!(c, '、' | '。' | '，' | '．' | '・' | '：' | '；' | '！' | '？' | '」' | '』' | '）' | '】'
        | '》' | '〉' | '〕' | 'ー' | 'ぁ' | 'ぃ' | 'ぅ' | 'ぇ' | 'ぉ' | 'っ' | 'ゃ' | 'ゅ' | 'ょ'
        | 'ァ' | 'ィ' | 'ゥ' | 'ェ' | 'ォ' | 'ッ' | 'ャ' | 'ュ' | 'ョ' | '々')
}

/// Break `text`, which is too wide and fitted up to `from`, between ideographic characters, so that
/// every line is filled: pushes the full lines and returns the rest. A Latin word stays whole when
/// it fits a line, and no line starts with closing punctuation.
fn fill_ideographic(
    text: String,
    from: usize,
    limit: f32,
    (size, bold): (f32, bool),
    lines: &mut Vec<String>,
) -> String {
    let (mut start, mut last_break) = (0, (from > 0).then_some(from));
    let mut before: Option<char> = None;
    for (at, c) in text.char_indices() {
        let may_break =
            before.is_some_and(|b| (ideographic(b) || ideographic(c) || b == ' ') && !not_first(c));
        if at > from && may_break {
            last_break = Some(at);
        }
        let end = at + c.len_utf8();
        if end > from && text_width(text[start..end].trim(), size, bold) > limit {
            // Without a place to break, the word itself is cut.
            let cut = last_break.take().filter(|cut| *cut > start).unwrap_or(at);
            if cut > start {
                lines.push(text[start..cut].trim().to_owned());
                start = cut;
            }
        }
        before = Some(c);
    }
    text[start..].trim().to_owned()
}

/// [`wrap_to_width`] for help and dialog text: no line is longer than reading allows, however wide
/// the page is.
pub(super) fn wrap_help(text: &str, size: f32, width: f32) -> Vec<String> {
    wrap_settled(
        text,
        size,
        width.min(crate::view::theme::help_measure(size)),
    )
}

/// Regular-weight text in lines of at most `measure`, without a single word on the last line when
/// a slightly narrower column avoids it.
pub(super) fn wrap_settled(text: &str, size: f32, measure: f32) -> Vec<String> {
    let lines = wrap_to_width(text, size, measure, false);
    // A last line of one word reads as a mistake: a slightly narrower column carries a second word
    // down to it, as long as the text needs no further line.
    let lonely = |lines: &[String]| {
        lines.len() > 1
            && lines.last().is_some_and(|last| {
                last.split_whitespace().count() == 1
                    && (!last.contains(ideographic) || last.chars().count() <= 4)
            })
    };
    if !lonely(&lines) {
        return lines;
    }
    [0.95, 0.9, 0.85, 0.8]
        .into_iter()
        .map(|share| wrap_to_width(text, size, measure * share, false))
        .find(|narrower| narrower.len() == lines.len() && !lonely(narrower))
        .unwrap_or(lines)
}

pub(super) fn wrap_to_width(text: &str, size: f32, width: f32, bold: bool) -> Vec<String> {
    let limit = width.max(size * 2.0);
    let mut lines = Vec::new();
    for logical in text.lines() {
        if logical.trim().is_empty() {
            lines.push(String::new());
            continue;
        }
        let mut current = String::new();
        for word in logical.split_whitespace() {
            // Grow `current` in place and roll back when the candidate does not fit: no per-word
            // `format!` + clone (`mem-avoid-format`).
            let mark = current.len();
            if !current.is_empty() {
                current.push(' ');
            }
            current.push_str(word);
            if text_width(&current, size, bold) <= limit {
                continue;
            }
            if word.contains(ideographic) {
                current = fill_ideographic(current, mark, limit, (size, bold), &mut lines);
                continue;
            }
            current.truncate(mark);
            if !current.is_empty() {
                lines.push(std::mem::take(&mut current));
            }
            if text_width(word, size, bold) <= limit {
                current.push_str(word);
                continue;
            }
            let mut chunk = String::new();
            for ch in word.chars() {
                chunk.push(ch);
                if chunk.len() > ch.len_utf8() && text_width(&chunk, size, bold) > limit {
                    chunk.pop();
                    lines.push(std::mem::take(&mut chunk));
                    chunk.push(ch);
                }
            }
            current = chunk;
        }
        if !current.is_empty() || logical.trim().is_empty() {
            lines.push(current);
        }
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

pub(super) fn fit_text(text: &str, size: f32, max_width: f32, bold: bool) -> String {
    let max_width = max_width * 0.97;
    if max_width <= 1.0 {
        return String::new();
    }
    if text_width(text, size, bold) <= max_width {
        return text.to_owned();
    }
    let ellipsis = "…";
    let ellipsis_w = text_width(ellipsis, size, bold);
    if ellipsis_w > max_width {
        return String::new();
    }
    let mut out = String::new();
    let mut ends: Vec<usize> = Vec::new();
    let mut width = 0.0_f32;
    for cluster in text.graphemes(true) {
        let w = text_width(cluster, size, bold);
        if width + w + ellipsis_w > max_width {
            break;
        }
        out.push_str(cluster);
        ends.push(out.len());
        width += w;
    }
    out.push('…');
    // Clusters measured one by one drift from the shaped whole (kerning, spaces): give back
    // clusters until the string as shaped fits.
    while !ends.is_empty() && text_width(&out, size, bold) > max_width {
        ends.pop();
        out.truncate(ends.last().copied().unwrap_or(0));
        out.push('…');
    }
    out
}

/// `fit_text` for a string the caller already owns: avoids copying when it fits.
/// [`fit_text`] measured and painted at an exact weight, with no extra percentage margin: a
/// label that fits `max_width` is returned whole and a cut label fills the box up to the ellipsis.
pub(super) fn fit_text_weight(
    text: &str,
    size: f32,
    max_width: f32,
    weight: lumen_framework::FontWeight,
) -> String {
    let measure =
        |run: &str| lumen_framework::render::measure_text_weight(run, size, false, weight);
    if max_width <= 1.0 {
        return String::new();
    }
    if measure(text) <= max_width {
        return text.to_owned();
    }
    let ellipsis = "…";
    let ellipsis_w = measure(ellipsis);
    if ellipsis_w > max_width {
        return String::new();
    }
    let mut out = String::new();
    let mut ends: Vec<usize> = Vec::new();
    let mut width = 0.0_f32;
    for cluster in text.graphemes(true) {
        let w = measure(cluster);
        if width + w + ellipsis_w > max_width {
            break;
        }
        out.push_str(cluster);
        ends.push(out.len());
        width += w;
    }
    out.push('…');
    while !ends.is_empty() && measure(&out) > max_width {
        ends.pop();
        out.truncate(ends.last().copied().unwrap_or(0));
        out.push('…');
    }
    out
}

pub(super) fn fit_text_owned(text: String, size: f32, max_width: f32, bold: bool) -> String {
    let cap = max_width * 0.97;
    if cap <= 1.0 {
        return String::new();
    }
    if text_width(&text, size, bold) <= cap {
        return text;
    }
    fit_text(&text, size, max_width, bold)
}

/// Truncate `text` to `max_width` px of monospace at `size`, keeping the head and adding `…`.
pub(super) fn fit_mono_head(text: &str, size: f32, max_width: f32) -> String {
    // Commands, paths and output lines: hidden characters are shown.
    let text = &*lumen_core::visible::reveal(text);
    let char_w = mono_width("0", size).max(1.0);
    let max_chars = (max_width / char_w).floor().max(1.0) as usize;
    if text.chars().count() <= max_chars {
        return text.to_owned();
    }
    let mut kept: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    kept.push('…');
    kept
}

/// Like [`fit_text`] but measured in monospace, keeping the head and adding `…`.
pub(super) fn fit_mono_text(text: &str, size: f32, max_width: f32) -> String {
    if max_width <= 1.0 {
        return String::new();
    }
    if mono_width(text, size) <= max_width {
        return text.to_owned();
    }
    let ellipsis = "…";
    let ellipsis_w = mono_width(ellipsis, size);
    if ellipsis_w > max_width {
        return String::new();
    }
    let mut out = String::new();
    let mut ends: Vec<usize> = Vec::new();
    let mut width = 0.0_f32;
    for cluster in text.graphemes(true) {
        let w = mono_width(cluster, size);
        if width + w + ellipsis_w > max_width {
            break;
        }
        out.push_str(cluster);
        ends.push(out.len());
        width += w;
    }
    out.push('…');
    while !ends.is_empty() && mono_width(&out, size) > max_width {
        ends.pop();
        out.truncate(ends.last().copied().unwrap_or(0));
        out.push('…');
    }
    out
}

pub(super) fn fit_mono_left(text: &str, size: f32, max_width: f32) -> String {
    let text = &*lumen_core::visible::reveal(text);
    if max_width <= 1.0 {
        return String::new();
    }
    if mono_width(text, size) <= max_width {
        return text.to_owned();
    }
    let ellipsis = "…";
    let mut width = mono_width(ellipsis, size);
    if width > max_width {
        return String::new();
    }
    let clusters: Vec<&str> = text.graphemes(true).collect();
    let mut start = clusters.len();
    while start > 0 {
        let w = mono_width(clusters[start - 1], size);
        if width + w > max_width {
            break;
        }
        width += w;
        start -= 1;
    }
    let mut out = String::from(ellipsis);
    out.extend(clusters[start..].iter().copied());
    out
}

pub(super) fn looks_like_file_path(text: &str) -> bool {
    if text.is_empty() || text.chars().any(char::is_whitespace) {
        return false;
    }
    let base = if let Some((prefix, suffix)) = text.rsplit_once("#L")
        && suffix
            .split('-')
            .next()
            .is_some_and(|n| n.chars().all(|c| c.is_ascii_digit()))
    {
        prefix
    } else {
        let mut base = text;
        let mut parts = text.rsplitn(3, ':');
        let last = parts.next().unwrap_or("");
        if !last.is_empty() && last.chars().all(|c| c.is_ascii_digit()) {
            base = text.rsplit_once(':').map(|(p, _)| p).unwrap_or(text);
            if let Some(rest) = parts.next()
                && !rest.is_empty()
                && rest.chars().all(|c| c.is_ascii_digit())
            {
                base = base.rsplit_once(':').map(|(p, _)| p).unwrap_or(base);
            }
        }
        base
    };
    let Some((_, ext)) = base.rsplit_once('.') else {
        return false;
    };
    matches!(
        ext,
        "ts" | "tsx"
            | "js"
            | "jsx"
            | "mjs"
            | "cjs"
            | "rs"
            | "py"
            | "md"
            | "toml"
            | "json"
            | "yaml"
            | "yml"
            | "sh"
            | "bash"
            | "zsh"
            | "css"
            | "html"
            | "svg"
            | "png"
            | "jpg"
            | "jpeg"
            | "lock"
            | "txt"
            | "go"
            | "java"
            | "c"
            | "cpp"
            | "h"
    )
}

pub(super) fn shorten(text: &str, max: usize) -> String {
    crate::textutil::ellipsize(text, max)
}

/// A run time as `45s`, `2m 5s`, `1h 3m 9s`.
pub(super) fn format_duration(seconds: u64) -> String {
    let secs = unit("visual_fix.unit.seconds", seconds % 60);
    if seconds < 60 {
        return secs;
    }
    let minutes = seconds / 60;
    if minutes < 60 {
        return format!("{} {secs}", unit("visual_fix.unit.minutes", minutes)); // i18n-ignore
    }
    format!(
        "{} {} {secs}", // i18n-ignore
        unit("visual_fix.unit.hours", minutes / 60),
        unit("visual_fix.unit.minutes", minutes % 60)
    )
}

/// A token count in K, M or B. A count that would round up to "1000.0" of one unit is
/// written in the next.
pub(super) fn format_tokens(tokens: u64) -> String {
    /// Largest first: the count a unit starts at, its size, its decimal places and its suffix.
    const UNITS: [(u64, f64, usize, char); 3] = [
        (999_950_000, 1e9, 2, 'B'),
        (999_950, 1e6, 1, 'M'),
        (1_000, 1e3, 1, 'K'),
    ];
    match UNITS.iter().find(|(from, ..)| tokens >= *from) {
        Some(&(_, size, places, unit)) => {
            format!("{:.*}{}", places, tokens as f64 / size, unit)
        }
        None => tokens.to_string(),
    }
}

#[cfg(test)]
mod token_tests {
    use super::format_tokens;

    #[test]
    fn counts_step_through_k_m_and_b_without_a_thousand_of_any() {
        for (tokens, shown) in [
            (0, "0"),
            (999, "999"),
            (1_000, "1.0K"),
            (999_949, "999.9K"),
            (999_950, "1.0M"),
            (1_000_000, "1.0M"),
            (999_949_999, "999.9M"),
            (999_950_000, "1.00B"),
            (2_300_000_000, "2.30B"),
        ] {
            assert_eq!(format_tokens(tokens), shown, "{tokens}");
        }
    }
}

#[cfg(test)]
mod duration_tests {
    use super::{fit_text_weight, format_duration};
    use crate::view::theme::FS_EMPHASIS;

    #[test]
    fn durations_follow_native_chat_duration() {
        assert_eq!(format_duration(1), "1s");
        assert_eq!(format_duration(59), "59s");
        assert_eq!(format_duration(60), "1m 0s");
        assert_eq!(format_duration(125), "2m 5s");
        assert_eq!(format_duration(3789), "1h 3m 9s");
    }

    #[test]
    fn weighted_fit_keeps_a_label_that_just_fits_and_cuts_one_that_does_not() {
        let weight = lumen_framework::FontWeight::Medium;
        let label = "Refresh catalogs";
        let width = lumen_framework::render::measure_text_weight(label, 14.0, false, weight).ceil();
        assert_eq!(fit_text_weight(label, FS_EMPHASIS, width, weight), label);
        let cut = fit_text_weight(label, FS_EMPHASIS, width - 1.0, weight);
        assert!(cut.ends_with('…'), "{cut}");
        assert!(
            lumen_framework::render::measure_text_weight(&cut, 14.0, false, weight) <= width - 1.0,
            "{cut}"
        );
    }
}

#[cfg(test)]
mod wrap_tests {
    use super::*;

    /// A Japanese sentence has few spaces: its lines are filled, Latin words stay whole and no
    /// line starts with a comma or a full stop.
    #[test]
    fn japanese_text_fills_its_lines() {
        let text = "新しい zsh、bash、fish、PowerShell ターミナルでプロンプトとコマンドをマークします。シェルの設定ファイルは変更しません。";
        for width in [120.0, 200.0, 300.0, 448.0] {
            let lines = wrap_to_width(text, 12.0, width, false);
            let joined: String = lines.concat().split_whitespace().collect();
            let whole: String = text.split_whitespace().collect();
            assert_eq!(joined, whole);
            assert!(
                lines.iter().any(|line| line.contains("PowerShell")),
                "{lines:?}"
            );
            for line in &lines {
                assert!(text_width(line, 12.0, false) <= width, "{width}: {line}");
                assert!(!line.starts_with(['、', '。']), "{width}: {line}");
            }
            // Full up to one Latin word.
            for line in &lines[..lines.len() - 1] {
                assert!(
                    text_width(line, 12.0, false) > width - 75.0,
                    "{width}: {line}"
                );
            }
        }
    }

    #[test]
    fn korean_text_breaks_at_its_spaces() {
        let text = "문제를 키우는 작은 결함이 두 가지 더 있습니다.";
        let lines = wrap_to_width(text, 12.0, 110.0, false);
        assert_eq!(lines.join(" "), text);
    }
}
