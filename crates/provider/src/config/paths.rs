use std::env;
use std::fs;
use std::path::{Path, PathBuf};

pub(crate) fn home_dir() -> Option<PathBuf> {
    env::var_os("HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| env::var_os("USERPROFILE").map(PathBuf::from))
}

/// Inputs that decide where Lumen keeps its data; split out so the rules are testable.
#[derive(Clone, Debug, Default)]
pub struct DataDirEnv {
    pub lumen_home: Option<PathBuf>,
    pub xdg_data_home: Option<PathBuf>,
    pub appdata: Option<PathBuf>,
    pub home: Option<PathBuf>,
    pub macos: bool,
}

/// Lumen's data directory, in precedence order: `LUMEN_HOME` (then `HEARTH_LUMEN_HOME`),
/// `$XDG_DATA_HOME/lumen/lumen`, `~/.lumen` on macOS, `%APPDATA%\lumen\lumen` on Windows,
/// `~/.local/share/lumen/lumen` elsewhere. When the default directory does not exist and the
/// legacy `~/.hearth/lumen` does, the legacy directory is used in place (no copy, no deletion).
/// The desktop app, the CLI and MCP discovery all use this one rule.
pub fn lumen_data_dir_for(env: &DataDirEnv) -> PathBuf {
    if let Some(path) = env.lumen_home.as_ref() {
        return path.clone();
    }
    let home_path = env.home.clone();
    let home = home_path.clone().unwrap_or_else(|| PathBuf::from("."));
    let default = if let Some(path) = env.xdg_data_home.as_ref() {
        path.join("lumen").join("lumen")
    } else if env.macos {
        home.join(".lumen")
    } else if let Some(appdata) = env.appdata.as_ref() {
        appdata.join("lumen").join("lumen")
    } else {
        home.join(".local")
            .join("share")
            .join("lumen")
            .join("lumen")
    };
    if !default.exists()
        && let Some(home) = home_path
    {
        let legacy = home.join(".hearth").join("lumen");
        if legacy.exists() {
            return legacy;
        }
    }
    default
}

pub fn lumen_data_dir() -> PathBuf {
    let var = |name: &str| {
        env::var_os(name)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    let lumen_home =
        var(crate::config::LUMEN_HOME_ENV).or_else(|| var(crate::config::HEARTH_LUMEN_HOME_ENV));
    lumen_data_dir_for(&DataDirEnv {
        lumen_home,
        xdg_data_home: var("XDG_DATA_HOME"),
        appdata: var("APPDATA"),
        home: home_dir(),
        macos: cfg!(target_os = "macos"),
    })
}

pub(crate) fn omp_agent_dir() -> Option<PathBuf> {
    home_dir().map(|h| h.join(".omp").join("agent"))
}

pub(crate) fn is_executable_file(path: &Path) -> bool {
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.is_file() && meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        meta.is_file()
    }
}

/// Search PATH manually for an executable without invoking a shell.
pub(crate) fn find_on_path(name: &str) -> Option<PathBuf> {
    let path_var = env::var_os("PATH")?;
    for dir in env::split_paths(&path_var) {
        if dir.as_os_str().is_empty() {
            continue;
        }
        let candidate = dir.join(name);
        if is_executable_file(&candidate) {
            return Some(candidate);
        }
        #[cfg(windows)]
        {
            for ext in ["exe", "cmd", "bat"] {
                let candidate = dir.join(format!("{name}.{ext}"));
                if is_executable_file(&candidate) {
                    return Some(candidate);
                }
            }
        }
    }
    None
}
