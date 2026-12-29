//! Which language server serves which language, and whether it is installed.

use std::path::{Path, PathBuf};
use std::time::Duration;

use lumen_core::proc::{self, CaptureLimits, WaitOutcome};

/// How long a `--version` probe may take before the executable counts as broken.
const VERSION_PROBE_TIMEOUT: Duration = Duration::from_secs(2);
/// Most version output kept.
const VERSION_PROBE_CAP_BYTES: usize = 4096;

/// A language server the editor knows how to start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerSpec {
    /// Language ids it serves (`rust`, `typescript`, ...), as the server's `didOpen` names them.
    pub languages: &'static [&'static str],
    /// Executable name looked up on `PATH` and in the usual install folders.
    pub command: &'static str,
    pub args: &'static [&'static str],
    /// How to get it when it is missing.
    pub install: &'static str,
    /// The same for Windows, when [`Self::install`] names a tool Windows lacks.
    pub windows_install: Option<&'static str>,
    /// Run `command --version` before trusting the executable: a `rustup` proxy for a component
    /// that is not installed exists on `PATH` and fails the moment it starts.
    pub probe: bool,
}

const fn spec(
    languages: &'static [&'static str],
    command: &'static str,
    args: &'static [&'static str],
    install: &'static str,
) -> ServerSpec {
    ServerSpec {
        languages,
        command,
        args,
        install,
        windows_install: None,
        probe: false,
    }
}

impl ServerSpec {
    /// How to get the server on Windows (`windows`) or elsewhere.
    #[must_use]
    pub fn install_hint(&self, windows: bool) -> &'static str {
        match self.windows_install {
            Some(hint) if windows => hint,
            _ => self.install,
        }
    }
}

/// The built-in table. A language may have several entries: the first one installed is used, so
/// order is preference.
pub const SERVERS: &[ServerSpec] = &[
    ServerSpec {
        probe: true,
        ..spec(
            &["rust"],
            "rust-analyzer",
            &[],
            "rustup component add rust-analyzer",
        )
    },
    spec(
        &[
            "typescript",
            "javascript",
            "typescriptreact",
            "javascriptreact",
        ],
        "typescript-language-server",
        &["--stdio"],
        "npm install -g typescript typescript-language-server",
    ),
    spec(
        &[
            "typescript",
            "javascript",
            "typescriptreact",
            "javascriptreact",
        ],
        "vtsls",
        &["--stdio"],
        "npm install -g @vtsls/language-server",
    ),
    spec(
        &["python"],
        "pyright-langserver",
        &["--stdio"],
        "npm install -g pyright",
    ),
    spec(
        &["python"],
        "basedpyright-langserver",
        &["--stdio"],
        "pip install basedpyright",
    ),
    spec(&["python"], "pylsp", &[], "pip install python-lsp-server"),
    spec(
        &["go", "gomod"],
        "gopls",
        &[],
        "go install golang.org/x/tools/gopls@latest",
    ),
    ServerSpec {
        windows_install: Some("download the LLVM installer from https://releases.llvm.org"),
        ..spec(
            &["c", "cpp"],
            "clangd",
            &[],
            "brew install llvm   (or your package manager's clangd)",
        )
    },
    spec(
        &["json", "jsonc"],
        "vscode-json-language-server",
        &["--stdio"],
        "npm install -g vscode-langservers-extracted",
    ),
    spec(
        &["html"],
        "vscode-html-language-server",
        &["--stdio"],
        "npm install -g vscode-langservers-extracted",
    ),
    spec(
        &["css", "scss", "less"],
        "vscode-css-language-server",
        &["--stdio"],
        "npm install -g vscode-langservers-extracted",
    ),
    spec(
        &["yaml"],
        "yaml-language-server",
        &["--stdio"],
        "npm install -g yaml-language-server",
    ),
    spec(
        &["toml"],
        "taplo",
        &["lsp", "stdio"],
        "cargo install taplo-cli --locked --features lsp",
    ),
    ServerSpec {
        windows_install: Some(
            "download marksman.exe from https://github.com/artempyanykh/marksman/releases",
        ),
        ..spec(
            &["markdown"],
            "marksman",
            &["server"],
            "brew install marksman",
        )
    },
    spec(
        &["shellscript"],
        "bash-language-server",
        &["start"],
        "npm install -g bash-language-server",
    ),
    spec(
        &["dockerfile"],
        "docker-langserver",
        &["--stdio"],
        "npm install -g dockerfile-language-server-nodejs",
    ),
    ServerSpec {
        windows_install: Some("scoop install lua-language-server"),
        ..spec(
            &["lua"],
            "lua-language-server",
            &[],
            "brew install lua-language-server",
        )
    },
    ServerSpec {
        windows_install: Some("see https://zigtools.org/zls/install/"),
        ..spec(&["zig"], "zls", &[], "brew install zls")
    },
    ServerSpec {
        windows_install: Some("see https://github.com/eclipse-jdtls/eclipse.jdt.ls"),
        ..spec(&["java"], "jdtls", &[], "brew install jdtls")
    },
    ServerSpec {
        windows_install: Some("see https://github.com/fwcd/kotlin-language-server"),
        ..spec(
            &["kotlin"],
            "kotlin-language-server",
            &[],
            "brew install kotlin-language-server",
        )
    },
    spec(
        &["swift"],
        "sourcekit-lsp",
        &[],
        "install Xcode or a Swift toolchain (ships sourcekit-lsp)",
    ),
    spec(
        &["ruby"],
        "solargraph",
        &["stdio"],
        "gem install solargraph",
    ),
    spec(
        &["php"],
        "intelephense",
        &["--stdio"],
        "npm install -g intelephense",
    ),
    spec(
        &["csharp"],
        "csharp-ls",
        &[],
        "dotnet tool install -g csharp-ls",
    ),
];

/// The preferred spec for a language id.
pub fn spec_for(language: &str) -> Option<&'static ServerSpec> {
    specs_for(language).next()
}

/// Every known server for a language id, most preferred first.
pub fn specs_for(language: &str) -> impl Iterator<Item = &'static ServerSpec> {
    let language = language.to_owned();
    SERVERS
        .iter()
        .filter(move |spec| spec.languages.contains(&language.as_str()))
}

/// The language id a file is sent to a server as (the names VS Code and the servers use), from
/// its name. `plaintext` when nothing is known.
pub fn language_id(path: &Path) -> &'static str {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default();
    match name {
        "Dockerfile" | "Containerfile" => return "dockerfile",
        "go.mod" => return "gomod",
        ".bashrc" | ".zshrc" | ".profile" | ".bash_profile" => return "shellscript",
        _ => {}
    }
    match path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "rs" => "rust",
        "ts" | "mts" | "cts" => "typescript",
        "tsx" => "typescriptreact",
        "js" | "mjs" | "cjs" => "javascript",
        "jsx" => "javascriptreact",
        "py" | "pyi" => "python",
        "go" => "go",
        "c" | "h" => "c",
        "cpp" | "cc" | "cxx" | "hpp" | "hh" | "hxx" => "cpp",
        "json" => "json",
        "jsonc" => "jsonc",
        "html" | "htm" => "html",
        "css" => "css",
        "scss" => "scss",
        "less" => "less",
        "yaml" | "yml" => "yaml",
        "toml" => "toml",
        "md" | "markdown" => "markdown",
        "sh" | "bash" | "zsh" => "shellscript",
        "lua" => "lua",
        "zig" => "zig",
        "java" => "java",
        "kt" | "kts" => "kotlin",
        "swift" => "swift",
        "rb" => "ruby",
        "php" => "php",
        "cs" => "csharp",
        _ => "plaintext",
    }
}

/// Where the lookup for `command` found it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Detection {
    Found {
        spec: &'static ServerSpec,
        path: PathBuf,
    },
    /// No server is known for the language.
    Unsupported,
    /// A server is known but not installed.
    Missing { spec: &'static ServerSpec },
}

impl Detection {
    /// The sentence the user reads when the server is not there.
    pub fn message(&self, language: &str) -> Option<String> {
        match self {
            Self::Found { .. } => None,
            Self::Unsupported => Some(format!(
                "No language server is configured for {language} files"
            )),
            Self::Missing { spec } => Some(format!(
                "{} is not installed, so {language} has no language features · {}",
                spec.command,
                spec.install_hint(cfg!(windows))
            )),
        }
    }
}

/// Look `command` up in `path_var` (a `PATH`-style list), then in the folders tools usually land
/// in, then in the workspace's `node_modules/.bin`.
pub fn find_executable(
    command: &str,
    path_var: &str,
    extra: &[PathBuf],
    workspace: &Path,
) -> Option<PathBuf> {
    let dirs = std::env::split_paths(path_var)
        .chain(extra.iter().cloned())
        .chain(std::iter::once(workspace.join("node_modules/.bin")));
    for dir in dirs {
        for name in candidate_names(command) {
            let candidate = dir.join(&name);
            if is_executable(&candidate) {
                return Some(candidate);
            }
        }
    }
    None
}

fn candidate_names(command: &str) -> Vec<String> {
    if cfg!(windows) {
        vec![
            format!("{command}.exe"),
            format!("{command}.cmd"),
            command.to_owned(),
        ]
    } else {
        vec![command.to_owned()]
    }
}

fn is_executable(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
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

/// Folders where language servers are commonly installed.
pub fn common_install_dirs(home: Option<&Path>) -> Vec<PathBuf> {
    let mut dirs = vec![
        PathBuf::from("/opt/homebrew/bin"),
        PathBuf::from("/usr/local/bin"),
    ];
    if let Some(home) = home {
        dirs.push(home.join(".cargo/bin"));
        dirs.push(home.join(".local/bin"));
        dirs.push(home.join("go/bin"));
    }
    dirs
}

/// Detect the server for `language` using the process environment.
pub fn detect(language: &str, workspace: &Path) -> Detection {
    let path_var = proc::login_env::var(lumen_core::env::PATH).unwrap_or_default();
    let home = proc::login_env::var_os(lumen_core::env::HOME)
        .or_else(|| proc::login_env::var_os(lumen_core::env::USERPROFILE))
        .map(PathBuf::from);
    detect_language_with(
        language,
        &path_var,
        &common_install_dirs(home.as_deref()),
        workspace,
    )
}

/// [`detect`] with the search path given (tests): the first known server that is installed (and
/// starts, for specs that ask to be probed), else the preferred one as missing.
pub fn detect_language_with(
    language: &str,
    path_var: &str,
    extra: &[PathBuf],
    workspace: &Path,
) -> Detection {
    let mut first = None;
    for spec in specs_for(language) {
        first.get_or_insert(spec);
        if let found @ Detection::Found { .. } = detect_with(spec, path_var, extra, workspace) {
            return found;
        }
    }
    match first {
        Some(spec) => Detection::Missing { spec },
        None => Detection::Unsupported,
    }
}

/// One server spec: found when its executable is on the search path (and answers `--version`
/// when the spec asks for that).
pub fn detect_with(
    spec: &'static ServerSpec,
    path_var: &str,
    extra: &[PathBuf],
    workspace: &Path,
) -> Detection {
    match find_executable(spec.command, path_var, extra, workspace) {
        Some(path) if !spec.probe || answers_version(&path) => Detection::Found { spec, path },
        _ => Detection::Missing { spec },
    }
}

fn answers_version(path: &Path) -> bool {
    let mut command = proc::command(path);
    proc::withhold_lumen_secrets(&mut command);
    command
        .arg("--version")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    let Ok(mut child) = proc::spawn_group(&mut command) else {
        return false;
    };
    let captured = proc::capture(
        &mut child,
        CaptureLimits {
            timeout: VERSION_PROBE_TIMEOUT,
            max_bytes: VERSION_PROBE_CAP_BYTES,
            grace: Duration::from_millis(100),
            timeout_grace: Duration::from_millis(100),
        },
    );
    matches!(captured.outcome, WaitOutcome::Exited(status) if status.success())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_hints_never_name_homebrew() {
        for spec in SERVERS {
            let hint = spec.install_hint(true);
            assert!(!hint.contains("brew "), "{}: {hint}", spec.command);
            assert_eq!(spec.install_hint(false), spec.install, "{}", spec.command);
        }
    }

    #[test]
    fn every_listed_language_resolves_and_unknown_ones_do_not() {
        for language in [
            "rust",
            "typescript",
            "javascript",
            "python",
            "go",
            "c",
            "cpp",
        ] {
            assert!(spec_for(language).is_some(), "{language}");
        }
        assert!(spec_for("plaintext").is_none());
        assert_eq!(spec_for("rust").map(|s| s.command), Some("rust-analyzer"));
        assert_eq!(spec_for("javascript"), spec_for("typescript"));
        assert_eq!(spec_for("typescriptreact"), spec_for("typescript"));
    }

    #[cfg(unix)]
    #[test]
    fn detection_searches_path_extra_folders_and_the_workspace_bin() {
        use std::os::unix::fs::PermissionsExt;
        let root = std::env::temp_dir().join(format!("lumen-lsp-detect-{}", std::process::id()));
        let bin = root.join("bin");
        let local = root.join("ws/node_modules/.bin");
        std::fs::create_dir_all(&bin).expect("dir");
        std::fs::create_dir_all(&local).expect("dir");
        let spec = spec_for("go").expect("go");
        let fake = bin.join("gopls");
        std::fs::write(&fake, "#!/bin/sh\n").expect("write");
        assert_eq!(
            detect_with(spec, "/nonexistent", &[], &root),
            Detection::Missing { spec }
        );
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o644)).expect("chmod");
        assert_eq!(
            detect_with(spec, bin.to_str().unwrap_or(""), &[], &root),
            Detection::Missing { spec },
            "not executable"
        );
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        assert_eq!(
            detect_with(spec, bin.to_str().unwrap_or(""), &[], &root),
            Detection::Found {
                spec,
                path: fake.clone()
            }
        );
        assert_eq!(
            detect_with(spec, "/nonexistent", std::slice::from_ref(&bin), &root),
            Detection::Found { spec, path: fake }
        );
        let ts = spec_for("typescript").expect("ts");
        let tsls = local.join("typescript-language-server");
        std::fs::write(&tsls, "").expect("write");
        std::fs::set_permissions(&tsls, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        assert!(matches!(
            detect_with(ts, "/nonexistent", &[], &root.join("ws")),
            Detection::Found { .. }
        ));
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[cfg(all(test, unix))]
mod env_secret_tests {
    use super::*;
    use crate::env_probe::{assert_clean, env_dumper, rerun_with_secrets};

    #[test]
    fn a_version_probe_gets_no_lumen_secret() {
        if rerun_with_secrets(module_path!(), "a_version_probe_gets_no_lumen_secret") {
            return;
        }
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-env", "editor");
        let program = env_dumper(&dir);
        answers_version(&program);
        assert_clean(&dir);
    }
}
