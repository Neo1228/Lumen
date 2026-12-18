//! View-model types of the file explorer: inline input mode, Open-in apps and selection mode.

use std::path::Path;

/// Which inline input is open in the tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InlineMode {
    Rename,
    NewFile,
    NewFolder,
}

/// The inline input as the view draws it: mode, target path (the renamed path or the parent
/// folder for a new entry) and the text typed so far.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileInlineView {
    pub mode: InlineMode,
    pub target: String,
    pub text: String,
}

/// One selectable app of the "Open in" submenu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenInApp {
    VsCode,
    Zed,
    Cursor,
    Xcode,
}

impl OpenInApp {
    pub const ALL: [Self; 4] = [Self::VsCode, Self::Zed, Self::Cursor, Self::Xcode];

    pub fn label(self) -> &'static str {
        match self {
            Self::VsCode => "VS Code",
            Self::Zed => "Zed",
            Self::Cursor => "Cursor",
            Self::Xcode => "Xcode",
        }
    }

    /// The macOS application name handed to `open -a`.
    pub fn mac_app(self) -> &'static str {
        match self {
            Self::VsCode => "Visual Studio Code",
            Self::Zed => "Zed",
            Self::Cursor => "Cursor",
            Self::Xcode => "Xcode",
        }
    }

    /// Command-line launcher on systems without `open -a`.
    fn cli(self) -> &'static str {
        match self {
            Self::VsCode => "code",
            Self::Zed => "zed",
            Self::Cursor => "cursor",
            Self::Xcode => "xed",
        }
    }

    /// The program and arguments that open `path` in this app (`open -a <App> <path>` on macOS).
    pub fn launch_args(self, path: &Path) -> Vec<String> {
        let path = path.display().to_string();
        if cfg!(target_os = "macos") {
            vec!["-a".to_owned(), self.mac_app().to_owned(), path]
        } else {
            vec![path]
        }
    }

    pub(super) fn program(self) -> &'static str {
        if cfg!(target_os = "macos") {
            "open"
        } else {
            self.cli()
        }
    }
}

/// Selection mode of a row click or keyboard move.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectMode {
    Single,
    Toggle,
    Range,
}
