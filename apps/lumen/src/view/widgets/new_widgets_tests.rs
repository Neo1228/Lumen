//! The shared link, tab bar, radio row and trailing row action: what a person's press or key
//! does to them, and their picture in both themes.

use lumen_common::testutil::TestDir;
use lumen_framework::{Env, KeyInput, Runtime, press_named_key};

use crate::view::prelude::*;
use crate::view::widgets::list_row::ListRow;
use crate::view::widgets::{TabItem, TextLink, radio_row, radio_row_disabled, tab_bar};

const W: f32 = 320.0;

/// The one thing every press here changes: how often it ran, kept in the status line's tab.
#[derive(Default)]
struct Log {
    tab: usize,
    presses: usize,
}

thread_local! {
    static LOG: std::cell::RefCell<Log> = std::cell::RefCell::default();
}

fn pressed(_: &mut State) {
    LOG.with_borrow_mut(|log| log.presses += 1);
}

fn choose(_: &mut State, tab: usize) {
    LOG.with_borrow_mut(|log| {
        log.tab = tab;
        log.presses += 1;
    });
}

fn page(state: &State, _: &mut lumen_framework::Cx<State>) -> El {
    let selected = LOG.with_borrow(|log| log.tab);
    let tab = |at: usize, label, count, enabled| {
        let item = TabItem {
            key: format!("new.tab.{at}"),
            label,
            count,
            selected: selected == at,
            enabled,
        };
        (item, at)
    };
    let tabs = [
        tab(0, "Changes", Some(3), true),
        tab(1, "Checks", None, true),
        tab(2, "Locked", None, false),
        tab(3, "History", None, true),
    ];
    let delete = crate::view::widgets::press::Pressable::new("new.row.remove", "Remove").build(
        row()
            .size(Size::Fixed(24.0), Size::Fixed(24.0))
            .center()
            .child(El::text("×", 12.0, t().text_muted)),
        pressed,
    );
    col()
        .size(Size::Fixed(W), Size::Auto)
        .padding(Edges::all(8.0))
        .gap(8.0)
        .child(tab_bar(state, "Views", &tabs, W - 16.0, choose))
        .child(TextLink::new("new.link", "Open the log").build(state, pressed))
        .child(
            TextLink::new("new.link.off", "Not ready")
                .enabled(false)
                .build(state, pressed),
        )
        .child(radio_row(
            state,
            "new.radio",
            "Ask first",
            Some("Before a command runs"),
            true,
            W - 16.0,
            pressed,
        ))
        .child(radio_row(
            state,
            "new.radio.two",
            "Run at once",
            None,
            false,
            W - 16.0,
            pressed,
        ))
        .child(radio_row_disabled(
            state,
            "new.radio.off",
            "Managed by your administrator",
            None,
            false,
            W - 16.0,
        ))
        .child(
            ListRow::new("new.row", "A row with one action beside it", W - 16.0)
                .trailing(delete)
                .build(state, pressed),
        )
        .fill(t().surface)
}

fn runtime() -> (TestDir, Runtime<State>) {
    LOG.with_borrow_mut(|log| *log = Log::default());
    let dir = TestDir::with_prefix("lumen-widgets", "new");
    let state = State::headless_with_data_dir(dir.to_path_buf());
    let mut runtime = Runtime::new(state, page, (W, 360.0), Env::default());
    runtime.frame(0.0);
    (dir, runtime)
}

fn presses() -> usize {
    LOG.with_borrow(|log| log.presses)
}

fn click(runtime: &mut Runtime<State>, key: &str) {
    let (x, y) = runtime
        .scene()
        .hits
        .iter()
        .find(|hit| hit.key.as_deref() == Some(key))
        .map(|hit| (hit.rect.x + hit.rect.w * 0.5, hit.rect.y + hit.rect.h * 0.5))
        .unwrap_or_else(|| panic!("{key} is drawn"));
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    runtime.frame(0.0);
}

#[test]
fn a_press_reaches_its_action_once_and_a_disabled_widget_does_not_act() {
    let (_dir, mut runtime) = runtime();
    for key in [
        "new.link",
        "new.radio.two",
        "new.row",
        "new.row.remove",
        "new.tab.1",
    ] {
        let before = presses();
        click(&mut runtime, key);
        assert_eq!(presses(), before + 1, "{key}");
    }
    let before = presses();
    for key in ["new.link.off", "new.radio.off", "new.tab.2"] {
        click(&mut runtime, key);
        assert!(!runtime.tab_stops().iter().any(|stop| stop == key), "{key}");
    }
    assert_eq!(presses(), before);
}

#[test]
fn arrows_select_the_tab_that_takes_focus_and_is_drawn_selected() {
    let (_dir, mut runtime) = runtime();
    let spec = crate::app_spec();
    assert!(runtime.request_focus("new.tab.0"));
    // Right skips the disabled tab and wraps; Left goes back.
    for (key, at) in [
        (KeyInput::Right, 1),
        (KeyInput::Right, 3),
        (KeyInput::Right, 0),
        (KeyInput::Left, 3),
    ] {
        press_named_key(&spec, &mut runtime, key);
        let focus = format!("new.tab.{at}");
        assert_eq!(LOG.with_borrow(|log| log.tab), at);
        assert_eq!(runtime.focused_key(), Some(focus.as_str()));
        let stops = runtime.tab_stops();
        let tabs: Vec<_> = stops.iter().filter(|k| k.starts_with("new.tab.")).collect();
        assert_eq!(tabs, [&focus], "the selected tab is the group's stop");
        let drawn = runtime
            .scene()
            .hits
            .iter()
            .filter(|hit| hit.role.as_deref() == Some("tab"))
            .filter(|hit| {
                hit.access
                    .as_ref()
                    .is_some_and(|a| a.selected == Some(true))
            })
            .map(|hit| hit.key.as_deref().unwrap_or_default().to_owned())
            .collect::<Vec<_>>();
        assert_eq!(drawn, [focus]);
    }
}

#[test]
fn the_new_widgets_draw_in_both_themes() {
    for (dark, name) in [(true, "widgets-new-dark"), (false, "widgets-new-light")] {
        crate::theme_tokens::set_dark(dark);
        let (_dir, mut runtime) = runtime();
        assert!(runtime.request_focus("new.tab.0"));
        runtime.frame(0.0);
        if let Some(out) = lumen_common::proc::login_env::var_os("LUMEN_CROPS_DIR") {
            let scaled = runtime.scene().scaled_for_render(2.0);
            let shot = lumen_framework::render::render_headless(&scaled, 640, 720)
                .expect("renders offscreen");
            let path = std::path::PathBuf::from(out).join(format!("{name}.png"));
            lumen_framework::render::write_png(path, &shot).expect("writes the picture");
        }
    }
    crate::theme_tokens::set_dark(true);
}
