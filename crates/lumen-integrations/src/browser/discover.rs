//! Locate an installed Chrome/Chromium-family browser.

use std::path::PathBuf;

/// Discover Chrome/Chromium (macOS apps, Linux binaries, Windows paths).
pub fn find_browser() -> Option<PathBuf> {
    for var in ["LUMEN_BROWSER", "CHROME_PATH", "CHROMIUM_PATH"] {
        if let Some(raw) = std::env::var_os(var) {
            let candidate = PathBuf::from(raw);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    platform_browser()
}

#[cfg(target_os = "macos")]
fn platform_browser() -> Option<PathBuf> {
    const APPS: [&str; 11] = [
        "Google Chrome.app/Contents/MacOS/Google Chrome",
        "Google Chrome Beta.app/Contents/MacOS/Google Chrome Beta",
        "Google Chrome Canary.app/Contents/MacOS/Google Chrome Canary",
        "Chromium.app/Contents/MacOS/Chromium",
        "Brave Browser.app/Contents/MacOS/Brave Browser",
        "Brave Browser Beta.app/Contents/MacOS/Brave Browser Beta",
        "Brave Browser Nightly.app/Contents/MacOS/Brave Browser Nightly",
        "Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
        "Microsoft Edge Beta.app/Contents/MacOS/Microsoft Edge Beta",
        "Microsoft Edge Dev.app/Contents/MacOS/Microsoft Edge Dev",
        "Microsoft Edge Canary.app/Contents/MacOS/Microsoft Edge Canary",
    ];
    let mut roots = vec![PathBuf::from("/Applications")];
    if let Some(home) = std::env::var_os(lumen_core::env::HOME) {
        roots.push(PathBuf::from(home).join("Applications"));
    }
    first_file(roots.iter().flat_map(|root| APPS.map(|app| root.join(app)))).or_else(|| {
        find_in_path(&[
            "google-chrome",
            "google-chrome-beta",
            "google-chrome-canary",
            "chromium",
            "brave-browser",
            "brave",
            "microsoft-edge",
            "microsoft-edge-beta",
            "microsoft-edge-dev",
        ])
    })
}

#[cfg(target_os = "linux")]
fn platform_browser() -> Option<PathBuf> {
    const ABSOLUTE: [&str; 19] = [
        "/usr/bin/google-chrome",
        "/usr/bin/google-chrome-stable",
        "/usr/bin/google-chrome-beta",
        "/usr/bin/google-chrome-unstable",
        "/opt/google/chrome/chrome",
        "/usr/bin/chromium",
        "/usr/bin/chromium-browser",
        "/snap/bin/chromium",
        "/usr/lib/chromium/chromium",
        "/usr/bin/brave-browser",
        "/usr/bin/brave-browser-stable",
        "/opt/brave.com/brave/brave-browser",
        "/snap/bin/brave",
        "/usr/bin/microsoft-edge",
        "/usr/bin/microsoft-edge-stable",
        "/usr/bin/microsoft-edge-beta",
        "/usr/bin/microsoft-edge-dev",
        "/opt/microsoft/msedge/msedge",
        "/var/lib/flatpak/exports/bin/com.google.Chrome",
    ];
    let mut candidates: Vec<PathBuf> = ABSOLUTE.iter().map(PathBuf::from).collect();
    if let Some(home) = std::env::var_os(lumen_core::env::HOME) {
        let home = PathBuf::from(home);
        for rel in [
            ".local/share/flatpak/exports/bin/com.google.Chrome",
            ".local/share/flatpak/exports/bin/org.chromium.Chromium",
            ".local/share/flatpak/exports/bin/com.brave.Browser",
            ".local/share/flatpak/exports/bin/com.microsoft.Edge",
            ".local/bin/google-chrome",
            ".local/bin/chromium",
        ] {
            candidates.push(home.join(rel));
        }
    }
    first_file(candidates).or_else(|| {
        find_in_path(&[
            "google-chrome",
            "google-chrome-stable",
            "google-chrome-beta",
            "chromium",
            "chromium-browser",
            "brave-browser",
            "brave",
            "microsoft-edge",
            "microsoft-edge-stable",
            "microsoft-edge-beta",
            "microsoft-edge-dev",
        ])
    })
}

#[cfg(target_os = "windows")]
fn platform_browser() -> Option<PathBuf> {
    const RELATIVE: [&str; 13] = [
        "Google/Chrome/Application/chrome.exe",
        "Google/Chrome Beta/Application/chrome.exe",
        "Google/Chrome Dev/Application/chrome.exe",
        "Google/Chrome SxS/Application/chrome.exe",
        "Chromium/Application/chrome.exe",
        "BraveSoftware/Brave-Browser/Application/brave.exe",
        "BraveSoftware/Brave-Browser-Beta/Application/brave.exe",
        "BraveSoftware/Brave-Browser-Nightly/Application/brave.exe",
        "Microsoft/Edge/Application/msedge.exe",
        "Microsoft/Edge Beta/Application/msedge.exe",
        "Microsoft/Edge Dev/Application/msedge.exe",
        "Microsoft/Edge SxS/Application/msedge.exe",
        "Google/Chrome/Application/chrome.exe",
    ];
    let roots: Vec<PathBuf> = ["PROGRAMFILES", "PROGRAMFILES(X86)", "LOCALAPPDATA"]
        .into_iter()
        .filter_map(std::env::var_os)
        .map(PathBuf::from)
        .collect();
    first_file(
        roots
            .iter()
            .flat_map(|root| RELATIVE.map(|rel| root.join(rel))),
    )
    .or_else(|| {
        find_in_path(&[
            "chrome.exe",
            "chrome-beta.exe",
            "chromium.exe",
            "brave.exe",
            "msedge.exe",
            "msedge-beta.exe",
            "msedge-dev.exe",
        ])
    })
}

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
fn platform_browser() -> Option<PathBuf> {
    None
}

/// First candidate that is an existing file.
fn first_file(candidates: impl IntoIterator<Item = PathBuf>) -> Option<PathBuf> {
    candidates.into_iter().find(|candidate| candidate.is_file())
}

/// First `dir/name` on `PATH` (directory order, then name order) that is a file.
#[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
fn find_in_path(names: &[&str]) -> Option<PathBuf> {
    let path = std::env::var_os(lumen_core::env::PATH)?;
    first_file(
        std::env::split_paths(&path).flat_map(|dir| names.iter().map(move |name| dir.join(name))),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browser::tests::temp_dir;
    use std::fs;

    #[test]
    fn find_browser_returns_optional_existing_path() {
        if let Some(path) = find_browser() {
            assert!(
                path.is_file(),
                "found browser should exist: {}",
                path.display()
            );
        }
    }

    #[test]
    fn first_file_skips_directories_and_missing_entries() -> Result<(), String> {
        let tmp = temp_dir("first-file")?;
        let file = tmp.join("chrome");
        fs::write(&file, b"").map_err(|err| err.to_string())?;
        let found = first_file([tmp.to_path_buf(), tmp.join("missing"), file.clone()]);
        assert_eq!(found, Some(file));
        assert_eq!(first_file([tmp.to_path_buf()]), None);
        let _ = fs::remove_dir_all(&tmp);
        Ok(())
    }
}
