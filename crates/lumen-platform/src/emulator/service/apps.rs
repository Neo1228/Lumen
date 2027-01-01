//! Commands, installs, launches, permissions and logs.

use super::*;

impl Emulators {
    /// Run a raw command: `adb shell <command>` on Android, an allow-listed `simctl` verb on iOS.
    ///
    /// # Errors
    /// No target, a refused iOS verb, or a failure of the tool.
    pub fn exec(&self, target: &Target<'_>, command: &str) -> Result<String, EmulatorError> {
        let live = self.resolve(target)?;
        let command = command.trim();
        if command.is_empty() {
            return Err(EmulatorError::failed("exec needs a command"));
        }
        match live.backend {
            Backend::Android => {
                let out = self.adb_run(&android::shell(&live.id, &[command]), TOOL_TIMEOUT)?;
                ensure_ok(&out, "adb exec")?;
                Ok(out.stdout)
            }
            Backend::Ios => {
                let words = ios::split_words(command)?;
                let args = ios::exec_args(&live.id, &words)?;
                let out = self.simctl(&args, TOOL_TIMEOUT)?;
                ensure_ok(&out, "simctl")?;
                Ok(out.stdout)
            }
        }
    }

    /// Forget the attached session. The device keeps running; use [`Self::shutdown`] to stop it.
    ///
    /// # Errors
    /// Disabled, or nothing attached.
    pub fn kill(&self, target: &Target<'_>) -> Result<Session, EmulatorError> {
        self.ensure_enabled()?;
        let mut state = StateFile::load(&self.data_dir);
        let session = match target.device.map(str::trim).filter(|d| !d.is_empty()) {
            Some(wanted) => state
                .sessions
                .values()
                .find(|s| s.device == wanted || s.name.eq_ignore_ascii_case(wanted))
                .cloned(),
            None => state.session(target.worktree).cloned(),
        }
        .ok_or_else(|| {
            EmulatorError::new("emulator_no_active", "No emulator is attached to stop.")
        })?;
        state.drop_device(&session.device);
        state.save(&self.data_dir).map_err(EmulatorError::failed)?;
        Ok(session)
    }

    /// Shut the device down and forget the sessions that used it.
    ///
    /// # Errors
    /// No target or a failure of `simctl shutdown` / `adb emu kill`.
    pub fn shutdown(&self, target: &Target<'_>) -> Result<Session, EmulatorError> {
        let live = self.resolve(target)?;
        match live.backend {
            Backend::Ios => {
                let args = ["simctl", "shutdown", live.id.as_str()].map(str::to_owned);
                let out = self.simctl(&args, TOOL_TIMEOUT)?;
                let message = out.message().to_ascii_lowercase();
                if !out.ok() && !message.contains("current state: shutdown") {
                    ensure_ok(&out, "simctl shutdown")?;
                }
            }
            Backend::Android => {
                let args = ["-s", live.id.as_str(), "emu", "kill"].map(str::to_owned);
                let out = self.adb_run(&args, TOOL_TIMEOUT)?;
                ensure_ok(&out, "adb emu kill")?;
            }
        }
        let mut state = StateFile::load(&self.data_dir);
        state.drop_device(&live.id);
        state.save(&self.data_dir).map_err(EmulatorError::failed)?;
        Ok(Session {
            backend: live.backend,
            device: live.id,
            name: live.name,
        })
    }

    /// Install an APK (Android) or a simulator `.app` bundle (iOS).
    ///
    /// # Errors
    /// No target, a missing file, or a failed install.
    pub fn install(
        &self,
        target: &Target<'_>,
        path: &str,
        reinstall: bool,
    ) -> Result<(), EmulatorError> {
        let live = self.resolve(target)?;
        if !Path::new(path).exists() {
            return Err(EmulatorError::failed(format!("{path} does not exist.")));
        }
        match live.backend {
            Backend::Android => {
                let mut args = vec!["-s".to_owned(), live.id, "install".to_owned()];
                if reinstall {
                    args.push("-r".to_owned());
                }
                args.push(path.to_owned());
                let out = self.adb_run(&args, INSTALL_TIMEOUT)?;
                ensure_ok(&out, "adb install")?;
                // `adb install` may report `Failure [...]` and still exit with 0.
                let text = format!("{}{}", out.stdout, out.stderr);
                if text.contains("Failure") || text.contains("Error") {
                    return Err(EmulatorError::failed(format!(
                        "adb install failed: {}",
                        text.trim()
                    )));
                }
                Ok(())
            }
            Backend::Ios => {
                let args = ["simctl", "install", live.id.as_str(), path].map(str::to_owned);
                let out = self.simctl(&args, INSTALL_TIMEOUT)?;
                ensure_ok(&out, "simctl install")
            }
        }
    }

    /// Launch an app by Android package (and activity) or iOS bundle identifier.
    ///
    /// # Errors
    /// No target, a bad identifier, or a failed launch.
    pub fn launch(
        &self,
        target: &Target<'_>,
        package: &str,
        activity: Option<&str>,
    ) -> Result<(), EmulatorError> {
        let live = self.resolve(target)?;
        if !android::valid_identifier(package) {
            return Err(EmulatorError::failed(
                "The package name has characters a package cannot have.",
            ));
        }
        match live.backend {
            Backend::Android => {
                let args = match activity.map(str::trim).filter(|a| !a.is_empty()) {
                    Some(activity) => {
                        if !android::valid_identifier(&activity.replace('$', "")) {
                            return Err(EmulatorError::failed(
                                "The activity name has characters an activity cannot have.",
                            ));
                        }
                        android::start_activity_args(
                            &live.id,
                            &format!("{package}/{activity}"),
                            false,
                        )
                    }
                    None => {
                        let query = self.adb_run(
                            &android::launcher_query_args(&live.id, package),
                            Duration::from_secs(10),
                        );
                        match query
                            .ok()
                            .and_then(|out| android::parse_launcher_activity(&out.stdout, package))
                        {
                            Some(component) => {
                                android::start_activity_args(&live.id, &component, true)
                            }
                            None => android::monkey_args(&live.id, package),
                        }
                    }
                };
                let out = self.adb_run(&args, TOOL_TIMEOUT)?;
                ensure_clean(&out, "adb launch")
            }
            Backend::Ios => {
                if activity.is_some_and(|a| !a.trim().is_empty()) {
                    return Err(EmulatorError::unsupported(
                        "--activity is an Android option.",
                    ));
                }
                let args = ["simctl", "launch", live.id.as_str(), package].map(str::to_owned);
                let out = self.simctl(&args, TOOL_TIMEOUT)?;
                ensure_ok(&out, "simctl launch")
            }
        }
    }

    /// Grant or revoke a runtime permission, or reset them all. On iOS `permission` is a
    /// `simctl privacy` service (`photos`, `location`, …) and `package` the bundle identifier.
    ///
    /// # Errors
    /// No target, a missing argument, or a failure of `pm` / `simctl privacy`.
    pub fn permissions(
        &self,
        target: &Target<'_>,
        op: PermissionOp,
        package: Option<&str>,
        permission: Option<&str>,
    ) -> Result<(), EmulatorError> {
        let live = self.resolve(target)?;
        match live.backend {
            Backend::Android => {
                if op == PermissionOp::Reset {
                    // `reset-permissions` always covers every app and takes no package name.
                    return self.shell_ok(&live.id, &["pm", "reset-permissions"], "adb permission");
                }
                let (Some(package), Some(permission)) = (package, permission) else {
                    return Err(EmulatorError::failed(
                        "grant and revoke need a package and a permission.",
                    ));
                };
                if !android::valid_identifier(package) || !android::valid_identifier(permission) {
                    return Err(EmulatorError::failed(
                        "The package or permission name has characters it cannot have.",
                    ));
                }
                self.shell_ok(
                    &live.id,
                    &["pm", op.word(), package, permission],
                    "adb permission",
                )
            }
            Backend::Ios => {
                let service = permission.unwrap_or("all");
                if !ios::is_privacy_service(service) {
                    return Err(EmulatorError::failed(format!(
                        "`{service}` is not a simctl privacy service."
                    )));
                }
                let mut args = ["simctl", "privacy", live.id.as_str(), op.word(), service]
                    .map(str::to_owned)
                    .to_vec();
                if let Some(bundle) = package {
                    args.push(bundle.to_owned());
                } else if op != PermissionOp::Reset {
                    return Err(EmulatorError::failed(
                        "grant and revoke need an app bundle identifier.",
                    ));
                }
                let out = self.simctl(&args, TOOL_TIMEOUT)?;
                ensure_ok(&out, "simctl privacy")
            }
        }
    }

    /// The accessibility tree (Android `uiautomator`), frames normalised to 0..1.
    ///
    /// # Errors
    /// No target, iOS, or a failed dump.
    pub fn ax(&self, target: &Target<'_>) -> Result<Value, EmulatorError> {
        let live = self.resolve(target)?;
        if live.backend == Backend::Ios {
            return Err(ios::unsupported_input("The accessibility tree"));
        }
        let dump = android::shell(&live.id, &["uiautomator", "dump", UIAUTOMATOR_DUMP]);
        ensure_clean(&self.adb_run(&dump, TOOL_TIMEOUT)?, "uiautomator dump")?;
        let read = self.adb_run(
            &android::shell(&live.id, &["cat", UIAUTOMATOR_DUMP]),
            TOOL_TIMEOUT,
        )?;
        ensure_ok(&read, "read ui dump")?;
        let size = self.screen_size(&live.id).ok();
        Ok(super::super::tree::parse_ui_dump(&read.stdout, size))
    }

    /// A one-shot logcat dump (Android), newest `lines` lines.
    ///
    /// # Errors
    /// No target, iOS, or a failed dump.
    pub fn logcat(
        &self,
        target: &Target<'_>,
        lines: Option<u32>,
    ) -> Result<Vec<Value>, EmulatorError> {
        let live = self.resolve(target)?;
        if live.backend == Backend::Ios {
            return Err(ios::unsupported_input("Logcat"));
        }
        let out = self.adb_run(&android::logcat_args(&live.id, lines), TOOL_TIMEOUT)?;
        ensure_ok(&out, "adb logcat")?;
        Ok(out
            .stdout
            .lines()
            .filter(|line| !line.trim().is_empty())
            .map(android::parse_logcat_line)
            .collect())
    }

    /// JSON of the session rows `lumen emulator list` prints.
    #[must_use]
    pub fn sessions_json(&self, worktree: Option<&str>) -> Value {
        Value::Array(
            self.sessions(worktree)
                .into_iter()
                .map(|(key, session)| {
                    json!({
                        "worktree": key,
                        "backend": session.backend,
                        "deviceUdid": session.device,
                        "name": session.name,
                    })
                })
                .collect(),
        )
    }
}
