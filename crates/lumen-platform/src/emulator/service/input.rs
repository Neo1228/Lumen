//! Screen capture and input events.

use super::*;

impl Emulators {
    /// Tap at normalised coordinates (0..1, top-left origin).
    ///
    /// # Errors
    /// Out-of-range coordinates, no target, iOS, or an `adb` failure.
    pub fn tap(&self, target: &Target<'_>, x: f64, y: f64) -> Result<(), EmulatorError> {
        check_unit(x, "x")?;
        check_unit(y, "y")?;
        let live = self.resolve(target)?;
        if live.backend == Backend::Ios {
            return Err(ios::unsupported_input("Tapping"));
        }
        let size = self.screen_size(&live.id)?;
        let (px, py) = (android::to_pixel(x, size.0), android::to_pixel(y, size.1));
        self.shell_ok(
            &live.id,
            &["input", "tap", &px.to_string(), &py.to_string()],
            "adb tap",
        )
    }

    /// Type text (Android: US ASCII on one line).
    ///
    /// # Errors
    /// No target, iOS, text `adb` cannot type, or an `adb` failure.
    pub fn type_text(&self, target: &Target<'_>, text: &str) -> Result<(), EmulatorError> {
        let live = self.resolve(target)?;
        self.type_into(&live, text)
    }

    /// The running device `target` names, for repeated screen and input calls.
    ///
    /// # Errors
    /// Disabled, or no such running device.
    pub fn connect(&self, target: &Target<'_>) -> Result<Live, EmulatorError> {
        self.resolve(target)
    }

    /// What the device's screen shows, as PNG bytes.
    ///
    /// # Errors
    /// A failing tool, or a picture that cannot be read back.
    pub fn screenshot(&self, live: &Live) -> Result<Vec<u8>, EmulatorError> {
        static SEQUENCE: AtomicU64 = AtomicU64::new(0);
        let file = self.data_dir.join(format!(
            "emulator-screen-{}-{}.png",
            std::process::id(),
            SEQUENCE.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&self.data_dir).map_err(|err| {
            EmulatorError::failed(format!("cannot create the data folder: {err}"))
        })?;
        let target = file.to_string_lossy().into_owned();
        let taken = match live.backend {
            Backend::Ios => {
                let args = [
                    "simctl",
                    "io",
                    &live.id,
                    "screenshot",
                    "--type=png",
                    &target,
                ]
                .map(str::to_owned);
                let out = self.simctl(&args, TOOL_TIMEOUT)?;
                ensure_ok(&out, "simctl screenshot")
            }
            Backend::Android => self
                .shell_ok(
                    &live.id,
                    &["screencap", "-p", REMOTE_SCREEN],
                    "adb screencap",
                )
                .and_then(|()| {
                    let args = ["-s", &live.id, "pull", REMOTE_SCREEN, &target].map(str::to_owned);
                    let out = self.adb_run(&args, TOOL_TIMEOUT)?;
                    ensure_ok(&out, "adb pull")
                }),
        };
        let bytes = taken.and_then(|()| read_screen(&file));
        let _ = std::fs::remove_file(&file);
        bytes
    }

    /// Tap a pixel of the screen as [`Self::screenshot`] shows it.
    ///
    /// # Errors
    /// iOS, or an `adb` failure.
    pub fn tap_on(&self, live: &Live, px: u32, py: u32) -> Result<(), EmulatorError> {
        if live.backend == Backend::Ios {
            return Err(ios::unsupported_input("Tapping"));
        }
        self.shell_ok(
            &live.id,
            &["input", "tap", &px.to_string(), &py.to_string()],
            "adb tap",
        )
    }

    /// Type text into a connected device.
    ///
    /// # Errors
    /// iOS, text `adb` cannot type, or an `adb` failure.
    pub fn type_into(&self, live: &Live, text: &str) -> Result<(), EmulatorError> {
        if live.backend == Backend::Ios {
            return Err(ios::unsupported_input("Typing"));
        }
        for chunk in android::text_chunks(text)? {
            self.shell_ok(
                &live.id,
                &["input", "text", &lumen_common::proc::shell_quote(&chunk)],
                "adb type",
            )?;
        }
        Ok(())
    }

    /// A multi-point gesture, reduced to a straight swipe from its first to its last point.
    ///
    /// # Errors
    /// Fewer than two points, no begin or end point, no target, iOS, or an `adb` failure.
    pub fn gesture(
        &self,
        target: &Target<'_>,
        points: &[GesturePoint],
    ) -> Result<(), EmulatorError> {
        if points.len() < 2 {
            return Err(EmulatorError::failed(
                "A gesture needs at least two points.",
            ));
        }
        for point in points {
            check_unit(point.x, "x")?;
            check_unit(point.y, "y")?;
        }
        let live = self.resolve(target)?;
        if live.backend == Backend::Ios {
            return Err(ios::unsupported_input("Gestures"));
        }
        let size = self.screen_size(&live.id)?;
        let args = android::swipe_args(&live.id, points, size).ok_or_else(|| {
            EmulatorError::failed("A gesture starts with a begin point and ends with an end point.")
        })?;
        let out = self.adb_run(&args, TOOL_TIMEOUT)?;
        ensure_ok(&out, "adb swipe")
    }

    /// A hardware or navigation button.
    ///
    /// # Errors
    /// Unknown button, no target, iOS, or an `adb` failure.
    pub fn button(&self, target: &Target<'_>, name: &str) -> Result<(), EmulatorError> {
        let live = self.resolve(target)?;
        self.press_on(&live, name)
    }

    /// A hardware or navigation button of a connected device.
    ///
    /// # Errors
    /// iOS, an unknown button, or an `adb` failure.
    pub fn press_on(&self, live: &Live, name: &str) -> Result<(), EmulatorError> {
        if live.backend == Backend::Ios {
            return Err(ios::unsupported_input("Pressing a button"));
        }
        let code = android::button_keycode(name.trim())?;
        self.shell_ok(
            &live.id,
            &["input", "keyevent", &code.to_string()],
            "adb button",
        )
    }

    /// Lock the screen to an orientation: `portrait`, `landscape_left`, `portrait_upside_down`
    /// or `landscape_right`.
    ///
    /// # Errors
    /// No target, iOS, or an `adb` failure.
    pub fn rotate(&self, target: &Target<'_>, orientation: &str) -> Result<(), EmulatorError> {
        let live = self.resolve(target)?;
        if live.backend == Backend::Ios {
            return Err(ios::unsupported_input("Rotation"));
        }
        self.shell_ok(
            &live.id,
            &["settings", "put", "system", "accelerometer_rotation", "0"],
            "adb rotate",
        )?;
        let rotation = android::rotation_of(orientation.trim()).to_string();
        self.shell_ok(
            &live.id,
            &["settings", "put", "system", "user_rotation", &rotation],
            "adb rotate",
        )
    }
}
