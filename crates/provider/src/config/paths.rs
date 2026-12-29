use std::path::PathBuf;

pub(crate) fn home_dir() -> Option<PathBuf> {
    lumen_common::proc::home_dir()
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

/// Make `dir` the data folder of this test process. A host's test names its own folder, so
/// what the providers keep (program pins, undone changes) does not land in the home folder.
#[cfg(any(test, feature = "test-support"))]
pub fn use_data_dir_for_tests(dir: &std::path::Path) {
    if let Ok(mut chosen) = TEST_DATA_DIR.write() {
        *chosen = Some(dir.to_path_buf());
    }
}

#[cfg(any(test, feature = "test-support"))]
static TEST_DATA_DIR: std::sync::RwLock<Option<PathBuf>> = std::sync::RwLock::new(None);

pub fn lumen_data_dir() -> PathBuf {
    #[cfg(any(test, feature = "test-support"))]
    if let Some(dir) = TEST_DATA_DIR.read().ok().and_then(|dir| dir.clone()) {
        return dir;
    }
    let var = lumen_common::host::dir_var;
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

/// Search PATH manually for an executable without invoking a shell.
pub(crate) fn find_on_path(name: &str) -> Option<PathBuf> {
    lumen_common::proc::find_on_path(name, &lumen_common::proc::login_env::var_os("PATH")?)
        .filter(|path| lumen_common::host::allows(path))
}
