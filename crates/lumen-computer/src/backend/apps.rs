//! The frontmost application and window activation.

use super::*;

impl Computer {
    /// The frontmost application.
    pub(super) fn front_app(&self) -> Result<FrontApp, String> {
        match self.os {
            TargetOs::MacOs => {
                let lsappinfo = self.program("lsappinfo")?;
                let front = self.run(&lsappinfo, &["front".to_owned()], &[])?;
                let asn = front.stdout.trim().to_owned();
                let info = self.run(&lsappinfo, &["info".to_owned(), asn], &[])?;
                Ok(FrontApp::parse(&info.stdout))
            }
            TargetOs::Linux | TargetOs::Windows => self
                .focused_app()
                .map(|name| FrontApp::named(&name))
                .ok_or_else(|| "this desktop does not report the focused window".to_owned()),
        }
    }

    #[cfg(any(target_os = "linux", windows))]
    pub(super) fn focused_app(&self) -> Option<String> {
        self.path
            .is_none()
            .then(crate::desktop::focused_app)
            .flatten()
    }

    #[cfg(not(any(target_os = "linux", windows)))]
    pub(super) fn focused_app(&self) -> Option<String> {
        None
    }

    #[cfg(target_os = "linux")]
    pub(super) fn request_x11_front(&self, app: &str) -> Result<(), String> {
        if self.path.is_some() {
            return Err("window focus is disabled with a custom helper PATH".to_owned());
        }
        crate::x11::activate(app)
    }

    #[cfg(not(target_os = "linux"))]
    pub(super) fn request_x11_front(&self, _app: &str) -> Result<(), String> {
        Err("X11 window focus is only available on Linux".to_owned())
    }

    /// Ask the system to bring `app` forward; the caller checks that it happened.
    pub(super) fn request_front(&self, app: &str) -> Result<(), String> {
        match self.os {
            TargetOs::MacOs => {
                let bundle_id = app.contains('.') && !app.contains(' ') && !app.ends_with(".app");
                let flag = if bundle_id { "-b" } else { "-a" };
                let open = self.program("open")?;
                self.run(&open, &[flag.to_owned(), app.to_owned()], &[])
                    .map(|_| ())
            }
            TargetOs::Linux => self.request_x11_front(app),
            TargetOs::Windows => {
                let program = self.windows_powershell()?;
                let args =
                    ["-NoProfile", "-NonInteractive", "-Command", PS_ACTIVATE].map(str::to_owned);
                self.run(&program, &args, &[("LUMEN_COMPUTER_APP", app.to_owned())])
                    .map(|_| ())
            }
        }
    }

    pub(super) fn windows_powershell(&self) -> Result<PathBuf, String> {
        self.which("powershell")
            .or_else(|| self.which("pwsh"))
            .ok_or_else(|| "Windows computer use needs PowerShell on PATH".to_owned())
    }

    pub(super) fn activate(&self, app: &str) -> Result<ComputerOutput, String> {
        let app = app.trim();
        if app.is_empty() || app.starts_with('-') {
            return Err("computer_activate needs an application name or bundle id".to_owned());
        }
        refuse_lumen(app)?;
        // Native Wayland windows cannot be raised from outside; one that has focus needs no request.
        if self.front_app().is_ok_and(|front| front.is(app)) {
            return Ok(done(format!("{app} is frontmost"), Vec::new()));
        }
        self.request_front(app)?;
        let deadline = Instant::now() + ACTIVATE_WAIT.min(self.timeout);
        loop {
            let front = self.front_app()?;
            if front.is(app) {
                return Ok(done(format!("{app} is frontmost"), Vec::new()));
            }
            if let Some(reason) = self.stopped() {
                return Err(reason);
            }
            if Instant::now() >= deadline {
                return Err(format!(
                    "{app} did not come to the front ({} is frontmost)",
                    front.name
                ));
            }
            thread::sleep(Duration::from_millis(50));
        }
    }

    /// Refuse input unless the chosen application is frontmost, bringing it forward first
    /// (approving an action leaves Lumen in front).
    pub(super) fn ensure_target_front(&self) -> Result<(), String> {
        let Some(app) = &self.target else {
            return Err(
                "no target application: call computer_activate with the app name before sending input"
                    .to_owned(),
            );
        };
        refuse_lumen(app)?;
        if self.front_app()?.is(app) {
            return Ok(());
        }
        self.activate(app).map(|_| ())
    }
}

/// An agent that could click in Lumen's own windows could answer its own permission requests
/// and gates.
fn refuse_lumen(app: &str) -> Result<(), String> {
    let name = app
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(app)
        .to_ascii_lowercase();
    let name = name.trim_end_matches(".app").trim_end_matches(".exe");
    if name == "lumen" || name.ends_with(".lumen") {
        return Err("computer use does not work on Lumen's own windows".to_owned());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lumens_own_windows_are_not_a_target() {
        for app in ["Lumen", "lumen.exe", "/Applications/Lumen.app", "dev.lumen"] {
            assert!(refuse_lumen(app).is_err(), "{app}");
        }
        assert!(refuse_lumen("Notes").is_ok());
    }
}
