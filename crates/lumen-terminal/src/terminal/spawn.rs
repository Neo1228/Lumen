//! Starting a shell or program in a new PTY.

use super::*;

/// Clamp a requested grid to the supported range.
pub(super) fn clamp_grid(rows: u16, cols: u16) -> (u16, u16) {
    (
        rows.clamp(MIN_ROWS, MAX_ROWS),
        cols.clamp(MIN_COLS, MAX_COLS),
    )
}

pub(super) fn pty_size(rows: u16, cols: u16) -> PtySize {
    PtySize {
        rows,
        cols,
        pixel_width: cols * CELL_PX.0,
        pixel_height: rows * CELL_PX.1,
    }
}

/// The pieces of an open PTY session: local ones from `openpty`, or stand-ins for a session
/// a terminal daemon owns.
pub(crate) struct Parts {
    pub(super) master: Box<dyn MasterPty + Send>,
    pub(super) child: Box<dyn Child + Send + Sync>,
    pub(super) reader: Box<dyn Read + Send>,
    pub(super) writer: Box<dyn Write + Send>,
    pub(super) remote: Option<Arc<remote::RemoteLink>>,
    pub(super) title: Option<String>,
    pub(super) cwd: Option<String>,
    /// Set for a session that resolves itself later, see [`deferred`].
    #[cfg(any(unix, windows))]
    pub(super) deferred: Option<Arc<deferred::Slot>>,
}

/// On Windows, a workspace inside a WSL distro (`\\wsl.localhost\<distro>\...`) opens that
/// distro's shell in the matching Linux directory; anywhere else the normal shell runs.
pub(super) fn wsl_shell(cwd: &Path) -> Option<(String, Vec<String>)> {
    if !cfg!(windows) {
        return None;
    }
    let mut argv = lumen_core::wsl::shell_launch(cwd.to_str()?)?.into_iter();
    let program = argv.next()?;
    Some((program, argv.collect()))
}

/// Where the `wsl.exe` process itself starts: a UNC directory cannot be a process directory.
pub(super) fn wsl_host_dir() -> std::path::PathBuf {
    std::env::temp_dir()
}

/// The pane's variables on top of the inherited ones. A shell keeps the user's environment but
/// not Lumen's own credentials, those an outer Lumen put into this process included, so a pane
/// holds the hook token it was handed and no other. The shell's startup files may set them again.
pub(super) fn set_pane_env(cmd: &mut CommandBuilder, env: &[(&str, &str)]) {
    for name in lumen_core::proc::INJECTED_SECRET_VARS
        .into_iter()
        .chain(lumen_core::proc::APP_SECRET_VARS)
    {
        cmd.env_remove(name);
    }
    for (key, value) in env {
        cmd.env(key, value);
    }
}

/// Open a local PTY running `program`.
pub(super) fn local_parts(
    cwd: &Path,
    program: &str,
    args: &[&str],
    inherited: &[(OsString, OsString)],
    env: &[(&str, &str)],
    rows: u16,
    cols: u16,
) -> Result<Parts, String> {
    // portable-pty reports a missing cwd only inside the child, which then
    // exits at once and leaves a dead pane behind.
    if !cwd.is_dir() {
        return Err(format!("working directory not found: {}", cwd.display()));
    }
    let pair = native_pty_system()
        .openpty(pty_size(rows, cols))
        .map_err(|err| format!("openpty failed: {err}"))?;
    #[expect(
        clippy::disallowed_methods,
        reason = "the one PTY builder; it gets the login shell's variables below"
    )]
    let mut cmd = CommandBuilder::new(lumen_core::host::program(program));
    for name in lumen_core::proc::login_env::withheld() {
        cmd.env_remove(name);
    }
    for (name, value) in lumen_core::proc::login_env::overlay_vars() {
        cmd.env(name, value);
    }
    for (name, value) in inherited {
        cmd.env(name, value);
    }
    cmd.cwd(cwd);
    if let Some(home) = lumen_core::host::child_home() {
        cmd.env("HOME", home);
    }
    set_pane_env(&mut cmd, env);
    // The `lumen` command of this app, after the user's own entries.
    if let Some(dir) = lumen_common::cli_tool::binary()
        .as_deref()
        .and_then(Path::parent)
        && let Some(path) = cmd
            .get_env("PATH")
            .and_then(|path| lumen_common::cli_tool::path_with(path, dir))
    {
        cmd.env("PATH", path);
    }
    // After every variable is in place: the integration reads and replaces some of them.
    let args = integration::prepare(&mut cmd, program, args, env);
    cmd.args(args);
    cmd.env("TERM", "xterm-256color");
    cmd.env("COLORTERM", "truecolor");
    cmd.env("TERM_PROGRAM", "Lumen");
    let mut child = pair
        .slave
        .spawn_command(cmd)
        .map_err(|err| format!("spawn shell failed: {err}"))?;
    drop(pair.slave);
    let reader = pair.master.try_clone_reader().map_err(|err| {
        abort_spawn(child.as_mut());
        format!("pty reader failed: {err}")
    })?;
    let writer = pair.master.take_writer().map_err(|err| {
        abort_spawn(child.as_mut());
        format!("pty writer failed: {err}")
    })?;
    Ok(Parts {
        master: pair.master,
        child,
        reader,
        writer,
        remote: None,
        title: None,
        cwd: None,
        #[cfg(any(unix, windows))]
        deferred: None,
    })
}

impl TerminalSession {
    /// Spawn the user's default shell in `cwd` (see [`shell`] for the resolution rules).
    pub fn spawn_shell(cwd: &Path, rows: u16, cols: u16) -> Result<Self, String> {
        Self::spawn_shell_with(cwd, rows, cols, TerminalConfig::default())
    }

    /// Spawn the default shell with the chosen history length and palette.
    pub fn spawn_shell_with(
        cwd: &Path,
        rows: u16,
        cols: u16,
        config: TerminalConfig,
    ) -> Result<Self, String> {
        if let Some((program, args)) = wsl_shell(cwd) {
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            return Self::spawn_with_args_config(
                &wsl_host_dir(),
                &program,
                &args,
                rows,
                cols,
                config,
            );
        }
        let choice = shell::default_shell();
        let args: &[&str] = if choice.login { &["-l"] } else { &[] };
        Self::spawn_with_args_config(cwd, &choice.program, args, rows, cols, config)
    }

    pub fn spawn_program(cwd: &Path, program: &str, rows: u16, cols: u16) -> Result<Self, String> {
        Self::spawn_with_args(cwd, program, &[], rows, cols)
    }

    /// Run `program args` on a PTY (used for tests and for non-shell tools).
    pub fn spawn_with_args(
        cwd: &Path,
        program: &str,
        args: &[&str],
        rows: u16,
        cols: u16,
    ) -> Result<Self, String> {
        Self::spawn_with_env(cwd, program, args, &[], rows, cols)
    }

    /// Spawn the default shell with extra environment variables and session options.
    pub fn spawn_shell_with_env_config(
        cwd: &Path,
        rows: u16,
        cols: u16,
        env: &[(&str, &str)],
        config: TerminalConfig,
    ) -> Result<Self, String> {
        if let Some((program, args)) = wsl_shell(cwd) {
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            return Self::spawn_with_env_config(
                &wsl_host_dir(),
                &program,
                &args,
                env,
                rows,
                cols,
                config,
            );
        }
        let choice = shell::default_shell();
        let args: &[&str] = if choice.login { &["-l"] } else { &[] };
        Self::spawn_with_env_config(cwd, &choice.program, args, env, rows, cols, config)
    }

    /// [`Self::spawn_with_args`] with session options.
    pub fn spawn_with_args_config(
        cwd: &Path,
        program: &str,
        args: &[&str],
        rows: u16,
        cols: u16,
        config: TerminalConfig,
    ) -> Result<Self, String> {
        Self::spawn_with_env_config(cwd, program, args, &[], rows, cols, config)
    }

    /// [`Self::spawn_with_args`] with extra environment variables for the program (they win
    /// over the inherited ones, not over `TERM`, `COLORTERM` and `TERM_PROGRAM`).
    pub fn spawn_with_env(
        cwd: &Path,
        program: &str,
        args: &[&str],
        env: &[(&str, &str)],
        rows: u16,
        cols: u16,
    ) -> Result<Self, String> {
        Self::spawn_with_env_config(
            cwd,
            program,
            args,
            env,
            rows,
            cols,
            TerminalConfig::default(),
        )
    }

    /// [`Self::spawn_with_env`] with the preferred scrollback and palette.
    pub fn spawn_with_env_config(
        cwd: &Path,
        program: &str,
        args: &[&str],
        env: &[(&str, &str)],
        rows: u16,
        cols: u16,
        config: TerminalConfig,
    ) -> Result<Self, String> {
        Self::spawn_inheriting(cwd, program, args, &[], env, rows, cols, config)
    }

    /// [`Self::spawn_with_env_config`] with `inherited` variables that need not be Unicode,
    /// set before `env`: the terminal daemon's copy of the app's environment.
    #[expect(
        clippy::too_many_arguments,
        reason = "the public spawn arguments and one more"
    )]
    pub(crate) fn spawn_inheriting(
        cwd: &Path,
        program: &str,
        args: &[&str],
        inherited: &[(OsString, OsString)],
        env: &[(&str, &str)],
        rows: u16,
        cols: u16,
        config: TerminalConfig,
    ) -> Result<Self, String> {
        let (rows, cols) = clamp_grid(rows, cols);
        Self::assemble(
            local_parts(cwd, program, args, inherited, env, rows, cols)?,
            rows,
            cols,
            config,
        )
    }

    /// Wire the reader and writer threads and the screen model around an open PTY (local or
    /// held by a terminal daemon).
    pub(super) fn assemble(
        parts: Parts,
        rows: u16,
        cols: u16,
        config: TerminalConfig,
    ) -> Result<Self, String> {
        let Parts {
            master,
            mut child,
            reader,
            mut writer,
            remote,
            title,
            cwd,
            #[cfg(any(unix, windows))]
            deferred,
        } = parts;
        let shared = Arc::new(Shared {
            emu: FairMutex::new(Emulator::new_with_scrollback(rows, cols, config.scrollback)),
            generation: AtomicU64::new(1),
            eof: AtomicBool::new(false),
            title: Mutex::new(title),
            cwd: Mutex::new(cwd),
            tap: Mutex::new(None),
            clipboard: Mutex::new(Vec::new()),
            bells: AtomicU32::new(0),
            colors: Mutex::new(DefaultColors::DARK),
            palette: Mutex::new(config.palette.colors()),
            closing: AtomicBool::new(false),
        });
        if config.palette != TerminalPalette::Midnight {
            shared.emu.lock().set_colors(config.palette.colors());
        }
        let (input, to_pty) = mpsc::channel::<Vec<u8>>();
        let writer_shared = Arc::clone(&shared);
        let writer_thread = thread::Builder::new()
            .name("lumen-pty-writer".into())
            .spawn(move || {
                // Blocks while idle. `Drop` sets the close flag and then sends an empty
                // message to wake it, so bytes queued before the close are still written.
                while let Ok(bytes) = to_pty.recv() {
                    if bytes.is_empty() {
                        if writer_shared.closing.load(Ordering::Acquire) {
                            break;
                        }
                        continue;
                    }
                    if writer
                        .write_all(&bytes)
                        .and_then(|()| writer.flush())
                        .is_err()
                    {
                        break;
                    }
                }
            })
            .map_err(|err| {
                abort_spawn(child.as_mut());
                format!("pty writer thread failed: {err}")
            })?;
        let reader_shared = Arc::clone(&shared);
        // A daemon's screen model answers the program's queries; a second answer from the
        // attached side would reach the program twice.
        let replies = if remote.is_some() {
            mpsc::channel::<Vec<u8>>().0
        } else {
            input.clone()
        };
        #[cfg(any(unix, windows))]
        let late = deferred.clone();
        let reader_thread = match thread::Builder::new()
            .name("lumen-pty-reader".into())
            .spawn(move || {
                read_output(
                    reader,
                    &reader_shared,
                    &replies,
                    #[cfg(any(unix, windows))]
                    late.as_deref(),
                    lumen_core::jobs::notify_completion,
                );
            }) {
            Ok(handle) => handle,
            Err(err) => {
                abort_spawn(child.as_mut());
                shared.closing.store(true, Ordering::Release);
                drop(input);
                let _ = lumen_core::jobs::join_within(writer_thread, WRITER_JOIN_LIMIT);
                return Err(format!("pty reader thread failed: {err}"));
            }
        };
        Ok(Self {
            shared,
            master,
            remote,
            #[cfg(any(unix, windows))]
            deferred,
            input: Some(input),
            child,
            reader: Some(reader_thread),
            writer: Some(writer_thread),
            rows,
            cols,
            seen: 0,
            exited: false,
            exit: None,
            reaped_at: None,
            last_output: Instant::now(),
            killed: false,
            foreground_ready: AtomicBool::new(false),
            predict: predict::Predictor::default(),
        })
    }

    /// True when a deferred session found nothing to run or join.
    pub fn failed_to_start(&self) -> bool {
        #[cfg(any(unix, windows))]
        return self.deferred.as_ref().is_some_and(|slot| slot.failed());
        #[cfg(not(any(unix, windows)))]
        false
    }

    /// Further detached daemon sessions of the pane this one found, once.
    pub fn take_siblings(&mut self) -> Vec<String> {
        #[cfg(any(unix, windows))]
        return self
            .deferred
            .as_ref()
            .map(|slot| slot.siblings())
            .unwrap_or_default();
        #[cfg(not(any(unix, windows)))]
        Vec::new()
    }

    /// Whether the shell has exited; this reaps it, which frees its pid.
    pub(super) fn reap(&mut self) -> bool {
        if self.exit.is_none()
            && let Ok(Some(status)) = self.child.try_wait()
        {
            self.exit = Some(ExitInfo {
                code: status.exit_code(),
                signal: status.signal().map(str::to_owned),
            });
            self.reaped_at = Some(Instant::now());
        }
        self.exit.is_some()
    }
}

/// The PTY reader thread: feed the screen model until the PTY closes. `wake` is called after
/// every chunk and at the end, so the window draws without waiting for its next poll.
fn read_output(
    mut reader: impl Read,
    shared: &Shared,
    replies: &Sender<Vec<u8>>,
    #[cfg(any(unix, windows))] late: Option<&deferred::Slot>,
    wake: impl Fn(),
) {
    // Where the answers to queries go while a daemon's screen model gives them.
    #[cfg(any(unix, windows))]
    let sink = mpsc::channel::<Vec<u8>>().0;
    let mut buffer = vec![0u8; READ_CHUNK];
    let mut cwd_scanner = cwd::CwdScanner::new();
    loop {
        match reader.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => {
                #[cfg(any(unix, windows))]
                if let Some(slot) = late {
                    let (title, cwd) = slot.meta();
                    if let Some(title) = title {
                        *lock(&shared.title) = Some(title);
                    }
                    if let Some(cwd) = cwd {
                        *lock(&shared.cwd) = Some(cwd);
                    }
                }
                #[cfg(any(unix, windows))]
                let replies = if late.is_some_and(|slot| slot.is_remote.load(Ordering::Acquire)) {
                    &sink
                } else {
                    replies
                };
                if let Some(path) = cwd_scanner.feed(&buffer[..n]) {
                    *lock(&shared.cwd) = Some(path);
                }
                // The tap is read under the emulator lock: a client attaching after it has
                // these bytes in its replay and must not get them again.
                let tap = {
                    let mut emu = shared.emu.lock();
                    emu.feed(&buffer[..n]);
                    shared.handle_events(&mut emu, replies);
                    lock(&shared.tap).clone()
                };
                shared.changed();
                wake();
                // Waits while the client is behind, so the kernel holds the program back
                // instead of the queue growing. Outside the lock, which the consumer's side
                // takes. Fails only after the client left.
                if let Some(tap) = tap {
                    let _ = tap.send(buffer[..n].to_vec());
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
    shared.eof.store(true, Ordering::Release);
    shared.changed();
    wake();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    #[test]
    fn one_byte_from_the_pty_wakes_the_window() {
        let config = TerminalConfig::default();
        let shared = Shared {
            emu: FairMutex::new(Emulator::new_with_scrollback(2, 10, config.scrollback)),
            generation: AtomicU64::new(1),
            eof: AtomicBool::new(false),
            title: Mutex::new(None),
            cwd: Mutex::new(None),
            tap: Mutex::new(None),
            clipboard: Mutex::new(Vec::new()),
            bells: AtomicU32::new(0),
            colors: Mutex::new(DefaultColors::DARK),
            palette: Mutex::new(config.palette.colors()),
            closing: AtomicBool::new(false),
        };
        let replies = mpsc::channel::<Vec<u8>>().0;
        let wakes = AtomicUsize::new(0);
        let seen_at_wake = AtomicU64::new(0);
        read_output(
            std::io::Cursor::new(*b"a"),
            &shared,
            &replies,
            #[cfg(any(unix, windows))]
            None,
            || {
                if wakes.fetch_add(1, Ordering::SeqCst) == 0 {
                    seen_at_wake.store(shared.generation.load(Ordering::Acquire), Ordering::SeqCst);
                }
            },
        );
        assert_eq!(wakes.load(Ordering::SeqCst), 2, "the byte, then the end");
        assert_eq!(
            seen_at_wake.load(Ordering::SeqCst),
            2,
            "queued before the wake"
        );
    }
}
