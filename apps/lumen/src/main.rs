//! Lumen desktop application: a native GPU coding-agent workspace with multi-provider sessions, streaming, harness modes, slash commands and local persistence.
//!
//! See the [crate layout](../../../docs/architecture/crates.md) and the [architecture overview](../../../docs/architecture/overview.md).

#![warn(unreachable_pub)]
#![warn(unused_qualifications, rust_2018_idioms)]
#![warn(clippy::print_stdout)]

mod icons;
mod theme_tokens;
mod view;

pub(crate) use lumen_core::{dock, markdown, tabs, textutil};
pub(crate) use lumen_integrations::keepawake;
pub(crate) use lumen_state as state;
pub(crate) use lumen_terminal::terminal;

use lumen_framework::AppSpec;
use state::State;

#[allow(clippy::print_stdout)] // `--help` prints the subcommand list before the framework's flags.
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(code) = lumen_cli::dispatch(&args) {
        std::process::exit(code);
    }
    if matches!(args.first().map(String::as_str), Some("--help" | "-h")) {
        // Subcommands first; the framework prints its own flags after this.
        print!("{}", lumen_cli::help_text());
        println!();
    }
    let targets = match lumen_cli::open::parse_open_targets(&args) {
        Ok(targets) => targets,
        Err(err) => {
            eprintln!("lumen: {err}");
            std::process::exit(err.exit_code());
        }
    };
    let headless = args.iter().any(|arg| {
        matches!(
            arg.as_str(),
            "--snap" | "--tree" | "--script" | "--a11y" | "--help" | "-h"
        )
    });
    // One desktop window per data directory: the holder opens targets; later launches queue
    // them into the running window through the existing CLI queue and exit.
    let _desktop_lock = if headless {
        None
    } else {
        let data_dir = state::default_data_dir();
        match lumen_cli::open::acquire_desktop_lock(&data_dir) {
            Ok(Some(lock)) => {
                if !targets.is_empty()
                    && let Err(err) = lumen_cli::open::queue_open_targets(&data_dir, &targets)
                {
                    eprintln!("lumen: {err}");
                    std::process::exit(1);
                }
                Some(lock)
            }
            Ok(None) => {
                if !targets.is_empty()
                    && let Err(err) = lumen_cli::open::queue_open_targets(&data_dir, &targets)
                {
                    eprintln!("lumen: {err}");
                    std::process::exit(1);
                }
                return;
            }
            Err(err) => {
                eprintln!("lumen: {err}");
                std::process::exit(1);
            }
        }
    };
    // Local-only crash records: a panic writes crash.json in the data directory (no telemetry).
    state::install_panic_hook();
    lumen_framework::run(
        AppSpec::new("Lumen", state::DEFAULT_SIZE, State::desktop, view::view)
            .description("native Rust coding-agent workspace")
            .scenes(state::SCENES)
            .on_key(|state, key| {
                view::access::note_keyboard();
                state.handle_key(key);
            })
            .on_chord(|state, chord| {
                view::access::note_keyboard();
                state.handle_chord(chord)
            })
            .focus_request(view::access::focus_request)
            .announce(view::access::announce)
            .wants_ime(view::access::wants_ime)
            .ime_cursor_area(view::access::ime_cursor_area)
            .on_raw_chord(State::handle_raw_chord)
            .wants_text_input(State::wants_text_input)
            .on_scroll(State::handle_scroll)
            .on_scroll_at(State::handle_scroll_at)
            .on_hover(State::set_hover)
            // Rebuild on a pointer move only when it changed something visible.
            .on_pointer_move_changed(State::handle_pointer_move)
            .on_pointer_down_ext(|state, down| {
                view::access::note_pointer();
                state.handle_pointer_down_ext(down);
            })
            .on_pointer_middle(|state, _x, _y, key| {
                state.handle_middle_click(key.as_deref());
            })
            .on_pointer_up(State::handle_pointer_up)
            .on_context(State::handle_context)
            .on_file_drop(|state, path| state.attach_dropped_path(&path))
            .on_focus_change(State::on_focus_key)
            .on_window_focus(State::set_window_focused)
            .window_command(State::take_window_command)
            .on_tick(State::tick)
            .busy(State::wants_frames)
            .idle_poll(State::idle_poll_interval)
            .theme_dark(State::theme_is_dark)
            .reduce_motion(State::reduce_motion_effective)
            .ui_zoom(State::ui_zoom)
            .wants_raw_tab(State::wants_raw_tab)
            .wants_raw_ctrl(State::wants_raw_ctrl)
            .wants_raw_escape(State::wants_raw_escape)
            .on_resize(State::handle_resize)
            // macOS: no native title bar, so tab drags reach the app; it draws its own traffic lights.
            .custom_titlebar(cfg!(target_os = "macos"))
            .window_radius(10.0)
            .window_outline(lumen_framework::Color::rgba(255, 255, 255, 20)),
    );
}
