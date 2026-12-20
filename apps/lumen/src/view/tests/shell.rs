use super::*;

#[test]
fn strong_text_measures_at_the_painted_semibold_weight() {
    // native-chat-markdown.css:11 paints strong at 600; measuring at 700 left a gap.
    let measured = text_width("seconds", 13.0, true);
    let semibold = lumen_framework::render::measure_text_weight(
        "seconds",
        13.0,
        false,
        lumen_framework::FontWeight::SemiBold,
    );
    assert!(
        (measured - semibold).abs() < 0.01,
        "{measured} vs {semibold}"
    );
}

#[test]
fn tab_pill_widths_are_content_sized_and_clamped() {
    assert_eq!(tab_desired_width("", false), 88.0);
    let mid = tab_desired_width("Claude Chat", false);
    assert!((88.0..220.0).contains(&mid), "{mid}");
    assert_eq!(
        tab_desired_width("A very long session title that exceeds the tab cap", false),
        220.0
    );
    assert_eq!(
        distribute_tab_widths(&[100.0, 200.0], 400.0),
        vec![100.0, 200.0]
    );
    assert_eq!(
        distribute_tab_widths(&[220.0, 220.0], 200.0),
        vec![100.0, 100.0]
    );
    assert_eq!(
        distribute_tab_widths(&[90.0, 220.0], 220.0),
        vec![90.0, 130.0]
    );
}
