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
use std::process::{Child, Command, Stdio};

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

/// Browse (discover) arguments for the same tools.
#[must_use]
pub fn browse_args(tool: MdnsTool) -> Vec<String> {
    match tool {
        MdnsTool::DnsSd => vec!["-B".to_owned(), SERVICE_TYPE.to_owned(), DOMAIN.to_owned()],
        MdnsTool::AvahiPublish => vec!["-rt".to_owned(), SERVICE_TYPE.to_owned()],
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
    if let Some(override_path) = std::env::var_os(TOOL_ENV).map(PathBuf::from) {
        let tool = match std::env::var(TOOL_KIND_ENV).ok().as_deref() {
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
        .find_map(|tool| which(tool.program()).map(|path| (tool, path)))
}

fn which(program: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(program))
        .find(|candidate| candidate.is_file())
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
        let child = Command::new(program)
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

    /// The advertised record.
    #[must_use]
    pub fn record(&self) -> &ServiceRecord {
        &self.record
    }

    /// True while the publisher process is still running.
    pub fn is_running(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    /// Stop advertising now (the `Drop` impl calls this too).
    pub fn stop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            let _ = self.child.kill();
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

    fn record() -> ServiceRecord {
        ServiceRecord::companion(7341, "https", Some("AB12CD"))
    }

    #[test]
    fn args_follow_each_platform_tool() {
        let record = record();
        assert_eq!(
            record.args(MdnsTool::DnsSd),
            vec![
                "-R",
                "Lumen",
                "_lumen._tcp",
                "local",
                "7341",
                "path=/pair",
                "proto=https",
                "fp=ab12cd"
            ]
        );
        assert_eq!(
            record.args(MdnsTool::AvahiPublish),
            vec![
                "Lumen",
                "_lumen._tcp",
                "7341",
                "path=/pair",
                "proto=https",
                "fp=ab12cd"
            ]
        );
        assert_eq!(
            browse_args(MdnsTool::DnsSd),
            vec!["-B", "_lumen._tcp", "local"]
        );
        assert_eq!(
            browse_args(MdnsTool::AvahiPublish),
            vec!["-rt", "_lumen._tcp"]
        );
    }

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
    fn fake_tool(dir: &Path, body: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.join("dns-sd");
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).expect("write fake tool");
        let mut perms = std::fs::metadata(&path).expect("metadata").permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&path, perms).expect("chmod");
        path
    }

    #[cfg(unix)]
    #[test]
    fn advertiser_spawns_the_tool_with_the_record_and_stops_it_on_drop() {
        let dir = lumen_core::testutil::TestDir::with_prefix("lumen-mdns", "bin");
        let args_file = dir.join("args.txt");
        let pid_file = dir.join("pid.txt");
        // Write the args to a temporary file and rename it, so a reader never sees the file
        // open but not yet filled while the shell is still starting.
        let tool = fake_tool(
            &dir,
            &format!(
                "echo $$ > '{}'\nprintf '%s\\n' \"$@\" > '{}.tmp'\nmv '{}.tmp' '{}'\nsleep 30",
                pid_file.display(),
                args_file.display(),
                args_file.display(),
                args_file.display()
            ),
        );
        let mut advertiser =
            Advertiser::spawn_with(&tool, MdnsTool::DnsSd, record()).expect("spawn");
        assert_eq!(advertiser.tool(), MdnsTool::DnsSd);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !args_file.exists() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let args = std::fs::read_to_string(&args_file).expect("args file");
        let lines: Vec<&str> = args.lines().collect();
        assert_eq!(
            lines,
            vec![
                "-R",
                "Lumen",
                "_lumen._tcp",
                "local",
                "7341",
                "path=/pair",
                "proto=https",
                "fp=ab12cd"
            ]
        );
        assert!(advertiser.is_running());
        assert_eq!(
            advertiser.banner(),
            "_lumen._tcp on local as \"Lumen\" (port 7341) via dns-sd"
        );
        let pid = std::fs::read_to_string(&pid_file)
            .expect("pid file")
            .trim()
            .to_owned();
        drop(advertiser);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        let mut alive = true;
        while alive && std::time::Instant::now() < deadline {
            let status = Command::new("kill")
                .args(["-0", &pid])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
            alive = status.is_ok_and(|status| status.success());
            if alive {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
        }
        assert!(
            !alive,
            "publisher process {pid} must end with the advertiser"
        );
    }

    #[cfg(unix)]
    #[test]
    fn missing_tool_and_missing_program_are_reported() {
        let dir = lumen_core::testutil::TestDir::with_prefix("lumen-mdns", "missing");
        let err = Advertiser::spawn_with(&dir.join("nope"), MdnsTool::DnsSd, record())
            .err()
            .unwrap_or_default();
        assert!(err.contains("could not run"), "{err}");
    }
}
