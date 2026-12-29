//! Listing, choosing and booting devices.

use super::*;

impl Emulators {
    pub(super) fn list_ios(&self) -> Result<Vec<Device>, EmulatorError> {
        let out = self.simctl(&ios::list_args(), LIST_TIMEOUT)?;
        if !out.ok() {
            let message = out.message();
            let lower = message.to_ascii_lowercase();
            return Err(
                if lower.contains("unable to find utility")
                    || lower.contains("not a developer tool")
                {
                    simctl_missing(&message)
                } else {
                    EmulatorError::failed(format!("xcrun simctl list failed: {message}"))
                },
            );
        }
        ios::parse_devices(&out.stdout)
    }

    pub(super) fn list_android(&self) -> Result<Vec<Device>, EmulatorError> {
        let Some(sdk) = &self.sdk else {
            return Ok(Vec::new());
        };
        let out = self.adb_run(&["devices".to_owned(), "-l".to_owned()], LIST_TIMEOUT)?;
        ensure_ok(&out, "adb devices")
            .map_err(|err| EmulatorError::new("emulator_unavailable", err.message))?;
        let running = android::parse_adb_devices(&out.stdout);
        let mut names: Vec<(String, String)> = Vec::new();
        for device in running
            .iter()
            .filter(|d| d.state == "device" && d.is_emulator())
        {
            let args = vec![
                "-s".to_owned(),
                device.serial.clone(),
                "emu".to_owned(),
                "avd".to_owned(),
                "name".to_owned(),
            ];
            if let Ok(reply) = self.adb_run(&args, TOOL_TIMEOUT)
                && let Some(name) = android::first_status_free_line(&reply.stdout)
            {
                names.push((device.serial.clone(), name));
            }
        }
        let avds = match &sdk.emulator {
            Some(emulator) => self
                .run(emulator, &["-list-avds".to_owned()], LIST_TIMEOUT)
                .map(|out| android::parse_avd_list(&out.stdout))
                .unwrap_or_default(),
            None => Vec::new(),
        };
        Ok(android::merge_devices(&running, &names, &avds))
    }

    /// Every simulator, device and AVD. A toolchain that fails is skipped while the other one has
    /// results; the error is returned only when nothing can be listed.
    ///
    /// # Errors
    /// `emulator_disabled`, or the first toolchain error when no device could be listed.
    pub fn devices(&self) -> Result<Vec<Device>, EmulatorError> {
        self.ensure_enabled()?;
        let mut devices = Vec::new();
        let mut first_error = None;
        if self.os == "macos" {
            match self.list_ios() {
                Ok(list) => devices.extend(list),
                Err(err) => first_error = Some(err),
            }
        }
        match self.list_android() {
            Ok(list) => devices.extend(list),
            Err(err) => {
                first_error.get_or_insert(err);
            }
        }
        match (devices.is_empty(), first_error) {
            (true, Some(err)) => Err(err),
            _ => Ok(devices),
        }
    }

    /// What the settings pane shows. Starts no tool while the emulator is turned off.
    #[must_use]
    pub fn availability(&self) -> Availability {
        if !self.settings.enabled {
            return Availability {
                available: false,
                devices: Vec::new(),
                issue: Some(Issue::Disabled),
                detail: String::new(),
                sdk_path: None,
            };
        }
        let mut devices = Vec::new();
        let mut issue = None;
        let mut detail = String::new();
        if self.os == "macos" {
            match self.list_ios() {
                Ok(list) if list.is_empty() => issue = Some(Issue::NoIosSimulators),
                Ok(list) => devices.extend(list),
                Err(err) => {
                    detail = err.message.clone();
                    issue = Some(Issue::SimctlUnavailable);
                }
            }
        }
        let sdk_path = self.sdk.as_ref().map(|sdk| {
            sdk.root.as_ref().map_or_else(
                || sdk.adb.clone(),
                |root| root.to_string_lossy().into_owned(),
            )
        });
        match self.list_android() {
            Ok(list) if list.is_empty() => {
                if self.sdk.is_none() {
                    issue.get_or_insert(Issue::AndroidSdkMissing);
                } else {
                    issue.get_or_insert(Issue::NoAndroidDevices);
                }
            }
            Ok(list) => devices.extend(list),
            Err(err) => {
                if detail.is_empty() {
                    detail = err.message;
                }
                issue.get_or_insert(Issue::AdbUnavailable);
            }
        }
        let available = !devices.is_empty();
        Availability {
            available,
            devices,
            issue: if available { None } else { issue },
            detail,
            sdk_path,
        }
    }

    /// The sessions attached to `worktree`, or to every worktree when it is `None`.
    #[must_use]
    pub fn sessions(&self, worktree: Option<&str>) -> Vec<(String, Session)> {
        let state = StateFile::load(&self.data_dir);
        state
            .sessions
            .into_iter()
            .filter(|(key, _)| worktree.is_none_or(|wanted| wanted == key))
            .collect()
    }

    pub(super) fn pick_named(devices: &[Device], wanted: &str) -> Result<Device, EmulatorError> {
        let lower = wanted.to_lowercase();
        let by = |pred: &dyn Fn(&Device) -> bool| -> Vec<&Device> {
            devices.iter().filter(|d| pred(d)).collect()
        };
        let exact = by(&|d| d.id == wanted || d.name.to_lowercase() == lower);
        // A name can match a booted device and its stopped twin; prefer the running one.
        let pick = |list: Vec<&Device>| -> Option<Device> {
            list.iter()
                .find(|d| d.state == DeviceState::Booted)
                .or_else(|| list.first())
                .map(|d| (*d).clone())
        };
        if let Some(found) = pick(exact) {
            return Ok(found);
        }
        let partial = by(&|d| d.name.to_lowercase().contains(&lower));
        let names: Vec<&str> = partial.iter().map(|d| d.name.as_str()).collect();
        let distinct = {
            let mut sorted = names.clone();
            sorted.sort_unstable();
            sorted.dedup();
            sorted.len()
        };
        if distinct == 1
            && let Some(found) = pick(partial)
        {
            return Ok(found);
        }
        let hint = if distinct > 1 {
            format!(" It matches several devices: {}.", names.join(", "))
        } else {
            String::new()
        };
        Err(EmulatorError::new(
            "emulator_device_not_found",
            format!("No emulator device matches \"{wanted}\". Run `lumen emulator devices`.{hint}"),
        ))
    }

    /// The device an attach without a name picks: the worktree's current one while it still
    /// runs, then the opening mode (last used, ask, specific), then a running iPhone, any
    /// running device, an available iPhone, any device.
    pub(super) fn choose_default(
        &self,
        devices: &[Device],
        worktree: &str,
        state: &StateFile,
    ) -> Result<Device, EmulatorError> {
        if let Some(current) = state.session(worktree)
            && let Some(device) = devices
                .iter()
                .find(|d| d.id == current.device && d.state == DeviceState::Booted)
        {
            return Ok(device.clone());
        }
        match self.settings.opening {
            OpeningMode::Ask => {
                let names: Vec<String> = devices.iter().map(|d| d.name.clone()).collect();
                return Err(EmulatorError::new(
                    "emulator_selection_required",
                    format!(
                        "Opening is set to \"Ask every time\": name a device with `lumen emulator attach <device>`. Devices: {}.",
                        if names.is_empty() {
                            "none found".to_owned()
                        } else {
                            names.join(", ")
                        }
                    ),
                ));
            }
            OpeningMode::Specific => {
                if self.settings.default_device.trim().is_empty() {
                    return Err(EmulatorError::new(
                        "emulator_selection_required",
                        "Opening is set to \"Specific device\" but none is chosen. Pick one in Settings > Mobile.",
                    ));
                }
                return Self::pick_named(devices, self.settings.default_device.trim());
            }
            OpeningMode::LastUsed => {
                if let Some(recent) = state.recent.iter().find_map(|recent| {
                    devices.iter().find(|d| {
                        d.available
                            && d.backend == recent.backend
                            && (d.id == recent.id || d.name == recent.id)
                    })
                }) {
                    return Ok(recent.clone());
                }
            }
        }
        let is_iphone = |d: &Device| d.backend == Backend::Ios && d.name.contains("iPhone");
        let available: Vec<&Device> = devices.iter().filter(|d| d.available).collect();
        let booted: Vec<&Device> = available
            .iter()
            .copied()
            .filter(|d| d.state == DeviceState::Booted)
            .collect();
        booted
            .iter()
            .copied()
            .find(|d| is_iphone(d))
            .or_else(|| booted.first().copied())
            .or_else(|| available.iter().copied().find(|d| is_iphone(d)))
            .or_else(|| available.first().copied())
            .cloned()
            .ok_or_else(|| {
                EmulatorError::new(
                    "emulator_device_not_found",
                    "No emulator devices found. Create a simulator in Xcode or an AVD in Android Studio.",
                )
            })
    }

    /// Make a device the active one for `worktree`, starting it when it is not running.
    ///
    /// # Errors
    /// Disabled, device not found, boot failure or boot timeout.
    pub fn attach(
        &self,
        device: Option<&str>,
        worktree: &str,
        focus: bool,
    ) -> Result<Session, EmulatorError> {
        self.ensure_enabled()?;
        let devices = self.devices()?;
        let mut state = StateFile::load(&self.data_dir);
        let chosen = match device.map(str::trim).filter(|d| !d.is_empty()) {
            Some(wanted) => Self::pick_named(&devices, wanted)?,
            None => self.choose_default(&devices, worktree, &state)?,
        };
        if !chosen.available {
            return Err(EmulatorError::new(
                "emulator_device_not_found",
                format!("{} is not available on this Mac.", chosen.name),
            ));
        }
        let live = match chosen.backend {
            Backend::Ios => self.boot_ios(&chosen)?,
            Backend::Android => self.boot_android(&chosen)?,
        };
        if focus && live.backend == Backend::Ios {
            // Brings the Simulator window forward on this device.
            let args = [
                "-a".to_owned(),
                "Simulator".to_owned(),
                "--args".to_owned(),
                "-CurrentDeviceUDID".to_owned(),
                live.id.clone(),
            ];
            let _ = self.run("open", &args, TOOL_TIMEOUT);
        }
        let session = Session {
            backend: live.backend,
            device: live.id.clone(),
            name: live.name.clone(),
        };
        state.set_session(worktree, session.clone());
        state.remember(Recent {
            backend: live.backend,
            id: if live.backend == Backend::Android && live.id.starts_with("emulator-") {
                live.name.clone()
            } else {
                live.id.clone()
            },
            name: live.name.clone(),
        });
        state.save(&self.data_dir).map_err(EmulatorError::failed)?;
        Ok(session)
    }

    pub(super) fn boot_ios(&self, device: &Device) -> Result<Live, EmulatorError> {
        if device.state != DeviceState::Booted {
            // `bootstatus -b` boots the device when needed and waits until it has finished.
            let args = ["simctl", "bootstatus", device.id.as_str(), "-b"].map(str::to_owned);
            let out = self.simctl(&args, self.ios_boot_timeout)?;
            if out.timed_out {
                return Err(EmulatorError::new(
                    "emulator_helper_failed",
                    format!("{} did not finish booting in time.", device.name),
                ));
            }
            if !out.ok() && !out.message().to_ascii_lowercase().contains("booted") {
                return Err(EmulatorError::failed(format!(
                    "Could not boot {}: {}",
                    device.name,
                    out.message()
                )));
            }
        }
        Ok(Live {
            backend: Backend::Ios,
            id: device.id.clone(),
            name: device.name.clone(),
        })
    }

    pub(super) fn adb_devices(&self) -> Result<Vec<AdbDevice>, EmulatorError> {
        let out = self.adb_run(&["devices".to_owned(), "-l".to_owned()], LIST_TIMEOUT)?;
        ensure_ok(&out, "adb devices")?;
        Ok(android::parse_adb_devices(&out.stdout))
    }

    pub(super) fn avd_name(&self, serial: &str) -> Option<String> {
        let args = ["-s", serial, "emu", "avd", "name"].map(str::to_owned);
        self.adb_run(&args, TOOL_TIMEOUT)
            .ok()
            .and_then(|out| android::first_status_free_line(&out.stdout))
    }

    pub(super) fn boot_completed(&self, serial: &str) -> bool {
        let args = android::shell(serial, &["getprop", "sys.boot_completed"]);
        self.adb_run(&args, TOOL_TIMEOUT)
            .is_ok_and(|out| out.stdout.trim() == "1")
    }

    pub(super) fn boot_android(&self, device: &Device) -> Result<Live, EmulatorError> {
        if device.state == DeviceState::Booted {
            return Ok(Live {
                backend: Backend::Android,
                id: device.id.clone(),
                name: device.name.clone(),
            });
        }
        let emulator = self
            .sdk
            .as_ref()
            .and_then(|sdk| sdk.emulator.clone())
            .ok_or_else(|| {
                EmulatorError::new(
                    "emulator_unavailable",
                    "The SDK emulator package is not installed, so an AVD cannot be started.",
                )
            })?;
        let known: Vec<String> = self.adb_devices()?.into_iter().map(|d| d.serial).collect();
        self.runner
            .spawn_detached(&emulator, &["-avd".to_owned(), device.id.clone()])
            .map_err(|err| {
                EmulatorError::failed(format!("Could not start {}: {err}", device.name))
            })?;
        let deadline = Instant::now() + self.avd_boot_timeout;
        while Instant::now() < deadline {
            for fresh in self
                .adb_devices()?
                .into_iter()
                .filter(|d| d.is_emulator() && d.state == "device" && !known.contains(&d.serial))
            {
                if self.avd_name(&fresh.serial).as_deref() == Some(device.id.as_str())
                    && self.boot_completed(&fresh.serial)
                {
                    return Ok(Live {
                        backend: Backend::Android,
                        id: fresh.serial,
                        name: device.name.clone(),
                    });
                }
            }
            std::thread::sleep(self.boot_poll);
        }
        Err(EmulatorError::new(
            "emulator_helper_failed",
            format!("{} did not finish booting in time.", device.name),
        ))
    }

    pub(super) fn live_devices(&self) -> Result<Vec<Device>, EmulatorError> {
        Ok(self
            .devices()?
            .into_iter()
            .filter(|d| d.state == DeviceState::Booted)
            .collect())
    }

    pub(super) fn resolve(&self, target: &Target<'_>) -> Result<Live, EmulatorError> {
        self.ensure_enabled()?;
        let running = self.live_devices()?;
        let state = StateFile::load(&self.data_dir);
        let wanted = match target.device.map(str::trim).filter(|d| !d.is_empty()) {
            Some(wanted) => wanted.to_owned(),
            None => match state.session(target.worktree) {
                Some(session) => session.device.clone(),
                None => {
                    return Err(EmulatorError::new(
                        "emulator_no_active",
                        "No emulator is attached to this worktree. Run `lumen emulator attach <device>` first.",
                    ));
                }
            },
        };
        let found = running
            .iter()
            .find(|d| d.id == wanted || d.name.eq_ignore_ascii_case(&wanted))
            .ok_or_else(|| {
                EmulatorError::new(
                    "emulator_device_not_found",
                    format!("\"{wanted}\" is not running. Run `lumen emulator attach {wanted}`."),
                )
            })?;
        Ok(Live {
            backend: found.backend,
            id: found.id.clone(),
            name: found.name.clone(),
        })
    }

    pub(super) fn screen_size(&self, serial: &str) -> Result<(u32, u32), EmulatorError> {
        let out = self.adb_run(&android::shell(serial, &["wm", "size"]), TOOL_TIMEOUT)?;
        ensure_ok(&out, "adb wm size")?;
        android::parse_wm_size(&out.stdout)
            .ok_or_else(|| EmulatorError::failed("Could not read the device screen size."))
    }

    pub(super) fn shell_ok(
        &self,
        serial: &str,
        command: &[&str],
        what: &str,
    ) -> Result<(), EmulatorError> {
        let out = self.adb_run(&android::shell(serial, command), TOOL_TIMEOUT)?;
        ensure_ok(&out, what)
    }
}
