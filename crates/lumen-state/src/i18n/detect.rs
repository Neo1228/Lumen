//! Which language to show: the saved preference, the process locale and the OS preferred list.

use crate::Lang;
use lumen_i18n::Language;

/// Resolve a language preference against the current process environment.
pub fn resolve(lang: Lang) -> Language {
    match lang {
        Lang::System => detect_system_language(),
        Lang::En => Language::En,
        Lang::Ko => Language::Ko,
        Lang::Zh => Language::Zh,
        Lang::ZhHant => Language::ZhHant,
        Lang::Ja => Language::Ja,
        Lang::Es => Language::Es,
        Lang::Fr => Language::Fr,
        Lang::Pt => Language::Pt,
        Lang::Ru => Language::Ru,
        Lang::Tr => Language::Tr,
        Lang::De => Language::De,
    }
}

/// The `Lang` preference value that selects this language.
pub fn preference(language: Language) -> Lang {
    match language.code() {
        "ko" => Lang::Ko,
        "zh" => Lang::Zh,
        "zh-Hant" => Lang::ZhHant,
        "ja" => Lang::Ja,
        "es" => Lang::Es,
        "fr" => Lang::Fr,
        "pt" => Lang::Pt,
        "ru" => Lang::Ru,
        "tr" => Lang::Tr,
        "de" => Lang::De,
        _ => Lang::En,
    }
}

/// The locale the process runs under: `LC_ALL`, `LC_MESSAGES`, then the OS preferred-language
/// list (macOS `AppleLanguages`, a Finder-launched app has no `LANG`), then `LANG` and the first
/// supported entry of `LANGUAGE`; unknown tags fall back to English. The OS probe runs once and
/// is skipped for headless tool runs.
pub fn detect_system_language() -> Language {
    if let Some(language) = env_language(&["LC_ALL", "LC_MESSAGES"]) {
        return language;
    }
    // Snapshot, tree and script runs are tools: they render English unless `LC_ALL` says otherwise,
    // so a picture does not depend on the machine it was taken on.
    if let Some(language) = *OS_LANGUAGE.get_or_init(|| {
        if crate::platform::launched_headless() {
            None
        } else {
            os_language()
        }
    }) {
        return language;
    }
    env_language(&["LANG", "LANGUAGE"]).unwrap_or(Language::En)
}

/// The OS preferred language, asked at most once per process.
static OS_LANGUAGE: std::sync::OnceLock<Option<Language>> = std::sync::OnceLock::new();

/// Data-directory file holding the last OS preferred-language answer (empty: none).
const OS_LANGUAGE_CACHE: &str = "os-language";

/// Desktop startup: answer the OS language from the last run's cache, so launching does not wait
/// for the probe, and refresh the cache on a worker (a changed OS language applies on the next
/// launch). Without a cache the first lookup probes as before.
pub(crate) fn seed_os_language(data_dir: &std::path::Path) {
    if env_language(&["LC_ALL", "LC_MESSAGES"]).is_some() {
        return;
    }
    let path = data_dir.join(OS_LANGUAGE_CACHE);
    if let Ok(tag) = std::fs::read_to_string(&path) {
        let _ = OS_LANGUAGE.set(Language::from_tag(tag.trim()));
    }
    let dir = data_dir.to_path_buf();
    std::thread::spawn(move || {
        let tag = os_language().map_or("", Language::code);
        if std::fs::create_dir_all(&dir).is_ok() {
            // Best effort: a missing cache only means the next launch probes again.
            std::fs::write(&path, tag).is_ok()
        } else {
            false
        }
    });
}

fn env_language(keys: &[&str]) -> Option<Language> {
    for key in keys {
        if let Ok(value) = lumen_common::proc::login_env::var(key) {
            // `C` and `POSIX` carry no language and must not hide later sources.
            if let Some(language) = value.split(':').find_map(Language::from_tag) {
                return Some(language);
            }
        }
    }
    None
}

/// First supported tag in the quoted entries of a `defaults read -g AppleLanguages` plist dump
/// (`("ko-KR", "en-KR")`).
#[cfg_attr(
    not(any(target_os = "macos", test)),
    allow(dead_code, reason = "only used by the macOS preferred-language probe")
)]
pub(crate) fn first_supported_quoted_tag(text: &str) -> Option<Language> {
    text.split('"')
        .skip(1)
        .step_by(2)
        .find_map(Language::from_tag)
}

#[cfg(target_os = "macos")]
fn os_language() -> Option<Language> {
    let output = lumen_common::proc::command(lumen_common::host::program("defaults"))
        .args(["read", "-g", "AppleLanguages"])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    // Unquoted single entries print bare (`(\n    ko\n)`); fall back to scanning tokens.
    first_supported_quoted_tag(&text).or_else(|| {
        text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_'))
            .find_map(Language::from_tag)
    })
}

#[cfg(windows)]
fn os_language() -> Option<Language> {
    let output = lumen_common::proc::command(lumen_common::host::program("powershell"))
        .args(["-NoProfile", "-Command", "(Get-UICulture).Name"])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    Language::from_tag(String::from_utf8_lossy(&output.stdout).trim())
}

#[cfg(not(any(target_os = "macos", windows)))]
fn os_language() -> Option<Language> {
    None
}
