//! Lumen desktop application: a native GPU coding-agent workspace with multi-provider sessions, streaming, harness modes, slash commands and local persistence.
//!
//! See the [crate layout](../../../docs/architecture/crates.md) and the [architecture overview](../../../docs/architecture/README.md).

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

/// Restore the window set the previous run left behind: the first workspace opens in this
/// process, every other one gets its own `--new-window` process.
fn restore_previous_windows(data_dir: &std::path::Path) {
    let mut workspaces: Vec<_> = state::window_registry::take_restore_workspaces(data_dir)
        .into_iter()
        .filter(|workspace| state::window_registry::workspace_owner(data_dir, workspace).is_none())
        .collect();
    let Some(first) = workspaces.first().cloned() else {
        return;
    };
    let requests =
        lumen_cli::open::open_target_requests(&[lumen_cli::open::OpenTarget::Workspace(first)]);
    if let Err(err) = state::window_registry::write_startup_requests(data_dir, &requests) {
        eprintln!("lumen: {err}");
    }
    workspaces.remove(0);
    for workspace in workspaces {
        if let Err(err) = lumen_cli::open::spawn_new_window(Some(&workspace)) {
            eprintln!("lumen: {err}");
        }
    }
}

/// A workspace for a target-less `--new-window` launch: the launch directory, or the home
/// directory when another live window already owns the launch directory.
fn free_launch_workspace(data_dir: &std::path::Path) -> Option<std::path::PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd);
    }
    if let Some(home) = lumen_core::proc::home_dir() {
        candidates.push(home);
    }
    candidates.into_iter().find(|path| {
        path.is_dir() && state::window_registry::workspace_owner(data_dir, path).is_none()
    })
}

/// Whether the process was launched by an OS file association ("Open With") rather than a CLI
/// invocation. OS association launches get the declared document-type filter.
fn os_open_launch(args: &[String]) -> bool {
    #[cfg(target_os = "macos")]
    {
        let _ = args;
        lumen_core::proc::login_env::var_os("__CFBundleIdentifier").is_some()
    }
    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    {
        let _ = args;
        lumen_core::proc::login_env::var_os("GIO_LAUNCHED_DESKTOP_FILE").is_some()
    }
    #[cfg(target_os = "windows")]
    {
        use std::io::IsTerminal;
        args.len() == 1
            && !args[0].starts_with('-')
            && std::path::Path::new(&args[0]).is_absolute()
            && !std::io::stdout().is_terminal()
    }
    #[cfg(not(any(
        target_os = "macos",
        target_os = "linux",
        target_os = "freebsd",
        target_os = "windows"
    )))]
    {
        let _ = args;
        false
    }
}

/// The binary is also the CLI, so it stays a console program, and Windows opens a console window
/// for a desktop launch. Restart once with a hidden console: that window closes, and every child
/// process (git, shells, agents) inherits the hidden one instead of opening its own.
#[cfg(windows)]
fn relaunch_without_console(args: &[String]) {
    use std::os::windows::process::CommandExt;
    const MARKER: &str = "LUMEN_HIDDEN_CONSOLE";
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    // Other flags (`--snap`, `--version`, ...) print to the caller's console.
    let desktop = args
        .iter()
        .all(|arg| !arg.starts_with('-') || arg == "--new-window");
    if !desktop || lumen_core::proc::login_env::var_os(MARKER).is_some() {
        return;
    }
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let spawned = lumen_core::proc::command(exe)
        .args(args)
        .env(MARKER, "1")
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
    // On failure keep running here, console window and all.
    if spawned.is_ok() {
        lumen_core::scratch::exit(0);
    }
}

/// A window that an agent opened starts again without what the agent was started with, and
/// on macOS once more for the allocator setting.
fn restart_for_window() {
    lumen_core::proc::restore_prompts();
    #[cfg(target_os = "macos")]
    tune_malloc();
}

/// macOS malloc keeps freed blocks of 128 KiB and more resident in its large-block cache and
/// rarely reuses them for a growing session store: a 2,000-message history measured 75 MB with
/// the cache off and 176–672 MB with it on, nearly all of it "Malloc Large (empty)" in `vmmap`.
/// libmalloc reads `MallocLargeCache` once at process start, so a desktop start that lacks it
/// restarts itself once with it (the app bundle sets it through `LSEnvironment`, so a Dock start
/// does not need to). `exec` keeps the process id. A value the user set is left alone, and
/// children never inherit Lumen's own setting (`login_env::withheld`).
#[cfg(target_os = "macos")]
fn tune_malloc() {
    use lumen_core::proc::login_env;
    use std::os::unix::process::CommandExt;
    if login_env::var_os("MallocLargeCache").is_some() {
        return;
    }
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let err = login_env::system_command(exe)
        .args(std::env::args_os().skip(1))
        .env("MallocLargeCache", "0")
        .env(login_env::MALLOC_TUNED, "1")
        .exec();
    eprintln!("lumen: could not restart with the allocator setting: {err}");
}

/// What commands of agents are started through: the copy of Lumen that starts them (this also
/// removes the copies of builds nothing runs), and the sandbox of this system.
fn prepare_confinement() {
    lumen_core::proc::prepare_launcher();
    lumen_core::sandbox::prepare();
}

#[allow(clippy::print_stdout)] // `--help` prints the subcommand list before the framework's flags.
fn main() {
    // Before anything opens files, for the window, the CLI and the daemons alike.
    if let Err(err) = lumen_core::open_files::raise_limit() {
        eprintln!("lumen: could not raise the open-file limit: {err}");
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    // Started to decode one document, to launch an agent, or by `ssh` to ask a person.
    let helper = state::document_helper_main()
        .or_else(|| lumen_core::proc::launcher_main(state::i18n::agent_prompt_refusal));
    if let Some(code) = helper.or_else(|| state::askpass_helper(&args)) {
        std::process::exit(code);
    }
    // Removes this process's temporary folders (command output, sandbox) when `main` returns.
    // Below, only `scratch::exit` may end the process.
    let _folders = lumen_core::scratch::ProcessFolders::hold();
    if let Some(code) = lumen_cli::dispatch(&args) {
        lumen_core::scratch::exit(code);
    }
    #[cfg(windows)]
    relaunch_without_console(&args);
    if matches!(args.first().map(String::as_str), Some("--help" | "-h")) {
        // Subcommands first; the framework prints its own flags after this.
        print!("{}", lumen_cli::help_text());
        println!();
    }
    let parsed_targets = if os_open_launch(&args) {
        lumen_cli::open::parse_os_open_targets(&args)
    } else {
        lumen_cli::open::parse_open_targets(&args)
    };
    let targets = match parsed_targets {
        Ok(targets) => targets,
        Err(err) => {
            eprintln!("lumen: {err}");
            lumen_core::scratch::exit(err.exit_code());
        }
    };
    let headless = args.iter().any(|arg| {
        matches!(
            arg.as_str(),
            "--snap" | "--tree" | "--script" | "--a11y" | "--help" | "-h"
        )
    });
    // Each desktop window is its own process. The first window per data directory holds the
    // desktop lock and consumes forwarded launches; `--new-window [path]` skips the lock and
    // joins the shared window registry instead.
    let new_window = lumen_cli::open::wants_new_window(&args);
    // Before any thread exists: a restart replaces this process.
    if !headless {
        restart_for_window();
    }
    // A Dock, Finder or launcher start gets a stub `PATH` and none of the shell's exports, so
    // agent CLIs, `gh` and provider keys would look missing. The login shell is asked on a
    // worker while the window opens; every child and variable read sees its answer (see
    // `lumen_common::proc::login_env`). From the main thread, before any other thread exists.
    if !headless {
        lumen_core::proc::login_env::begin();
        // Off the main thread: it waits for the login shell's answer.
        std::thread::spawn(lumen_cli::log_trust_override);
        prepare_confinement();
        // Those of earlier processes that crashed or were killed.
        lumen_core::scratch::sweep_in_background();
        // Windows installs leave `lumen://` unregistered; packaged desktop launches claim it.
        // Off the launch path: registering spawns `reg` on Windows.
        std::thread::spawn(|| {
            let _ = lumen_platform::url_scheme::register_current(true);
        });
        // SIGTERM (logout, shutdown) and SIGHUP close the window the normal way, which flushes
        // state and stops child processes.
        lumen_core::shutdown::install();
    }
    let _desktop_lock = if headless {
        None
    } else if new_window {
        let data_dir = state::default_data_dir();
        if let Some(workspace) = lumen_cli::open::workspace_for_targets(&targets)
            && let Some(owner) = state::window_registry::workspace_owner(&data_dir, &workspace)
        {
            let _ = state::window_registry::request_focus(&data_dir, &owner.id, "launcher");
            eprintln!(
                "lumen: {} is already open in another Lumen window; focusing it.",
                workspace.display()
            );
            return;
        }
        let mut requests = lumen_cli::open::open_target_requests(&targets);
        if requests.is_empty()
            && let Some(workspace) = free_launch_workspace(&data_dir)
        {
            requests =
                lumen_cli::open::open_target_requests(&[lumen_cli::open::OpenTarget::Workspace(
                    workspace,
                )]);
        }
        if !requests.is_empty()
            && let Err(err) = state::window_registry::write_startup_requests(&data_dir, &requests)
        {
            eprintln!("lumen: {err}");
            lumen_core::scratch::exit(1);
        }
        None
    } else {
        let data_dir = state::default_data_dir();
        match lumen_cli::open::acquire_desktop_lock(&data_dir) {
            Ok(Some(lock)) => {
                if targets.is_empty() {
                    restore_previous_windows(&data_dir);
                } else if let Err(err) = lumen_cli::open::queue_open_targets(&data_dir, &targets) {
                    eprintln!("lumen: {err}");
                    lumen_core::scratch::exit(1);
                }
                Some(lock)
            }
            Ok(None) => {
                if !targets.is_empty()
                    && let Err(err) = lumen_cli::open::queue_open_targets(&data_dir, &targets)
                {
                    eprintln!("lumen: {err}");
                    lumen_core::scratch::exit(1);
                }
                return;
            }
            Err(err) => {
                eprintln!("lumen: {err}");
                lumen_core::scratch::exit(1);
            }
        }
    };
    // Count the start for crash-loop detection before anything third-party loads.
    if !headless {
        start_boot(&state::default_data_dir(), &args, new_window);
    }
    // Local-only crash records: a panic writes crash.json in the data directory (no telemetry).
    state::install_panic_hook();
    lumen_core::jobs::set_completion_waker(lumen_framework::wake);
    lumen_core::proc::login_env::on_ready(lumen_framework::wake);
    if !lumen_framework::try_run(app_spec()) {
        lumen_core::scratch::exit(1);
    }
    if state::safe_mode::restart_requested() {
        // The new process must be able to take the desktop lock.
        drop(_desktop_lock);
        if let Err(err) =
            std::env::current_exe().and_then(|exe| relaunch_command(exe).spawn().map(drop))
        {
            eprintln!("lumen: could not restart: {err}");
        }
    }
}

/// The normal start that replaces a safe-mode window: no arguments, so no `--safe-mode`, and the
/// previous windows are restored as on any launch.
fn relaunch_command(exe: std::path::PathBuf) -> std::process::Command {
    lumen_core::proc::command(exe)
}

/// Enter safe mode after a crash loop or `--safe-mode`, and keep the record of this start.
fn start_boot(data_dir: &std::path::Path, args: &[String], new_window: bool) {
    let forced = args.iter().any(|arg| arg == "--safe-mode");
    state::safe_mode::enter_for_window(data_dir, forced, new_window);
    if new_window {
        return;
    }
    let data_dir = data_dir.to_path_buf();
    // A process that dies before this leaves the start counted.
    std::thread::spawn(move || {
        std::thread::sleep(state::safe_mode::STARTUP_GRACE);
        state::safe_mode::start_succeeded(&data_dir);
    });
}

/// Open what the system handed the running app, filtered and parsed like a launch from it.
fn open_system_request(state: &mut State, request: lumen_framework::OpenRequest) {
    let args: Vec<String> = match request {
        lumen_framework::OpenRequest::Files(paths) => paths
            .iter()
            .map(|path| path.to_string_lossy().into_owned())
            .collect(),
        lumen_framework::OpenRequest::Url(url) => vec![url],
    };
    match lumen_cli::open::parse_os_open_targets(&args) {
        Ok(targets) => state.open_from_system(lumen_cli::open::open_target_requests(&targets)),
        Err(err) => state.report_open_failure(&err.to_string()),
    }
}

/// The app's callbacks: what `main` runs and what the scene determinism tests render through,
/// so a test exercises the same tick, settle and theme wiring as a real launch.
fn app_spec() -> AppSpec<State> {
    AppSpec::new("Lumen", state::DEFAULT_SIZE, State::desktop, view::view)
        .description("native Rust coding-agent workspace")
        .scenes(state::scenes())
        .before_scene(State::begin_scene)
        .after_scene(State::clear_transient_status)
        .scene_failure(State::scene_failure)
        .scene_pressed(State::scene_pressed)
        .on_key(|state, key| {
            view::access::note_keyboard();
            if !view::tab_keys(state, &key) {
                state.handle_key(key);
            }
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
        .on_pinch(view::pinch::on_pinch)
        .on_hover(State::set_hover)
        // Rebuild on a pointer move only when it changed something visible.
        .on_pointer_move_changed(State::handle_pointer_move)
        .on_pointer_down_ext(|state, down| {
            view::access::note_pointer();
            state.handle_pointer_down_ext(down);
        })
        .on_pointer_middle(|state, x, y, key| {
            if !state.terminal_middle_click(x, y) {
                state.handle_middle_click(key.as_deref());
            }
        })
        .on_pointer_up(State::handle_pointer_up)
        .on_context(State::handle_context)
        .on_keyboard_context(State::handle_keyboard_context)
        .queued_key(State::take_queued_key)
        .on_file_drop_at(State::os_file_dropped)
        .on_file_hover(State::os_file_hover)
        .on_focus_change(State::on_focus_key)
        .on_window_focus(State::set_window_focused)
        // macOS "Open With", Dock drops and lumen:// links of the running app.
        .on_open_request(open_system_request)
        .window_command(State::take_window_command)
        .dock_badge(State::dock_badge_count)
        .on_close_request(State::close_requested)
        // On macOS a system quit ends the process after this, without returning to `main`.
        .on_presented(State::frame_presented)
        .on_exit(|state| {
            state.end_documents();
            state::safe_mode::end_start();
            lumen_core::scratch::remove_own();
        })
        // macOS: the system menu bar is built from the same rows as the in-window bar.
        .native_menu(State::native_menu)
        .on_menu(State::native_menu_activate)
        .on_native_menu(State::set_native_menu_active)
        // Window translucency (macOS, Windows 11, KDE Wayland, KWin on X11): blurred desktop
        // behind the window chrome, with the system's honest status for Settings.
        .window_translucent(State::window_translucency)
        .window_translucent_at_launch(State::window_translucency_at_launch)
        .on_window_glass(State::set_window_glass_active)
        .on_window_glass_status(State::set_window_glass_status)
        .on_startup_failure(|cause| {
            (
                lumen_i18n::tr("editor_files.gpu.title"),
                lumen_i18n::tr_args(
                    "editor_files.gpu.body",
                    &[("cause", lumen_i18n::Arg::Str(cause))],
                ),
            )
        })
        .on_tick(view::tick)
        .busy(State::wants_frames)
        .settle(State::settle_for_snapshot)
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
        .window_outline(lumen_framework::Color::rgba(255, 255, 255, 20))
}

#[cfg(test)]
mod restart_tests {
    #[test]
    fn safe_mode_record_is_written_at_boot_and_cleared_by_the_exit_hook() {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-safe-mode", "wiring");
        super::start_boot(&dir, &[], false);
        assert!(dir.join("startup.json").is_file());
        let mut state = crate::state::State::headless_with_data_dir(dir.join("state"));
        let spec = super::app_spec();
        assert!(spec.on_close_request.is_some());
        // The mark of a document that is being opened goes with this one.
        assert!(spec.on_presented.is_some());
        (spec.on_exit.expect("wired"))(&mut state);
        assert!(!dir.join("startup.json").exists());
    }

    #[test]
    fn safe_mode_restart_starts_this_program_normally() {
        let exe = std::path::PathBuf::from("/apps/lumen");
        let command = super::relaunch_command(exe.clone());
        assert_eq!(command.get_program(), exe.as_os_str());
        assert_eq!(command.get_args().count(), 0, "so no --safe-mode");
    }
}
