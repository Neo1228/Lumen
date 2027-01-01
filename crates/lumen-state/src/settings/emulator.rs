//! Mobile emulator in Settings: the availability probe, the opening mode and the default device.
//!
//! The probe runs `xcrun simctl` and `adb`, which can take seconds (adb may start its server), so
//! it runs on a worker thread and only while the emulator is turned on. The settings the CLI needs
//! (enabled, opening mode, default device) are mirrored to `emulator-settings.json` whenever the
//! preferences change, see [`crate::pane_prefs::PanePrefs::sync_emulator_settings`].

use std::sync::mpsc::{self, Receiver, TryRecvError};

use lumen_platform::emulator::{Availability, Backend, Device, DeviceState, Emulators, Issue};

use crate::State;

/// The last availability answer and the probe in flight.
#[derive(Debug, Default)]
pub(crate) struct EmulatorUi {
    result: Option<Availability>,
    pending: Option<Receiver<Availability>>,
}

/// How the availability row reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EmulatorStatus {
    Disabled,
    Checking,
    Ready,
    NeedsSetup,
}

impl State {
    /// Where the emulator probe stands.
    #[must_use]
    pub(crate) fn emulator_status(&self) -> EmulatorStatus {
        let ui = &self.app.settings_ui.emulator;
        if !self.pane_prefs().mobile_emulator_enabled {
            EmulatorStatus::Disabled
        } else if ui.pending.is_some() || ui.result.is_none() {
            EmulatorStatus::Checking
        } else if ui.result.as_ref().is_some_and(|a| a.available) {
            EmulatorStatus::Ready
        } else {
            EmulatorStatus::NeedsSetup
        }
    }

    /// Devices the last probe found.
    #[must_use]
    pub fn emulator_devices(&self) -> &[Device] {
        self.app
            .settings_ui
            .emulator
            .result
            .as_ref()
            .map_or(&[][..], |a| a.devices.as_slice())
    }

    /// The devices the Default device select offers: a label and whether it is the saved choice.
    #[must_use]
    pub fn emulator_device_choices(&self) -> Vec<(String, bool)> {
        let stored = self.pane_prefs().mobile_emulator_device.as_str();
        self.emulator_devices()
            .iter()
            .map(|device| {
                (
                    format!("{} · {}", device.name, device.detail),
                    !stored.is_empty() && (device.id == stored || device.name == stored),
                )
            })
            .collect()
    }

    /// The localised sentence under the Availability title.
    #[must_use]
    pub fn emulator_status_text(&self) -> String {
        use lumen_i18n::{Arg, tr, tr_args};
        match self.emulator_status() {
            EmulatorStatus::Disabled => tr("settings_b.emulator.status_off"),
            EmulatorStatus::Checking => tr("settings_b.emulator.checking"),
            EmulatorStatus::Ready => {
                let n = self.emulator_devices().len();
                tr_args(
                    if n == 1 {
                        "settings_b.emulator.devices_one"
                    } else {
                        "settings_b.emulator.devices_many"
                    },
                    &[("n", Arg::Usize(n))],
                )
            }
            EmulatorStatus::NeedsSetup => {
                let issue = self
                    .app
                    .settings_ui
                    .emulator
                    .result
                    .as_ref()
                    .and_then(|a| a.issue);
                tr(match issue {
                    Some(Issue::SimctlUnavailable) => "settings_b.emulator.issue_simctl",
                    Some(Issue::NoIosSimulators) => "settings_b.emulator.issue_no_ios",
                    Some(Issue::AndroidSdkMissing) => "settings_b.emulator.issue_sdk",
                    Some(Issue::AdbUnavailable) => "settings_b.emulator.issue_adb",
                    Some(Issue::NoAndroidDevices) => "settings_b.emulator.issue_no_android",
                    Some(Issue::Disabled) | None => "settings_b.emulator.status_off",
                })
            }
        }
    }

    /// Probe the toolchains again on a worker. Does nothing while a probe runs or the emulator is
    /// turned off (a disabled emulator must not start `adb`).
    pub fn emulator_refresh(&mut self) {
        if !self.pane_prefs().mobile_emulator_enabled
            || self.app.settings_ui.emulator.pending.is_some()
        {
            return;
        }
        // Tests never run the host's toolchains: `adb` leaves a server behind that outlives the
        // test. They get the scene answer unless they supply their own service.
        let host_probe_in_test = cfg!(any(test, feature = "test-support"))
            && self.preview.emulator_screen.service.is_none();
        if self.host.scene_fixed || host_probe_in_test {
            self.app.settings_ui.emulator.result = Some(scene_availability());
            return;
        }
        let dir = self.host.data_dir.clone();
        let service = self.preview.emulator_screen.service.clone();
        // Unbounded: one probe result.
        let (tx, rx) = mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("emulator-probe".to_owned())
            .spawn(lumen_i18n::inherit(move || {
                let _ = tx.send(service.map_or_else(
                    || Emulators::new(&dir).availability(),
                    |service| service.availability(),
                ));
            }));
        if spawned.is_ok() {
            self.app.settings_ui.emulator.pending = Some(rx);
        }
    }

    /// True while a toolchain probe runs on its worker.
    pub(crate) fn emulator_probe_pending(&self) -> bool {
        self.app.settings_ui.emulator.pending.is_some()
    }

    /// Take a finished probe. True when the pane needs a repaint.
    pub(crate) fn poll_emulator(&mut self) -> bool {
        let Some(rx) = self.app.settings_ui.emulator.pending.as_ref() else {
            return false;
        };
        match rx.try_recv() {
            Ok(result) => {
                self.app.settings_ui.emulator.result = Some(result);
                self.app.settings_ui.emulator.pending = None;
                true
            }
            Err(TryRecvError::Empty) => false,
            Err(TryRecvError::Disconnected) => {
                self.app.settings_ui.emulator.pending = None;
                true
            }
        }
    }

    /// Choose the default device by its position in [`Self::emulator_devices`].
    pub fn set_mobile_emulator_device(&mut self, index: u8) {
        let Some(device) = self.emulator_devices().get(usize::from(index)).cloned() else {
            return;
        };
        // An AVD is addressed by name (its adb serial changes every boot); a simulator by UDID.
        let stored = match device.backend {
            Backend::Ios => device.id,
            Backend::Android => device.name,
        };
        self.set_mobile_emulator_default_device(&stored);
    }

    /// Entering the Mobile pane: probe once.
    pub(crate) fn emulator_enter_pane(&mut self) {
        if self.app.settings_ui.emulator.result.is_none() {
            self.emulator_refresh();
        }
    }
}

/// What scenes show instead of probing the host's toolchains.
fn scene_availability() -> Availability {
    let device = |backend, id: &str, name: &str, detail: &str| Device {
        backend,
        id: id.to_owned(),
        name: name.to_owned(),
        state: DeviceState::Shutdown,
        detail: detail.to_owned(),
        available: true,
    };
    Availability {
        available: true,
        devices: vec![
            device(Backend::Ios, "5C1D0A7E", "iPhone 16", "iOS 18.0"),
            device(Backend::Android, "Pixel_9", "Pixel_9", "avd"),
        ],
        issue: None,
        detail: String::new(),
        sdk_path: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_common::testutil::TestDir;

    #[test]
    fn disabled_emulator_probes_nothing_and_reads_off() {
        let dir = TestDir::new("state-emulator-off");
        let mut state =
            State::headless_with_data_dir(dir.to_path_buf(), crate::HeadlessRun::STORED);
        state.set_mobile_emulator_enabled(false);
        assert_eq!(state.emulator_status(), EmulatorStatus::Disabled);
        state.emulator_refresh();
        assert!(
            state.app.settings_ui.emulator.pending.is_none(),
            "no worker while off"
        );
        assert!(!state.poll_emulator());
    }

    #[test]
    fn settings_reach_the_cli_through_the_data_dir() {
        use lumen_platform::emulator::{EmulatorSettings, OpeningMode};
        let dir = TestDir::new("state-emulator-sync");
        let mut state =
            State::headless_with_data_dir(dir.to_path_buf(), crate::HeadlessRun::STORED);
        state.set_mobile_emulator_enabled(false);
        assert!(!EmulatorSettings::load(&dir).enabled);
        state.set_mobile_emulator_enabled(true);
        state.set_mobile_emulator_open(2);
        state.set_mobile_emulator_default_device("Pixel_8");
        let saved = EmulatorSettings::load(&dir);
        assert!(saved.enabled);
        assert_eq!(saved.opening, OpeningMode::Specific);
        assert_eq!(saved.default_device, "Pixel_8");
        // Out-of-range indexes fall back to the last mode.
        state.set_mobile_emulator_open(9);
        assert_eq!(state.pane_prefs().mobile_emulator_open, 2);
    }
}
