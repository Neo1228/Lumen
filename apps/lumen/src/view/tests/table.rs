use super::*;
use crate::view::chat::table::table_column_widths;

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| (*item).to_owned()).collect()
}

#[test]
fn table_that_fits_fills_the_lane_and_does_not_scroll() {
    let headers = strings(&["Name", "Value"]);
    let rows = vec![strings(&["heartbeat", "25s"])];
    let widths = table_column_widths(&headers, &rows, 2, 700.0);
    assert!(!widths.overflows(700.0), "{widths:?}");
    assert!((widths.total - 700.0).abs() < 0.5, "{widths:?}");
}

#[test]
fn columns_never_drop_below_their_longest_word() {
    // A short second column next to a long prose column: the squeeze must keep "unbreakable".
    let headers = strings(&["Description", "Token"]);
    let rows = vec![strings(&[
        "a long description that is happy to wrap across several lines in a narrow lane",
        "unbreakable_identifier",
    ])];
    let lane = 300.0;
    let widths = table_column_widths(&headers, &rows, 2, lane);
    let word = text_width("unbreakable_identifier", 12.0, false) + 16.0;
    assert!(widths.columns[1] >= word, "{widths:?}");
    assert!(!widths.overflows(lane), "{widths:?}");
    assert!((widths.total - lane).abs() < 0.5, "{widths:?}");
}

#[test]
fn table_wider_than_the_lane_keeps_its_columns_and_scrolls() {
    let headers = strings(&[
        "alpha_alpha_alpha_alpha",
        "beta_beta_beta_beta",
        "gamma_gamma_gamma",
    ]);
    let rows = vec![strings(&[
        "delta_delta_delta_delta",
        "epsilon_epsilon_epsilon",
        "zeta_zeta_zeta_zeta_zeta",
    ])];
    let lane = 300.0;
    let widths = table_column_widths(&headers, &rows, 3, lane);
    assert!(widths.overflows(lane), "{widths:?}");
    for (idx, cell) in rows[0].iter().enumerate() {
        assert!(
            widths.columns[idx] >= text_width(cell, 12.0, false) + 16.0,
            "column {idx} narrower than its word: {widths:?}"
        );
    }
}

#[test]
fn wide_table_gets_a_horizontal_scroller_in_the_transcript() {
    let dir = temp_dir("wide_table");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    let cell = |word: &str| format!("{word}_{word}_{word}_{word}_{word}");
    let table = format!(
        "| {} | {} | {} | {} |\n| --- | --- | --- | --- |\n| {} | {} | {} | {} |",
        cell("alpha"),
        cell("beta"),
        cell("gamma"),
        cell("delta"),
        cell("one"),
        cell("two"),
        cell("three"),
        cell("four"),
    );
    if let Some(session) = state.raw().sessions.first_mut() {
        session.messages.push(Msg {
            role: RoleKind::Assistant,
            text: table,
            thought: String::new(),
            images: Vec::new(),
            thought_secs: None,
            tools: Vec::new(),
            error: false,
            tokens: 0,
            cached_tokens: 0,
            cost_usd: 0.0,
            timestamp: 0,
        });
    }
    let text = tree(state, 1568.0, 1005.0);
    assert!(text.contains("key=table.scroll."), "wide table scrolls");

    let mut narrow = State::new_with_data_dir(dir.to_path_buf());
    if let Some(session) = narrow.raw().sessions.first_mut() {
        session.messages.push(Msg {
            role: RoleKind::Assistant,
            text: "| Name | Value |\n| --- | --- |\n| heartbeat | 25s |".into(),
            thought: String::new(),
            images: Vec::new(),
            thought_secs: None,
            tools: Vec::new(),
            error: false,
            tokens: 0,
            cached_tokens: 0,
            cost_usd: 0.0,
            timestamp: 0,
        });
    }
    let text = tree(narrow, 1568.0, 1005.0);
    assert!(
        !text.contains("key=table.scroll."),
        "a table that fits does not scroll"
    );
}
