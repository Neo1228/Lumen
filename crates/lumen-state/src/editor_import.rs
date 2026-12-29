//! Reading the user settings and keybindings of VS Code and its forks, and mapping what has a
//! Lumen equivalent. Anything else is listed by name, never guessed.
//!
//! A new editor is a row in [`EDITORS`]; a new setting an arm in `map_setting`.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::editor::debug::strip_jsonc;
use crate::settings::{EditorEndOfLine, EditorLigatures, TerminalFontFamily};
use lumen_input::chord;

/// One editor: its settings folder, the dot-folder with its extensions and, when it ships as a
/// Flatpak, the app id and the extension folder under that app's `data`.
struct Editor {
    name: &'static str,
    folder: &'static str,
    dot: &'static str,
    flatpak: Option<(&'static str, &'static str)>,
}

const EDITORS: [Editor; 4] = [
    Editor {
        name: "VS Code",
        folder: "Code",
        dot: ".vscode",
        flatpak: Some(("com.visualstudio.code", "vscode")),
    },
    Editor {
        name: "Cursor",
        folder: "Cursor",
        dot: ".cursor",
        flatpak: None,
    },
    Editor {
        name: "VS Code Insiders",
        folder: "Code - Insiders",
        dot: ".vscode-insiders",
        flatpak: None,
    },
    Editor {
        name: "VSCodium",
        folder: "VSCodium",
        dot: ".vscode-oss",
        flatpak: Some(("com.vscodium.codium", "codium")),
    },
];
const VIM_EXTENSIONS: [&str; 2] = ["vscodevim.vim", "asvetliakov.vscode-neovim"];
const MAX_BYTES: u64 = 2 * 1024 * 1024;

/// VS Code command id to Lumen action id.
const COMMANDS: [(&str, &str); 30] = [
    ("workbench.action.quickOpen", "palette.quickOpen"),
    ("workbench.action.showCommands", "palette.commands"),
    ("workbench.action.toggleSidebarVisibility", "sidebar.toggle"),
    ("workbench.action.openSettings", "app.settings"),
    ("workbench.action.files.save", "editor.save"),
    ("workbench.action.files.openFolder", "project.openFolder"),
    ("workbench.action.newWindow", "window.new"),
    ("workbench.action.gotoLine", "editor.gotoLine"),
    ("workbench.action.gotoSymbol", "editor.gotoSymbol"),
    (
        "workbench.action.showAllSymbols",
        "editor.goToSymbolInWorkspace",
    ),
    ("workbench.actions.view.problems", "editor.problems"),
    ("workbench.action.splitEditor", "editor.split"),
    ("workbench.action.closeActiveEditor", "tab.close"),
    ("workbench.action.reopenClosedEditor", "tab.reopenClosed"),
    ("workbench.action.nextEditor", "tab.next"),
    ("workbench.action.previousEditor", "tab.previous"),
    ("workbench.action.terminal.new", "tab.newTerminal"),
    ("workbench.action.terminal.split", "terminal.splitRight"),
    ("workbench.action.navigateBack", "history.back"),
    ("workbench.action.navigateForward", "history.forward"),
    ("workbench.action.zoomIn", "zoom.in"),
    ("editor.action.startFindReplaceAction", "editor.replace"),
    ("editor.action.commentLine", "editor.comment"),
    ("editor.action.revealDefinition", "editor.definition"),
    ("editor.action.showHover", "editor.hover"),
    ("editor.action.rename", "editor.rename"),
    ("editor.action.triggerSuggest", "editor.complete"),
    ("editor.action.toggleWordWrap", "editor.toggleWordWrap"),
    ("editor.debug.action.toggleBreakpoint", "editor.breakpoint"),
    ("markdown.showPreview", "editor.markdownPreview"),
];

/// Where to look; the caller supplies the folders so tests never read the real ones.
#[derive(Debug, Clone)]
pub(crate) struct Locations {
    pub(crate) home: PathBuf,
    /// `~/Library/Application Support`, `%APPDATA%` or `$XDG_CONFIG_HOME`.
    pub(crate) config: PathBuf,
}

impl Locations {
    pub(crate) fn current() -> Option<Self> {
        let home = lumen_common::host::home_dir()?;
        let var = |name: &str| {
            lumen_common::proc::login_env::var_os(name)
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
        };
        let config = if cfg!(target_os = "macos") {
            home.join("Library/Application Support")
        } else if cfg!(windows) {
            var("APPDATA").unwrap_or_else(|| home.join("AppData/Roaming"))
        } else {
            var("XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config"))
        };
        Some(Self { home, config })
    }
}

/// An installed editor with something to import.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditorSource {
    pub name: &'static str,
    user_dir: PathBuf,
    extensions: PathBuf,
}

impl EditorSource {
    /// A source with no folders, for scenes.
    pub(crate) fn named(name: &'static str) -> Self {
        Self {
            name,
            user_dir: PathBuf::new(),
            extensions: PathBuf::new(),
        }
    }
}

pub(crate) fn detect(at: &Locations) -> Vec<EditorSource> {
    EDITORS
        .iter()
        .filter_map(|editor| {
            let native = (
                at.config.join(editor.folder).join("User"),
                at.home.join(editor.dot).join("extensions"),
            );
            let flatpak = editor.flatpak.map(|(app, data)| {
                let root = at.home.join(".var/app").join(app);
                (
                    root.join("config").join(editor.folder).join("User"),
                    root.join("data").join(data).join("extensions"),
                )
            });
            let (user_dir, extensions) =
                [Some(native), flatpak]
                    .into_iter()
                    .flatten()
                    .find(|(user, _)| {
                        user.join("settings.json").is_file()
                            || user.join("keybindings.json").is_file()
                    })?;
            Some(EditorSource {
                name: editor.name,
                user_dir,
                extensions,
            })
        })
        .collect()
}

/// One setting with a Lumen equivalent.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Setting {
    FontSize(f32),
    FontFamily(TerminalFontFamily),
    FontWeight(u16),
    LineHeight(f32),
    Ligatures(EditorLigatures),
    TerminalFontSize(f32),
    IndentWidth(u8),
    WordWrap(bool),
    Minimap(bool),
    FormatOnSave(bool),
    AutoSave(bool),
    AutoSaveDelay(u32),
    FinalNewline(bool),
    TrimTrailing(bool),
    EndOfLine(EditorEndOfLine),
    ThemeDark(bool),
    FollowSystemTheme,
    VimMode,
    Shortcut { action: &'static str, chord: String },
}

impl Setting {
    /// Catalog id of the setting's name; `None` for a shortcut, which shows its action id.
    #[must_use]
    pub(crate) fn label_id(&self) -> Option<&'static str> {
        Some(match self {
            Self::FontSize(_) => "settings.editor_font_size",
            Self::FontFamily(_) => "settings.editor_font_family",
            Self::FontWeight(_) => "settings.editor_font_weight",
            Self::LineHeight(_) => "settings.editor_line_height",
            Self::Ligatures(_) => "settings.editor_font_ligatures",
            Self::TerminalFontSize(_) => "platform_cli.editor_import.terminal_font_size",
            Self::IndentWidth(_) => "settings.default_indentation",
            Self::WordWrap(_) => "settings.wrap_lines_in_the_editor",
            Self::Minimap(_) => "settings.editor_minimap",
            Self::FormatOnSave(_) => "settings.format_on_save",
            Self::AutoSave(_) => "settings.general.auto_save",
            Self::AutoSaveDelay(_) => "settings.auto_save_delay",
            Self::FinalNewline(_) => "settings.insert_final_newline",
            Self::TrimTrailing(_) => "settings.trim_trailing_whitespace",
            Self::EndOfLine(_) => "settings.line_endings",
            Self::ThemeDark(_) | Self::FollowSystemTheme => "platform_cli.editor_import.theme",
            Self::VimMode => "settings.editor_keybindings",
            Self::Shortcut { .. } => return None,
        })
    }
}

/// What an import would change, and what it cannot.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct EditorPlan {
    pub(crate) editor: &'static str,
    pub(crate) settings: Vec<Setting>,
    pub(crate) unmapped: Vec<String>,
}

fn read_jsonc(path: &Path) -> Result<Option<Value>, String> {
    let Ok(meta) = fs::metadata(path) else {
        return Ok(None);
    };
    if meta.len() > MAX_BYTES {
        return Err(format!("{}: too large", path.display()));
    }
    let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let text = strip_jsonc(text.trim_start_matches('\u{feff}'));
    if text.trim().is_empty() {
        return Ok(None);
    }
    serde_json::from_str(&text)
        .map(Some)
        .map_err(|e| format!("{}: {e}", path.display()))
}

fn number(value: &Value) -> Option<f32> {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "sizes and factors are small"
    )]
    let number = value.as_f64().map(|n| n as f32);
    number.or_else(|| value.as_str()?.trim().parse().ok())
}

fn weight(value: &Value) -> Option<u16> {
    let number = match value.as_str() {
        Some("normal") => 400.0,
        Some("bold") => 700.0,
        _ => number(value)?,
    };
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "range-checked"
    )]
    (100.0..=900.0).contains(&number).then_some(number as u16)
}

/// The first family of a CSS font list that Lumen offers.
fn family(value: &Value) -> Option<TerminalFontFamily> {
    let first = value.as_str()?.split(',').next()?;
    let first = first.trim().trim_matches(['\'', '"']);
    TerminalFontFamily::ALL.into_iter().find(|family| {
        family
            .family_name()
            .is_some_and(|name| name.eq_ignore_ascii_case(first))
    })
}

fn map_setting(key: &str, value: &Value) -> Option<Setting> {
    let flag = value.as_bool();
    Some(match key {
        "editor.fontSize" => Setting::FontSize(number(value)?),
        "editor.fontFamily" => Setting::FontFamily(family(value)?),
        "editor.fontWeight" => Setting::FontWeight(weight(value)?),
        "editor.lineHeight" => Setting::LineHeight(number(value)?),
        "editor.fontLigatures" => Setting::Ligatures(if flag? {
            EditorLigatures::On
        } else {
            EditorLigatures::Off
        }),
        "terminal.integrated.fontSize" => Setting::TerminalFontSize(number(value)?),
        "editor.tabSize" => Setting::IndentWidth(match value.as_u64()? {
            2 => 2,
            4 => 4,
            8 => 8,
            _ => return None,
        }),
        "editor.wordWrap" => Setting::WordWrap(value.as_str()? != "off"),
        "editor.minimap.enabled" => Setting::Minimap(flag?),
        "editor.formatOnSave" => Setting::FormatOnSave(flag?),
        // Saving on focus or window change has no counterpart, so it is listed instead.
        "files.autoSave" => Setting::AutoSave(match value.as_str()? {
            "off" => false,
            "afterDelay" => true,
            _ => return None,
        }),
        "files.autoSaveDelay" => Setting::AutoSaveDelay(u32::try_from(value.as_u64()?).ok()?),
        "files.insertFinalNewline" => Setting::FinalNewline(flag?),
        "files.trimTrailingWhitespace" => Setting::TrimTrailing(flag?),
        "files.eol" => Setting::EndOfLine(match value.as_str()? {
            "\n" => EditorEndOfLine::Lf,
            "\r\n" => EditorEndOfLine::Crlf,
            "auto" => EditorEndOfLine::Auto,
            _ => return None,
        }),
        "workbench.colorTheme" => {
            let name = value.as_str()?.to_ascii_lowercase();
            if name.contains("light") {
                Setting::ThemeDark(false)
            } else if name.contains("dark") {
                Setting::ThemeDark(true)
            } else {
                return None;
            }
        }
        "window.autoDetectColorScheme" if flag? => Setting::FollowSystemTheme,
        _ => return None,
    })
}

/// A VS Code chord in Lumen's spelling. Two-stroke chords and modifiers Lumen cannot tell apart
/// are `None`: Lumen has one primary modifier, so Control on macOS and the Windows or Super key
/// elsewhere would turn into a different shortcut.
fn shortcut(key: &str, mac: bool) -> Option<String> {
    let lower = key.trim().to_ascii_lowercase();
    let foreign: &[&str] = if mac {
        &["ctrl"]
    } else {
        &["cmd", "meta", "win"]
    };
    if lower.contains(' ') || lower.split('+').any(|part| foreign.contains(&part)) {
        return None;
    }
    chord::parse(&lower).ok().map(chord::to_text)
}

/// `extensions.json` lists what is installed; uninstalled folders can linger until the editor's
/// next start, so folder names are only the fallback.
fn has_vim(extensions: &Path) -> bool {
    if let Ok(Some(Value::Array(rows))) = read_jsonc(&extensions.join("extensions.json")) {
        return rows.iter().any(|row| {
            row.pointer("/identifier/id")
                .and_then(Value::as_str)
                .is_some_and(|id| {
                    VIM_EXTENSIONS
                        .iter()
                        .any(|vim| id.eq_ignore_ascii_case(vim))
                })
        });
    }
    fs::read_dir(extensions)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .any(|entry| {
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            VIM_EXTENSIONS.iter().any(|vim| {
                name.strip_prefix(vim)
                    .is_some_and(|rest| rest.starts_with('-'))
            })
        })
}

/// Read `source` and map it.
pub(crate) fn plan(source: &EditorSource) -> Result<EditorPlan, String> {
    let mut settings = Vec::new();
    let mut unmapped = Vec::new();
    if let Some(Value::Object(map)) = read_jsonc(&source.user_dir.join("settings.json"))? {
        for (key, value) in &map {
            match map_setting(key, value) {
                Some(setting) => settings.push(setting),
                None => unmapped.push(key.clone()),
            }
        }
    }
    // Following the system wins over a fixed theme.
    if settings.contains(&Setting::FollowSystemTheme) {
        settings.retain(|s| !matches!(s, Setting::ThemeDark(_)));
    }
    if has_vim(&source.extensions) {
        settings.push(Setting::VimMode);
    }
    if let Some(Value::Array(rows)) = read_jsonc(&source.user_dir.join("keybindings.json"))? {
        for row in &rows {
            let command = row
                .get("command")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let key = row.get("key").and_then(Value::as_str).unwrap_or_default();
            let action = COMMANDS
                .iter()
                .find(|(theirs, _)| *theirs == command)
                .map(|&(_, ours)| ours);
            match action.zip(shortcut(key, cfg!(target_os = "macos"))) {
                Some((action, chord)) => settings.push(Setting::Shortcut { action, chord }),
                None => unmapped.push(format!("{key} → {command}")),
            }
        }
    }
    Ok(EditorPlan {
        editor: source.name,
        settings,
        unmapped,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> (lumen_common::testutil::TestDir, Locations) {
        let root = lumen_common::testutil::TestDir::with_prefix("lumen-editor-import", name);
        let at = Locations {
            home: root.join("home"),
            config: root.join("config"),
        };
        (root, at)
    }

    fn put(path: PathBuf, text: &str) {
        fs::create_dir_all(path.parent().expect("parent")).expect("dir");
        fs::write(path, text).expect("write");
    }

    #[test]
    fn import_maps_known_settings_and_lists_the_rest() {
        let (_root, at) = fixture("map");
        put(
            at.config.join("Code/User/settings.json"),
            r#"{
              // comment
              "editor.fontSize": 15, "editor.tabSize": 3, "editor.wordWrap": "on",
              "editor.fontFamily": "'Fira Code', monospace",
              "workbench.colorTheme": "Default Light Modern",
              "editor.formatOnSave": true, "editor.rulers": [80],
            }"#,
        );
        put(
            at.config.join("Code/User/keybindings.json"),
            r#"[{"key":"alt+shift+down","command":"workbench.action.quickOpen"},
                {"key":"alt+k alt+s","command":"workbench.action.files.save"},
                {"key":"alt+shift+e","command":"unknown.command"}]"#,
        );
        put(at.home.join(".vscode/extensions/vscodevim.vim-1.0/x"), "");
        let found = detect(&at);
        assert_eq!(found.len(), 1);
        let planned = plan(&found[0]).expect("plan");
        for wanted in [
            Setting::FontSize(15.0),
            Setting::FontFamily(TerminalFontFamily::FiraCode),
            Setting::WordWrap(true),
            Setting::ThemeDark(false),
            Setting::FormatOnSave(true),
            Setting::VimMode,
        ] {
            assert!(planned.settings.contains(&wanted), "{wanted:?}");
        }
        assert!(planned.settings.iter().any(|s| matches!(
            s,
            Setting::Shortcut {
                action: "palette.quickOpen",
                ..
            }
        )));
        assert_eq!(planned.unmapped.len(), 4, "{:?}", planned.unmapped);
    }

    #[test]
    fn import_never_turns_a_shortcut_into_a_different_one() {
        assert!(
            shortcut("ctrl+shift+p", true).is_none(),
            "Control is not Command"
        );
        assert!(shortcut("cmd+shift+p", true).is_some());
        assert!(shortcut("ctrl+shift+p", false).is_some());
        assert!(shortcut("win+e", false).is_none());
    }

    #[test]
    fn import_trusts_the_extension_list_over_leftover_folders() {
        let (_root, at) = fixture("vim");
        let extensions = at.home.join(".vscode/extensions");
        put(extensions.join("vscodevim.vim-1.0/x"), "");
        assert!(has_vim(&extensions));
        put(extensions.join("extensions.json"), "[]");
        assert!(!has_vim(&extensions));
        put(
            extensions.join("extensions.json"),
            r#"[{"identifier":{"id":"VSCodeVim.vim"}}]"#,
        );
        assert!(has_vim(&extensions));
    }

    #[test]
    fn import_finds_a_flatpak_install() {
        let (_root, at) = fixture("flatpak");
        put(
            at.home
                .join(".var/app/com.visualstudio.code/config/Code/User/settings.json"),
            "{}",
        );
        assert_eq!(detect(&at).len(), 1);
    }

    #[test]
    fn import_finds_nothing_without_an_editor_and_reports_damage() {
        let (_root, at) = fixture("none");
        assert!(detect(&at).is_empty());
        put(at.config.join("Cursor/User/settings.json"), "{ nope");
        let found = detect(&at);
        assert_eq!(found[0].name, "Cursor");
        assert!(plan(&found[0]).is_err());
    }
}
