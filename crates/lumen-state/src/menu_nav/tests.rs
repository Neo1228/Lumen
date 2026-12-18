use super::*;

struct Row {
    label: &'static str,
    enabled: bool,
    sub: Vec<Row>,
}

fn row(label: &'static str) -> Row {
    Row {
        label,
        enabled: true,
        sub: Vec::new(),
    }
}

fn off(label: &'static str) -> Row {
    Row {
        enabled: false,
        ..row(label)
    }
}

impl NavItem for Row {
    fn label(&self) -> &str {
        self.label
    }
    fn enabled(&self) -> bool {
        self.enabled
    }
    fn submenu(&self) -> &[Self] {
        &self.sub
    }
}

fn menu() -> Vec<Row> {
    vec![
        row("Open"),
        off("Copy Path"),
        row("Copy Title"),
        row("Rename"),
        off("Delete"),
    ]
}

#[test]
fn up_down_wrap_and_skip_disabled_rows() {
    let items = menu();
    let now = Instant::now();
    let mut nav = MenuNav::default();
    let cfg = NavConfig::MENU;
    assert_eq!(nav.press(NavKey::Down, &items, cfg, now), NavOutcome::Moved);
    assert_eq!(nav.active(), Some(0));
    nav.press(NavKey::Down, &items, cfg, now);
    assert_eq!(nav.active(), Some(2), "disabled Copy Path skipped");
    nav.press(NavKey::Down, &items, cfg, now);
    assert_eq!(nav.active(), Some(3));
    nav.press(NavKey::Down, &items, cfg, now);
    assert_eq!(
        nav.active(),
        Some(0),
        "disabled Delete skipped, wraps to first"
    );
    nav.press(NavKey::Up, &items, cfg, now);
    assert_eq!(nav.active(), Some(3), "Up wraps over the disabled last row");
}

#[test]
fn up_with_no_active_row_starts_at_the_last_enabled_row() {
    let items = menu();
    let mut nav = MenuNav::default();
    nav.press(NavKey::Up, &items, NavConfig::MENU, Instant::now());
    assert_eq!(nav.active(), Some(3));
}

#[test]
fn lists_clamp_instead_of_wrapping() {
    let items = menu();
    let now = Instant::now();
    let mut nav = MenuNav::new(Some(3));
    assert_eq!(
        nav.press(NavKey::Down, &items, NavConfig::LIST, now),
        NavOutcome::Unchanged
    );
    assert_eq!(nav.active(), Some(3));
    nav.set_active(Some(0));
    assert_eq!(
        nav.press(NavKey::Up, &items, NavConfig::LIST, now),
        NavOutcome::Unchanged
    );
}

#[test]
fn home_end_and_page_keys_jump_to_the_first_and_last_enabled_row() {
    let items = menu();
    let now = Instant::now();
    let mut nav = MenuNav::new(Some(2));
    nav.press(NavKey::Home, &items, NavConfig::MENU, now);
    assert_eq!(nav.active(), Some(0));
    nav.press(NavKey::End, &items, NavConfig::MENU, now);
    assert_eq!(nav.active(), Some(3), "Delete is disabled");
    nav.press(NavKey::PageUp, &items, NavConfig::MENU, now);
    assert_eq!(nav.active(), Some(0));
    nav.press(NavKey::PageDown, &items, NavConfig::MENU, now);
    assert_eq!(nav.active(), Some(3));
}

#[test]
fn enter_and_space_run_the_active_enabled_row_only() {
    let items = menu();
    let now = Instant::now();
    let mut nav = MenuNav::default();
    let cfg = NavConfig::MENU;
    assert_eq!(
        nav.press(NavKey::Enter, &items, cfg, now),
        NavOutcome::Unchanged
    );
    nav.set_active(Some(2));
    assert_eq!(
        nav.press(NavKey::Enter, &items, cfg, now),
        NavOutcome::Activate(2)
    );
    assert_eq!(
        nav.press(NavKey::Space, &items, cfg, now),
        NavOutcome::Activate(2)
    );
    nav.set_active(Some(1));
    assert_eq!(
        nav.press(NavKey::Enter, &items, cfg, now),
        NavOutcome::Unchanged,
        "a disabled row never runs"
    );
}

#[test]
fn escape_and_tab_close_a_menu_but_tab_steps_a_list() {
    let items = menu();
    let now = Instant::now();
    let mut nav = MenuNav::new(Some(0));
    assert_eq!(
        nav.press(NavKey::Escape, &items, NavConfig::MENU, now),
        NavOutcome::Close
    );
    assert_eq!(
        nav.press(NavKey::Tab, &items, NavConfig::MENU, now),
        NavOutcome::Close
    );
    assert_eq!(
        nav.press(NavKey::BackTab, &items, NavConfig::MENU, now),
        NavOutcome::Close
    );
    assert_eq!(
        nav.press(NavKey::Tab, &items, NavConfig::LIST, now),
        NavOutcome::Moved
    );
    assert_eq!(nav.active(), Some(2));
    nav.press(NavKey::BackTab, &items, NavConfig::LIST, now);
    assert_eq!(nav.active(), Some(0));
}

#[test]
fn typeahead_selects_by_prefix_skips_disabled_and_resets_after_a_second() {
    let items = menu();
    let start = Instant::now();
    let mut nav = MenuNav::default();
    let cfg = NavConfig::MENU;
    nav.press(NavKey::Char('c'), &items, cfg, start);
    assert_eq!(
        nav.active(),
        Some(2),
        "Copy Path is disabled, Copy Title matches"
    );
    nav.press(
        NavKey::Char('o'),
        &items,
        cfg,
        start + Duration::from_millis(300),
    );
    assert_eq!(nav.typed(), "co");
    assert_eq!(nav.active(), Some(2));
    // After the timeout the buffer starts again: "r" jumps to Rename, not "cor".
    nav.press(
        NavKey::Char('r'),
        &items,
        cfg,
        start + Duration::from_millis(1500),
    );
    assert_eq!(nav.typed(), "r");
    assert_eq!(nav.active(), Some(3));
    // Within the second the prefix keeps growing and finds nothing: the row stays.
    nav.press(
        NavKey::Char('z'),
        &items,
        cfg,
        start + Duration::from_millis(1600),
    );
    assert_eq!(nav.active(), Some(3));
    assert_eq!(nav.typed(), "rz");
}

#[test]
fn repeating_one_letter_cycles_the_rows_that_start_with_it() {
    let items = vec![row("Alpha"), row("Beta"), row("Bravo"), row("Bronze")];
    let now = Instant::now();
    let mut nav = MenuNav::default();
    let cfg = NavConfig::MENU;
    nav.press(NavKey::Char('b'), &items, cfg, now);
    assert_eq!(nav.active(), Some(1));
    nav.press(NavKey::Char('b'), &items, cfg, now);
    assert_eq!(nav.active(), Some(2));
    nav.press(NavKey::Char('b'), &items, cfg, now);
    assert_eq!(nav.active(), Some(3));
    nav.press(NavKey::Char('b'), &items, cfg, now);
    assert_eq!(nav.active(), Some(1), "cycles back");
}

#[test]
fn space_extends_a_word_being_typed_and_runs_the_row_otherwise() {
    let items = vec![row("New file"), row("New folder"), row("Open")];
    let now = Instant::now();
    let mut nav = MenuNav::default();
    let cfg = NavConfig::MENU;
    nav.press(NavKey::Char('n'), &items, cfg, now);
    nav.press(NavKey::Char('e'), &items, cfg, now);
    nav.press(NavKey::Char('w'), &items, cfg, now);
    nav.press(NavKey::Space, &items, cfg, now);
    nav.press(NavKey::Char('f'), &items, cfg, now);
    nav.press(NavKey::Char('o'), &items, cfg, now);
    assert_eq!(nav.typed(), "new fo");
    assert_eq!(nav.active(), Some(1));
    let later = now + Duration::from_secs(2);
    assert_eq!(
        nav.press(NavKey::Space, &items, cfg, later),
        NavOutcome::Activate(1)
    );
}

#[test]
fn lists_do_not_type_ahead() {
    let items = menu();
    let mut nav = MenuNav::default();
    assert_eq!(
        nav.press(NavKey::Char('r'), &items, NavConfig::LIST, Instant::now()),
        NavOutcome::Unchanged
    );
    assert_eq!(nav.active(), None);
}

#[test]
fn text_input_maps_to_nav_keys() {
    assert_eq!(
        NavKey::from_input(&KeyInput::Text(" ".into())),
        [NavKey::Space]
    );
    assert_eq!(
        NavKey::from_input(&KeyInput::Text("ab".into())),
        [NavKey::Char('a'), NavKey::Char('b')]
    );
    assert!(NavKey::from_input(&KeyInput::Copy).is_empty());
    assert!(NavKey::from_input(&KeyInput::Text("\u{7f}".into())).is_empty());
}

fn nested() -> Vec<Row> {
    let mut split = row("Split");
    split.sub = vec![off("Horizontal"), row("Vertical"), row("Both")];
    vec![row("Close"), split, row("New")]
}

#[test]
fn right_opens_a_submenu_on_its_first_enabled_row_and_left_closes_it() {
    let items = nested();
    let now = Instant::now();
    let mut levels = MenuLevels::default();
    let cfg = NavConfig::MENU;
    levels.press(NavKey::Down, &items, cfg, now);
    levels.press(NavKey::Down, &items, cfg, now);
    assert_eq!(levels.root_active(), Some(1));
    assert_eq!(
        levels.press(NavKey::Right, &items, cfg, now),
        MenuOutcome::Moved
    );
    assert_eq!(levels.depth(), 2);
    assert_eq!(
        levels.active_path(),
        [Some(1), Some(1)],
        "Horizontal is disabled"
    );
    levels.press(NavKey::Down, &items, cfg, now);
    assert_eq!(levels.active_path(), [Some(1), Some(2)]);
    assert_eq!(
        levels.press(NavKey::Left, &items, cfg, now),
        MenuOutcome::Moved
    );
    assert_eq!(levels.depth(), 1);
    assert_eq!(
        levels.press(NavKey::Left, &items, cfg, now),
        MenuOutcome::Unchanged
    );
    assert_eq!(
        levels.press(NavKey::Right, &items, cfg, now),
        MenuOutcome::Moved
    );
    assert_eq!(
        levels.press(NavKey::Enter, &items, cfg, now),
        MenuOutcome::Activate(vec![1, 1])
    );
}

#[test]
fn enter_on_a_submenu_row_opens_it_and_escape_closes_every_level() {
    let items = nested();
    let now = Instant::now();
    let mut levels = MenuLevels::default();
    let cfg = NavConfig::MENU;
    levels.set_root_active(Some(1));
    assert_eq!(
        levels.press(NavKey::Enter, &items, cfg, now),
        MenuOutcome::Moved
    );
    assert_eq!(levels.depth(), 2);
    assert_eq!(
        levels.press(NavKey::Escape, &items, cfg, now),
        MenuOutcome::Close
    );
}

#[test]
fn right_on_a_plain_row_does_nothing() {
    let items = nested();
    let mut levels = MenuLevels::default();
    levels.set_root_active(Some(0));
    assert_eq!(
        levels.press(NavKey::Right, &items, NavConfig::MENU, Instant::now()),
        MenuOutcome::Unchanged
    );
    assert_eq!(levels.depth(), 1);
}
