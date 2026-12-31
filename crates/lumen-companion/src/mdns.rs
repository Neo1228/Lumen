//! Local network discovery for the companion: advertise `_lumen._tcp` with the platform's
//! mDNS/DNS-SD tool (`dns-sd` on macOS, `avahi-publish-service` on Linux).
//!
//! Nothing is linked in: the advertiser is a child process that registers the service and
//! stays alive while the companion runs; dropping [`Advertiser`] ends it. TXT records carry
//! `path=/pair`, `proto=https|http` and, when built-in HTTPS runs, `fp=<leaf fingerprint>` so a
//! browser or the CLI can find the companion and check its certificate.
//!
//! Every spawn takes the executable path and tool explicitly ([`Advertiser::spawn_with`]), so
//! tests use a fake executable and never touch the network.

use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};

/// DNS-SD service type advertised by Lumen.
pub const SERVICE_TYPE: &str = "_lumen._tcp";
/// Default instance name.
pub const INSTANCE_NAME: &str = "Lumen";
/// Default DNS-SD domain (link-local multicast).
pub const DOMAIN: &str = "local";
/// Environment variable overriding the mDNS tool path (tests and custom installs).
pub const TOOL_ENV: &str = "LUMEN_MDNS_BIN";
/// Environment variable selecting the tool flavour when the override path name is unclear:
/// `dns-sd` or `avahi`.
pub const TOOL_KIND_ENV: &str = "LUMEN_MDNS_TOOL";

/// Which mDNS publisher CLI to run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MdnsTool {
    /// macOS/BSD `dns-sd -R name type domain port key=value...`.
    DnsSd,
    /// Linux `avahi-publish-service name type port key=value...`.
    AvahiPublish,
}

impl MdnsTool {
    /// Stable name used by the Settings pane and CLI output.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::DnsSd => "dns-sd",
            Self::AvahiPublish => "avahi-publish-service",
        }
    }

    /// Executable name looked up on PATH.
    #[must_use]
    pub const fn program(self) -> &'static str {
        match self {
            Self::DnsSd => "dns-sd",
            Self::AvahiPublish => "avahi-publish-service",
        }
    }
}

/// What is published on the LAN.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServiceRecord {
    /// Instance name (`Lumen` or `Lumen (<host>)`); typed by the user as free text, so control
    /// characters and DNS-SD separators are stripped.
    pub name: String,
    /// TCP port the companion listens on.
    pub port: u16,
    /// `https` or `http`.
    pub scheme: String,
    /// Pairing path advertised in TXT (`/pair`).
    pub path: String,
    /// Lowercase SHA-256 of the leaf certificate, when built-in HTTPS runs.
    pub fingerprint: Option<String>,
}

impl ServiceRecord {
    /// A record for the companion on `port`, with the scheme and optional certificate fingerprint.
    #[must_use]
    pub fn companion(port: u16, scheme: &str, fingerprint: Option<&str>) -> Self {
        Self {
            name: INSTANCE_NAME.to_owned(),
            port,
            scheme: scheme.to_owned(),
            path: "/pair".to_owned(),
            fingerprint: fingerprint.map(str::to_owned),
        }
    }

    /// DNS-SD TXT key/value pairs; only safe ASCII is advertised.
    #[must_use]
    pub fn txt(&self) -> Vec<String> {
        let mut out = vec![
            format!("path={}", self.path),
            format!("proto={}", self.scheme),
        ];
        if let Some(fingerprint) = &self.fingerprint
            && !fingerprint.is_empty()
            && fingerprint.chars().all(|ch| ch.is_ascii_hexdigit())
        {
            out.push(format!("fp={}", fingerprint.to_ascii_lowercase()));
        }
        out
    }

    /// Arguments for `tool` (without the executable name).
    #[must_use]
    pub fn args(&self, tool: MdnsTool) -> Vec<String> {
        let name = clean_name(&self.name);
        let port = self.port.to_string();
        let mut args = match tool {
            MdnsTool::DnsSd => vec![
                "-R".to_owned(),
                name,
                SERVICE_TYPE.to_owned(),
                DOMAIN.to_owned(),
                port,
            ],
            MdnsTool::AvahiPublish => vec![name, SERVICE_TYPE.to_owned(), port],
        };
        args.extend(self.txt());
        args
    }
}

fn clean_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .filter(|ch| !ch.is_control() && *ch != ',' && *ch != '\\')
        .take(63)
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        INSTANCE_NAME.to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// Locate an installed publisher tool; `None` when neither tool is on this machine.
#[must_use]
pub fn find_tool() -> Option<(MdnsTool, PathBuf)> {
    if let Some(override_path) = lumen_common::proc::login_env::var_os(TOOL_ENV).map(PathBuf::from)
    {
        let tool = match lumen_common::proc::login_env::var(TOOL_KIND_ENV)
            .ok()
            .as_deref()
        {
            Some("avahi") => MdnsTool::AvahiPublish,
            Some("dns-sd") => MdnsTool::DnsSd,
            _ => {
                if override_path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.contains("avahi"))
                {
                    MdnsTool::AvahiPublish
                } else {
                    MdnsTool::DnsSd
                }
            }
        };
        return override_path.is_file().then_some((tool, override_path));
    }
    let order: [MdnsTool; 2] = if cfg!(target_os = "macos") {
        [MdnsTool::DnsSd, MdnsTool::AvahiPublish]
    } else {
        [MdnsTool::AvahiPublish, MdnsTool::DnsSd]
    };
    order
        .into_iter()
        .find_map(|tool| lumen_common::proc::find_program(tool.program()).map(|path| (tool, path)))
}

/// A running mDNS registration. Dropping it kills the publisher process.
#[derive(Debug)]
pub struct Advertiser {
    child: Child,
    tool: MdnsTool,
    program: PathBuf,
    record: ServiceRecord,
}

impl Advertiser {
    /// Advertise `record` with the tool found on this machine. Fails when no tool is installed.
    pub fn spawn(record: ServiceRecord) -> Result<Self, String> {
        let (tool, program) = find_tool().ok_or_else(|| {
            "no mDNS publisher found (dns-sd on macOS, avahi-publish-service on Linux)".to_owned()
        })?;
        Self::spawn_with(&program, tool, record)
    }

    /// Advertise `record` with an explicit executable and tool flavour.
    pub fn spawn_with(
        program: &Path,
        tool: MdnsTool,
        record: ServiceRecord,
    ) -> Result<Self, String> {
        let child = lumen_common::proc::command(lumen_common::host::program(program))
            .args(record.args(tool))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|err| format!("could not run {}: {err}", program.display()))?;
        Ok(Self {
            child,
            tool,
            program: program.to_path_buf(),
            record,
        })
    }

    /// The tool and executable in use.
    #[must_use]
    pub fn tool(&self) -> MdnsTool {
        self.tool
    }

    /// The executable path in use.
    #[must_use]
    pub fn program(&self) -> &Path {
        &self.program
    }

    /// True while the publisher process is still running.
    pub fn is_running(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    /// Stop advertising now (the `Drop` impl calls this too).
    pub fn stop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            // With what it started, when the tool is a wrapper script.
            lumen_common::proc::end_with_descendants(&mut self.child);
        }
        let _ = self.child.wait();
    }

    /// One-line banner text for the CLI and the Settings pane.
    #[must_use]
    pub fn banner(&self) -> String {
        format!(
            "{SERVICE_TYPE} on {DOMAIN} as \"{}\" (port {}) via {}",
            clean_name(&self.record.name),
            self.record.port,
            self.tool.as_str()
        )
    }
}

impl Drop for Advertiser {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn txt_records_are_sanitized() {
        let mut record = ServiceRecord::companion(7341, "http", None);
        assert_eq!(record.txt(), vec!["path=/pair", "proto=http"]);
        record.fingerprint = Some("not hex;rm -rf".to_owned());
        assert_eq!(record.txt().len(), 2, "bad fingerprint is dropped");
        record.fingerprint = Some("deadbeef".to_owned());
        assert_eq!(record.txt().last().map(String::as_str), Some("fp=deadbeef"));
        record.name = "  a\nb, c\\d  ".to_owned();
        let args = record.args(MdnsTool::AvahiPublish);
        assert_eq!(args[0], "ab cd");
        record.name = "   ".to_owned();
        assert_eq!(record.args(MdnsTool::AvahiPublish)[0], "Lumen");
        record.path = "/pair".to_owned();
        assert!(record.txt()[0].starts_with("path=/pair"));
    }

    #[cfg(unix)]
    #[test]
    fn stopping_ends_what_a_wrapper_script_started() {
        use lumen_common::testutil::{is_pid_alive, temp_dir, wait_for, write_script};
        let dir = temp_dir("mdns-wrapper");
        let tool = dir.join("dns-sd");
        let pid_file = dir.join("pid");
        write_script(
            &tool,
            &format!(
                "#!/bin/sh\nsleep 600 &\necho $! > '{}'\nwait\n",
                pid_file.display()
            ),
        );
        let record = ServiceRecord::companion(7341, "http", None);
        let mut advertiser = Advertiser::spawn_with(&tool, MdnsTool::DnsSd, record).expect("spawn");
        let mut pid = None;
        wait_for("the tool's child", || {
            let text = std::fs::read_to_string(&pid_file).unwrap_or_default();
            pid = text
                .strip_suffix('\n')
                .and_then(|line| line.parse::<u32>().ok());
            pid.is_some()
        });
        advertiser.stop();
        wait_for("the child to end", || !pid.is_some_and(is_pid_alive));
    }
}
