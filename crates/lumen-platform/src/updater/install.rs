//! Installing a staged update: choose what to replace, write a small helper script that waits for
//! the running app to exit, swaps the new version in (keeping the old one for rollback) and
//! relaunches. The helper's arguments are passed as argv, never interpolated into a shell string.
//! The app never installs on its own: the user starts this from the update pill.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::{Deserialize, Serialize};

use super::channel::{Os, Target};
use super::release::{ArtifactKind, Release};
use crate::error::{PlatformError, Result};
use crate::version::Version;

/// POSIX helper used on macOS and Linux. `HELPER PID CURRENT STAGED BACKUP RESULT -- RELAUNCH...`.
const UNIX_HELPER: &str = r#"#!/bin/sh
# Lumen update helper: waits for the app to exit, swaps the staged version in, relaunches.
pid=$1; current=$2; staged=$3; backup=$4; result=$5
shift 5
[ "$1" = "--" ] && shift
tries=0
if [ "$pid" -gt 0 ] 2>/dev/null; then
  while kill -0 "$pid" 2>/dev/null; do
    tries=$((tries + 1))
    if [ "$tries" -gt 600 ]; then echo "timed out waiting for Lumen to exit" > "$result"; exit 1; fi
    sleep 0.1
  done
fi
rm -rf "$backup"
if ! mkdir -p "$(dirname "$backup")"; then echo "cannot create the backup folder" > "$result"; exit 1; fi
if ! mv "$current" "$backup"; then echo "cannot move the current install aside (is it writable?)" > "$result"; exit 1; fi
if ! mv "$staged" "$current"; then
  mv "$backup" "$current"
  echo "cannot move the new version into place; the old version was restored" > "$result"
  exit 1
fi
echo ok > "$result"
exec "$@"
"#;

/// Windows helper, run through `powershell -File`. Parameters arrive as separate arguments.
const WINDOWS_HELPER: &str = r#"param([int]$ProcessId, [string]$Current, [string]$Staged, [string]$Backup, [string]$Result, [string]$Relaunch)
$ErrorActionPreference = 'Stop'
try { Wait-Process -Id $ProcessId -Timeout 60 -ErrorAction SilentlyContinue } catch {}
try {
  if (Test-Path -LiteralPath $Backup) { Remove-Item -LiteralPath $Backup -Recurse -Force }
  New-Item -ItemType Directory -Force -Path (Split-Path -Parent $Backup) | Out-Null
  Move-Item -LiteralPath $Current -Destination $Backup -Force
  try { Move-Item -LiteralPath $Staged -Destination $Current -Force }
  catch { Move-Item -LiteralPath $Backup -Destination $Current -Force; throw }
  Set-Content -LiteralPath $Result -Value 'ok'
} catch {
  Set-Content -LiteralPath $Result -Value ('cannot swap the new version in: ' + $_.Exception.Message)
  exit 1
}
Start-Process -FilePath $Relaunch
"#;

/// Why an update cannot be installed by Lumen itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    /// Running outside an installed bundle (a development build).
    NotInstalled,
    /// A package manager owns the install; the message says what to run.
    ExternallyManaged(String),
    /// The release has nothing installable for this platform.
    NoPayload,
    /// The OS is older than the release requires.
    OsTooOld { required: String },
}

/// Everything needed to swap the new version in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub kind: ArtifactKind,
    /// The installed app: a bundle directory, an AppImage or the binary.
    pub current: PathBuf,
    /// The verified new version, unpacked.
    pub staged: PathBuf,
    /// Where the old version goes (kept for rollback).
    pub backup: PathBuf,
    /// Written by the helper: `ok` or a failure reason.
    pub result: PathBuf,
    pub helper: PathBuf,
    pub relaunch: Vec<String>,
    pub from_version: String,
    pub to_version: String,
}

/// Record of an install in flight, read on the next start to report the outcome.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pending {
    pub from_version: String,
    pub to_version: String,
    pub current: String,
    pub backup: String,
    pub started: u64,
}

/// What the previous install attempt did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Applied { version: String },
    Failed { message: String },
}

const PENDING_FILE: &str = "pending.json";
const RESULT_FILE: &str = "result.txt";
const BACKUP_DIR: &str = "backup";
const BACKUP_RECORD: &str = "backup.json";

/// Directory holding downloads, staging, the backup and install records.
#[must_use]
pub fn updates_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("updates")
}

/// Directory a version is unpacked into.
#[must_use]
pub fn staging_dir(data_dir: &Path, version: &Version) -> PathBuf {
    updates_dir(data_dir)
        .join("staging")
        .join(version.to_string())
}

/// The `.app` bundle containing `exe` (`.../Lumen.app/Contents/MacOS/lumen`).
#[must_use]
pub fn enclosing_app(exe: &Path) -> Option<PathBuf> {
    exe.ancestors()
        .find(|path| path.extension().is_some_and(|ext| ext == "app") && path.is_dir())
        .map(Path::to_path_buf)
}

/// Compare the OS version against the release's requirement.
pub fn check_os(
    release: &Release,
    target: Target,
    os_version: Option<&str>,
) -> std::result::Result<(), Block> {
    let Some(required) = release.min_os_for(target.os) else {
        return Ok(());
    };
    let (Ok(need), Some(Ok(have))) = (Version::parse(required), os_version.map(Version::parse))
    else {
        return Ok(());
    };
    if have < need {
        Err(Block::OsTooOld {
            required: required.to_owned(),
        })
    } else {
        Ok(())
    }
}

/// The OS version where Lumen can read it without a dependency (`sw_vers` on macOS).
#[must_use]
pub fn current_os_version(target: Target) -> Option<String> {
    if target.os != Os::Macos || !cfg!(target_os = "macos") {
        return None;
    }
    let output = Command::new("/usr/bin/sw_vers")
        .arg("-productVersion")
        .output()
        .ok()?;
    let text = String::from_utf8(output.stdout).ok()?;
    Some(text.trim().to_owned())
}

/// Inputs describing the running install.
#[derive(Clone, Debug)]
pub struct Running {
    pub exe: PathBuf,
    /// `$APPIMAGE` when running from an AppImage.
    pub appimage: Option<PathBuf>,
    pub version: String,
    pub pid: u32,
}

/// Decide how to install `payload` (the downloaded file, or its unpacked content in `staged`).
pub fn plan(
    data_dir: &Path,
    kind: ArtifactKind,
    staged: &Path,
    to_version: &Version,
    running: &Running,
    target: Target,
) -> std::result::Result<Plan, Block> {
    let dir = updates_dir(data_dir);
    let current = match kind {
        ArtifactKind::AppTarGz => enclosing_app(&running.exe).ok_or(Block::NotInstalled)?,
        ArtifactKind::AppImage => running.appimage.clone().ok_or(Block::NotInstalled)?,
        ArtifactKind::TarGz | ArtifactKind::WinZip => {
            let exe = running.exe.clone();
            if target.os == Os::Linux && managed_by_package_manager(&exe) {
                return Err(Block::ExternallyManaged(
                    "Lumen was installed by a package manager; install the new package with it"
                        .to_owned(),
                ));
            }
            let text = exe.to_string_lossy();
            if text.contains("/target/debug/") || text.contains("/target/release/") {
                return Err(Block::NotInstalled);
            }
            exe
        }
        ArtifactKind::Dmg | ArtifactKind::Other => return Err(Block::NoPayload),
    };
    let name = current
        .file_name()
        .map_or_else(|| "lumen".into(), std::ffi::OsStr::to_os_string);
    let backup = dir.join(BACKUP_DIR).join(&name);
    let relaunch = match (target.os, kind) {
        (Os::Macos, ArtifactKind::AppTarGz) => vec![
            "/usr/bin/open".to_owned(),
            "-n".to_owned(),
            current.to_string_lossy().into_owned(),
        ],
        _ => vec![current.to_string_lossy().into_owned()],
    };
    let helper = dir.join(if target.os == Os::Windows {
        "helper.ps1"
    } else {
        "helper.sh"
    });
    Ok(Plan {
        kind,
        current,
        staged: staged.to_path_buf(),
        backup,
        result: dir.join(RESULT_FILE),
        helper,
        relaunch,
        from_version: running.version.clone(),
        to_version: to_version.to_string(),
    })
}

fn managed_by_package_manager(exe: &Path) -> bool {
    let text = exe.to_string_lossy();
    text.starts_with("/usr/") && !text.starts_with("/usr/local/")
}

/// Write the helper script (`0700`) and the pending record.
pub fn write_helper(plan: &Plan, target: Target) -> Result<()> {
    let dir = plan.helper.parent().unwrap_or(Path::new("."));
    lumen_core::fsutil::ensure_private_dir(dir)?;
    let body = if target.os == Os::Windows {
        WINDOWS_HELPER
    } else {
        UNIX_HELPER
    };
    lumen_core::fsutil::write_private(&plan.helper, body)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&plan.helper, std::fs::Permissions::from_mode(0o700))?;
    }
    let _ = std::fs::remove_file(&plan.result);
    let pending = Pending {
        from_version: plan.from_version.clone(),
        to_version: plan.to_version.clone(),
        current: plan.current.to_string_lossy().into_owned(),
        backup: plan.backup.to_string_lossy().into_owned(),
        started: lumen_core::timeutil::now_secs(),
    };
    lumen_core::fsutil::write_private(
        &dir.join(PENDING_FILE),
        serde_json::to_vec_pretty(&pending)?,
    )?;
    lumen_core::fsutil::write_private(
        &dir.join(BACKUP_RECORD),
        serde_json::to_vec_pretty(&serde_json::json!({ "version": plan.from_version }))?,
    )?;
    Ok(())
}

/// The version held by the retained backup, when a rollback is possible.
#[must_use]
pub fn rollback_version(data_dir: &Path) -> Option<String> {
    rollback_source(data_dir)?;
    let text = std::fs::read_to_string(updates_dir(data_dir).join(BACKUP_RECORD)).ok()?;
    let value: serde_json::Value = serde_json::from_str(&text).ok()?;
    value.get("version")?.as_str().map(str::to_owned)
}

/// The helper as a command: argv only, `pid` is the process to wait for (`0` skips the wait).
#[must_use]
pub fn helper_command(plan: &Plan, target: Target, pid: u32) -> Command {
    let mut command;
    if target.os == Os::Windows {
        command = Command::new("powershell.exe");
        command
            .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
            .arg(&plan.helper)
            .arg("-ProcessId")
            .arg(pid.to_string())
            .arg("-Current")
            .arg(&plan.current)
            .arg("-Staged")
            .arg(&plan.staged)
            .arg("-Backup")
            .arg(&plan.backup)
            .arg("-Result")
            .arg(&plan.result)
            .arg("-Relaunch")
            .arg(plan.relaunch.first().map_or("", String::as_str));
    } else {
        command = Command::new("/bin/sh");
        command
            .arg(&plan.helper)
            .arg(pid.to_string())
            .arg(&plan.current)
            .arg(&plan.staged)
            .arg(&plan.backup)
            .arg(&plan.result)
            .arg("--")
            .args(&plan.relaunch);
    }
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command
}

/// Start the helper detached; the caller then quits the app.
pub fn launch(plan: &Plan, target: Target, pid: u32) -> Result<()> {
    let mut command = helper_command(plan, target, pid);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    command
        .spawn()
        .map(drop)
        .map_err(|err| PlatformError::Io(format!("could not start the update helper: {err}")))
}

/// On startup: report what the last install attempt did and clear its record.
#[must_use]
pub fn finish_pending(data_dir: &Path, running_version: &str) -> Option<Outcome> {
    let dir = updates_dir(data_dir);
    let pending: Pending =
        serde_json::from_slice(&std::fs::read(dir.join(PENDING_FILE)).ok()?).ok()?;
    let result = std::fs::read_to_string(dir.join(RESULT_FILE)).unwrap_or_default();
    let outcome = if running_version == pending.to_version {
        Outcome::Applied {
            version: pending.to_version,
        }
    } else if result.trim() == "ok" || result.trim().is_empty() {
        Outcome::Failed {
            message: format!(
                "the update to {} did not take effect (still {running_version})",
                pending.to_version
            ),
        }
    } else {
        Outcome::Failed {
            message: result.trim().to_owned(),
        }
    };
    let _ = std::fs::remove_file(dir.join(PENDING_FILE));
    let _ = std::fs::remove_file(dir.join(RESULT_FILE));
    Some(outcome)
}

/// The retained previous install, when one exists: `(path, version it held)`.
#[must_use]
pub fn rollback_source(data_dir: &Path) -> Option<PathBuf> {
    let dir = updates_dir(data_dir).join(BACKUP_DIR);
    std::fs::read_dir(dir)
        .ok()?
        .filter_map(std::result::Result::ok)
        .map(|e| e.path())
        .next()
}

/// A plan that swaps the retained backup back in (the version now running becomes the new backup).
pub fn rollback_plan(
    data_dir: &Path,
    running: &Running,
    target: Target,
    previous_version: &str,
) -> std::result::Result<Plan, Block> {
    let backup = rollback_source(data_dir).ok_or(Block::NoPayload)?;
    let kind = if running.appimage.is_some() {
        ArtifactKind::AppImage
    } else if enclosing_app(&running.exe).is_some() {
        ArtifactKind::AppTarGz
    } else if target.os == Os::Windows {
        ArtifactKind::WinZip
    } else {
        ArtifactKind::TarGz
    };
    let version = Version::parse(previous_version).map_err(|_| Block::NoPayload)?;
    let mut plan = plan(data_dir, kind, &backup, &version, running, target)?;
    // The backup is both the source and the next backup slot: park the running version elsewhere.
    plan.backup = updates_dir(data_dir)
        .join("backup-rollback")
        .join(plan.current.file_name().unwrap_or_default());
    Ok(plan)
}

#[cfg(all(test, unix))]
mod tests {
    use std::fs;

    use super::*;
    use crate::updater::channel::Arch;

    const LINUX: Target = Target {
        os: Os::Linux,
        arch: Arch::X86_64,
    };
    const MAC: Target = Target {
        os: Os::Macos,
        arch: Arch::Aarch64,
    };

    fn running(dir: &Path, name: &str) -> Running {
        Running {
            exe: dir.join(name),
            appimage: Some(dir.join(name)),
            version: "0.1.0".to_owned(),
            pid: 0,
        }
    }

    #[test]
    fn helper_swaps_keeps_a_backup_and_relaunches() {
        let work = lumen_core::testutil::temp_dir("install-swap");
        let app = work.join("Lumen.AppImage");
        fs::write(&app, "old").expect("write");
        let staged = work.join("new.AppImage");
        fs::write(&staged, "new").expect("write");
        let marker = work.join("relaunched");
        let version = Version::parse("0.2.0").expect("v");
        let mut plan = plan(
            &work,
            ArtifactKind::AppImage,
            &staged,
            &version,
            &running(&work, "Lumen.AppImage"),
            LINUX,
        )
        .expect("plan");
        plan.relaunch = vec!["touch".to_owned(), marker.to_string_lossy().into_owned()];
        write_helper(&plan, LINUX).expect("helper");
        let status = helper_command(&plan, LINUX, 0).status().expect("run");
        assert!(status.success());
        assert_eq!(fs::read_to_string(&app).expect("new"), "new");
        assert_eq!(fs::read_to_string(&plan.backup).expect("backup"), "old");
        assert!(marker.exists());
        assert_eq!(
            fs::read_to_string(&plan.result).expect("result").trim(),
            "ok"
        );
        assert_eq!(rollback_version(&work).as_deref(), Some("0.1.0"));
        assert_eq!(
            finish_pending(&work, "0.2.0"),
            Some(Outcome::Applied {
                version: "0.2.0".to_owned()
            })
        );
        assert_eq!(finish_pending(&work, "0.2.0"), None);
    }

    #[test]
    fn a_failed_move_restores_the_old_version_and_reports_it() {
        let work = lumen_core::testutil::temp_dir("install-fail");
        let app = work.join("Lumen.AppImage");
        fs::write(&app, "old").expect("write");
        let version = Version::parse("0.2.0").expect("v");
        let mut plan = plan(
            &work,
            ArtifactKind::AppImage,
            &work.join("missing-staged"),
            &version,
            &running(&work, "Lumen.AppImage"),
            LINUX,
        )
        .expect("plan");
        plan.relaunch = vec!["true".to_owned()];
        write_helper(&plan, LINUX).expect("helper");
        let status = helper_command(&plan, LINUX, 0).status().expect("run");
        assert!(!status.success());
        assert_eq!(fs::read_to_string(&app).expect("old restored"), "old");
        match finish_pending(&work, "0.1.0") {
            Some(Outcome::Failed { message }) => {
                assert!(message.contains("old version was restored"), "{message}")
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn rollback_swaps_the_backup_back() {
        let work = lumen_core::testutil::temp_dir("install-rollback");
        let app = work.join("Lumen.AppImage");
        fs::write(&app, "v2").expect("write");
        let backup = updates_dir(&work).join(BACKUP_DIR);
        fs::create_dir_all(&backup).expect("dir");
        fs::write(backup.join("Lumen.AppImage"), "v1").expect("write");
        let mut running = running(&work, "Lumen.AppImage");
        running.version = "0.2.0".to_owned();
        let mut plan = rollback_plan(&work, &running, LINUX, "0.1.0").expect("plan");
        plan.relaunch = vec!["true".to_owned()];
        write_helper(&plan, LINUX).expect("helper");
        assert!(
            helper_command(&plan, LINUX, 0)
                .status()
                .expect("run")
                .success()
        );
        assert_eq!(fs::read_to_string(&app).expect("rolled back"), "v1");
        assert_eq!(
            fs::read_to_string(updates_dir(&work).join("backup-rollback/Lumen.AppImage"))
                .expect("v2 kept"),
            "v2"
        );
    }

    #[test]
    fn plans_refuse_unsupported_installs() {
        let work = lumen_core::testutil::temp_dir("install-block");
        let version = Version::parse("0.2.0").expect("v");
        let dev = Running {
            exe: work.join("lumen"),
            appimage: None,
            version: "0.1.0".to_owned(),
            pid: 1,
        };
        assert_eq!(
            plan(&work, ArtifactKind::AppTarGz, &work, &version, &dev, MAC),
            Err(Block::NotInstalled)
        );
        assert_eq!(
            plan(&work, ArtifactKind::AppImage, &work, &version, &dev, LINUX),
            Err(Block::NotInstalled)
        );
        assert_eq!(
            plan(&work, ArtifactKind::Dmg, &work, &version, &dev, MAC),
            Err(Block::NoPayload)
        );
        let packaged = Running {
            exe: PathBuf::from("/usr/bin/lumen"),
            appimage: None,
            version: "0.1.0".to_owned(),
            pid: 1,
        };
        assert!(matches!(
            plan(
                &work,
                ArtifactKind::TarGz,
                &work,
                &version,
                &packaged,
                LINUX
            ),
            Err(Block::ExternallyManaged(_))
        ));
    }

    #[test]
    fn mac_bundle_plan_replaces_the_enclosing_app_and_relaunches_with_open() {
        let work = lumen_core::testutil::temp_dir("install-mac");
        let bundle = work.join("Apps/Lumen.app");
        fs::create_dir_all(bundle.join("Contents/MacOS")).expect("dirs");
        let exe = bundle.join("Contents/MacOS/lumen");
        fs::write(&exe, "bin").expect("write");
        let running = Running {
            exe,
            appimage: None,
            version: "0.1.0".to_owned(),
            pid: 7,
        };
        let version = Version::parse("0.2.0").expect("v");
        let plan = plan(
            &work,
            ArtifactKind::AppTarGz,
            &work.join("staged/Lumen.app"),
            &version,
            &running,
            MAC,
        )
        .expect("plan");
        assert_eq!(plan.current, bundle);
        assert_eq!(
            plan.relaunch[..2],
            ["/usr/bin/open".to_owned(), "-n".to_owned()]
        );
    }

    #[test]
    fn os_requirement_blocks_older_systems() {
        let release = Release {
            version: Version::parse("0.2.0").expect("v"),
            prerelease: false,
            notes: String::new(),
            page_url: String::new(),
            published: None,
            min_os: vec![(Os::Macos, "13.4".to_owned())],
            artifacts: Vec::new(),
            assurance: crate::updater::release::Assurance::Signed,
        };
        assert_eq!(
            check_os(&release, MAC, Some("13.3.1")),
            Err(Block::OsTooOld {
                required: "13.4".to_owned()
            })
        );
        assert_eq!(check_os(&release, MAC, Some("14.0")), Ok(()));
        assert_eq!(check_os(&release, MAC, None), Ok(()));
        assert_eq!(check_os(&release, LINUX, Some("1.0")), Ok(()));
    }
}
