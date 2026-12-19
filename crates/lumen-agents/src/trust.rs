//! Folder-trust writers: pre-accept the "do you trust this folder?" prompt of an agent CLI so it
//! cannot swallow a pasted prompt.
//!
//! This edits another program's configuration, so it is opt-in (the caller checks the setting
//! and shows [`describe`] first) and conservative:
//!
//! * the folder must not be a filesystem root, the home folder or one of its ancestors (agents
//!   extend folder trust to every descendant);
//! * a file that cannot be parsed is left alone (the agent will simply ask);
//! * an explicit "untrusted" decision of the user is respected;
//! * every other key, comment and the order of the document are preserved where the format
//!   allows (TOML via `toml_edit`, JSONC through a span editor; plain JSON objects through
//!   `serde_json`, whose key order is alphabetical);
//! * the first edit of an existing file keeps a `<file>.lumen-backup` copy;
//! * files are written atomically and owner-only.

use std::path::{Path, PathBuf};

use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use toml_edit::{DocumentMut, Item, Table, value};

use crate::jsonc;
use crate::spec::{AgentSpec, Platform, TrustKind};

/// Where trust is written from.
#[derive(Clone, Copy, Debug)]
pub struct TrustContext<'a> {
    /// The home folder the agent resolves `~` to.
    pub home: &'a Path,
    /// The environment the agent will start with (config-dir overrides live here).
    pub env: &'a [(String, String)],
    pub platform: Platform,
    /// Unix seconds, written into agents that record when trust was granted.
    pub now_secs: u64,
}

impl TrustContext<'_> {
    fn var(&self, name: &str) -> Option<&str> {
        self.env
            .iter()
            .rev()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.trim())
            .filter(|value| !value.is_empty())
    }

    /// An absolute directory from an env override; `~/x` expands against home.
    fn dir_override(&self, name: &str) -> Option<PathBuf> {
        let raw = self.var(name)?;
        if let Some(rest) = raw.strip_prefix("~/") {
            return Some(self.home.join(rest));
        }
        let path = Path::new(raw);
        path.is_absolute().then(|| path.to_path_buf())
    }
}

/// What a grant did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Trust was written to this file.
    Granted(PathBuf),
    /// The folder was already trusted.
    Unchanged,
    Skipped(SkipReason),
}

/// Why nothing was written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SkipReason {
    /// The folder is a root, the home folder or an ancestor of it.
    TooBroad,
    /// The agent's config could not be parsed; it is left as it is.
    Unparseable(PathBuf),
    /// The user marked the folder untrusted in the agent.
    UserDeclined,
    /// The agent has no folder-trust prompt to pre-accept.
    NoTrustPrompt,
}

/// A failed write.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrustError {
    pub path: PathBuf,
    pub message: String,
}

impl std::fmt::Display for TrustError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.path.display(), self.message)
    }
}

impl std::error::Error for TrustError {}

fn err(path: &Path, message: impl ToString) -> TrustError {
    TrustError {
        path: path.to_path_buf(),
        message: message.to_string(),
    }
}

/// The folder as an agent stores it: resolved symlinks, no Windows verbatim prefix.
#[must_use]
pub fn canonical_folder(folder: &Path) -> PathBuf {
    let resolved = std::fs::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf());
    let text = resolved.to_string_lossy();
    match text.strip_prefix(r"\\?\") {
        Some(rest) if !rest.starts_with("UNC\\") => PathBuf::from(rest),
        _ => resolved,
    }
}

/// True for filesystem roots, `home` and any ancestor of `home`.
#[must_use]
pub fn too_broad(folder: &Path, home: &Path) -> bool {
    let folder = canonical_folder(folder);
    let home = canonical_folder(home);
    folder.parent().is_none() || home.starts_with(&folder)
}

/// Every file `kind` would write for `ctx`, for the consent text.
#[must_use]
pub fn config_files(kind: TrustKind, folder: &Path, ctx: &TrustContext<'_>) -> Vec<PathBuf> {
    match kind {
        TrustKind::Claude => vec![claude_config_file(ctx)],
        TrustKind::Codex => vec![codex_home(ctx).join("config.toml")],
        TrustKind::Cursor => vec![cursor_trust_file(&canonical_folder(folder), ctx)],
        TrustKind::Copilot => vec![copilot_config_file(ctx)],
        TrustKind::Antigravity => vec![
            ctx.home
                .join(".gemini")
                .join("antigravity-cli")
                .join("settings.json"),
        ],
        TrustKind::Qoder => vec![ctx.home.join(".qoder").join("settings.json")],
        TrustKind::QoderCn => vec![ctx.home.join(".qoder-cn").join("settings.json")],
        TrustKind::QwenCode => vec![qwen_config_dir(ctx).join("settings.json")],
        TrustKind::Kimi => vec![kimi_trust_file(&canonical_folder(folder), ctx)],
    }
}

/// A one-line statement of what [`grant`] writes, shown before the user opts in.
#[must_use]
pub fn describe(kind: TrustKind, folder: &Path, ctx: &TrustContext<'_>) -> String {
    let files: Vec<String> = config_files(kind, folder, ctx)
        .iter()
        .map(|p| p.display().to_string())
        .collect();
    format!(
        "Mark {} as trusted in {}.",
        canonical_folder(folder).display(),
        files.join(", ")
    )
}

/// Pre-accept the trust prompt of `spec` for `folder`. A spec without a trust prompt skips.
pub fn grant_for(
    spec: &AgentSpec,
    folder: &Path,
    ctx: &TrustContext<'_>,
) -> Result<Outcome, TrustError> {
    match spec.trust {
        Some(kind) => grant(kind, folder, ctx),
        None => Ok(Outcome::Skipped(SkipReason::NoTrustPrompt)),
    }
}

/// Pre-accept the trust prompt of `kind` for `folder`.
pub fn grant(
    kind: TrustKind,
    folder: &Path,
    ctx: &TrustContext<'_>,
) -> Result<Outcome, TrustError> {
    if too_broad(folder, ctx.home) {
        return Ok(Outcome::Skipped(SkipReason::TooBroad));
    }
    let folder = canonical_folder(folder);
    match kind {
        TrustKind::Claude => grant_claude(&folder, ctx),
        TrustKind::Codex => grant_codex(&folder, ctx),
        TrustKind::Cursor => grant_cursor(&folder, ctx),
        TrustKind::Copilot => {
            let path = copilot_config_file(ctx);
            grant_json_array(&path, &["trustedFolders"], &folder)
        }
        TrustKind::Antigravity => {
            let path = config_files(kind, &folder, ctx).remove(0);
            grant_json_array(&path, &["trustedWorkspaces"], &folder)
        }
        TrustKind::Qoder | TrustKind::QoderCn | TrustKind::QwenCode => {
            let path = config_files(kind, &folder, ctx).remove(0);
            grant_json_array(&path, &["permissions", "trustDirectories"], &folder)
        }
        TrustKind::Kimi => grant_kimi(&folder, ctx),
    }
}

// ----- shared file plumbing ---------------------------------------------------------------

fn read_text(path: &Path) -> Result<Option<String>, TrustError> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        // Not UTF-8 or unreadable: treat as damaged, never overwrite.
        Err(e) => Err(err(path, e)),
    }
}

fn backup_once(path: &Path) {
    let mut name = path.as_os_str().to_owned();
    name.push(".lumen-backup");
    let backup = PathBuf::from(name);
    if backup.exists() {
        return;
    }
    if let Ok(bytes) = std::fs::read(path) {
        let _ = lumen_core::fsutil::write_private(&backup, bytes);
    }
}

fn write_file(path: &Path, text: &str, existed: bool) -> Result<(), TrustError> {
    if let Some(parent) = path.parent()
        && !parent.exists()
    {
        lumen_core::fsutil::ensure_private_dir(parent).map_err(|e| err(path, e))?;
    }
    if existed {
        backup_once(path);
    }
    lumen_core::fsutil::write_private(path, text).map_err(|e| err(path, e))
}

fn folder_key(folder: &Path, platform: Platform) -> String {
    let text = folder.to_string_lossy().into_owned();
    if platform == Platform::Windows {
        text.replace('\\', "/")
    } else {
        text
    }
}

fn iso_utc(secs: u64) -> String {
    let days = i64::try_from(secs / 86_400).unwrap_or(0) + 719_468;
    let rem = secs % 86_400;
    let era = days.div_euclid(146_097);
    let doe = days.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.000Z",
        rem / 3_600,
        rem % 3_600 / 60,
        rem % 60
    )
}

// ----- Claude -----------------------------------------------------------------------------

fn claude_config_file(ctx: &TrustContext<'_>) -> PathBuf {
    let dir = ctx.dir_override("CLAUDE_CONFIG_DIR");
    let suffix = if ctx.var("CLAUDE_CODE_CUSTOM_OAUTH_URL").is_some() {
        "-custom-oauth"
    } else {
        ""
    };
    let primary = dir
        .clone()
        .unwrap_or_else(|| ctx.home.to_path_buf())
        .join(format!(".claude{suffix}.json"));
    let legacy = dir
        .unwrap_or_else(|| ctx.home.join(".claude"))
        .join(".config.json");
    let size = |p: &Path| {
        std::fs::metadata(p)
            .ok()
            .filter(|m| m.is_file())
            .map(|m| m.len())
    };
    // Claude 2.1 reads the legacy file only while it holds data and the primary does not.
    match (size(&legacy), size(&primary)) {
        (Some(l), None | Some(0)) if l > 0 => legacy,
        _ => primary,
    }
}

fn grant_claude(folder: &Path, ctx: &TrustContext<'_>) -> Result<Outcome, TrustError> {
    let path = claude_config_file(ctx);
    let text = read_text(&path)?;
    let existed = text.is_some();
    let mut root: Value = match text.as_deref().map(str::trim) {
        None | Some("") => Value::Object(Map::new()),
        Some(body) => match serde_json::from_str(body.strip_prefix('\u{feff}').unwrap_or(body)) {
            Ok(value) => value,
            Err(_) => return Ok(Outcome::Skipped(SkipReason::Unparseable(path))),
        },
    };
    let Some(object) = root.as_object_mut() else {
        return Ok(Outcome::Skipped(SkipReason::Unparseable(path)));
    };
    let projects = object
        .entry("projects")
        .or_insert_with(|| Value::Object(Map::new()));
    let Some(projects) = projects.as_object_mut() else {
        return Ok(Outcome::Skipped(SkipReason::Unparseable(path)));
    };
    let entry = projects
        .entry(folder_key(folder, ctx.platform))
        .or_insert_with(|| Value::Object(Map::new()));
    let Some(entry) = entry.as_object_mut() else {
        return Ok(Outcome::Skipped(SkipReason::Unparseable(path)));
    };
    if entry.get("hasTrustDialogAccepted").and_then(Value::as_bool) == Some(true) {
        return Ok(Outcome::Unchanged);
    }
    entry.insert("hasTrustDialogAccepted".into(), Value::Bool(true));
    let mut out = serde_json::to_string_pretty(&root).map_err(|e| err(&path, e))?;
    out.push('\n');
    write_file(&path, &out, existed)?;
    Ok(Outcome::Granted(path))
}

// ----- Codex ------------------------------------------------------------------------------

fn codex_home(ctx: &TrustContext<'_>) -> PathBuf {
    ctx.dir_override("CODEX_HOME")
        .unwrap_or_else(|| ctx.home.join(".codex"))
}

fn grant_codex(folder: &Path, ctx: &TrustContext<'_>) -> Result<Outcome, TrustError> {
    let path = codex_home(ctx).join("config.toml");
    let text = read_text(&path)?;
    let existed = text.is_some();
    let body = text.unwrap_or_default();
    let body_no_bom = body.strip_prefix('\u{feff}').unwrap_or(&body);
    let Ok(mut doc) = body_no_bom.parse::<DocumentMut>() else {
        return Ok(Outcome::Skipped(SkipReason::Unparseable(path)));
    };
    let key = folder_key(folder, ctx.platform);
    let projects = doc.entry("projects").or_insert_with(|| {
        let mut table = Table::new();
        table.set_implicit(true);
        Item::Table(table)
    });
    let Some(projects) = projects.as_table_like_mut() else {
        return Ok(Outcome::Skipped(SkipReason::Unparseable(path)));
    };
    if let Some(entry) = projects.get_mut(&key) {
        let Some(entry) = entry.as_table_like_mut() else {
            return Ok(Outcome::Skipped(SkipReason::Unparseable(path)));
        };
        match entry.get("trust_level").and_then(Item::as_str) {
            Some("trusted") => return Ok(Outcome::Unchanged),
            Some("untrusted") => return Ok(Outcome::Skipped(SkipReason::UserDeclined)),
            _ => {
                entry.insert("trust_level", value("trusted"));
            }
        }
    } else {
        let mut table = Table::new();
        table.insert("trust_level", value("trusted"));
        projects.insert(&key, Item::Table(table));
    }
    write_file(&path, &doc.to_string(), existed)?;
    Ok(Outcome::Granted(path))
}

// ----- Cursor -----------------------------------------------------------------------------

/// Mirrors cursor-agent's project directory name: runs of non-alphanumerics become one dash.
#[must_use]
pub fn cursor_workspace_slug(path: &str) -> String {
    let mut out = String::new();
    let mut dash = false;
    for ch in path.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch);
            dash = false;
        } else if !dash {
            out.push('-');
            dash = true;
        }
    }
    out.trim_matches('-').to_owned()
}

fn cursor_trust_file(folder: &Path, ctx: &TrustContext<'_>) -> PathBuf {
    ctx.home
        .join(".cursor")
        .join("projects")
        .join(cursor_workspace_slug(&folder.to_string_lossy()))
        .join(".workspace-trusted")
}

fn grant_cursor(folder: &Path, ctx: &TrustContext<'_>) -> Result<Outcome, TrustError> {
    let path = cursor_trust_file(folder, ctx);
    if path.exists() {
        return Ok(Outcome::Unchanged);
    }
    let payload = serde_json::json!({
        "trustedAt": iso_utc(ctx.now_secs),
        "workspacePath": folder.to_string_lossy(),
    });
    let mut text = serde_json::to_string_pretty(&payload).map_err(|e| err(&path, e))?;
    text.push('\n');
    write_file(&path, &text, false)?;
    Ok(Outcome::Granted(path))
}

// ----- Copilot / Antigravity / Qoder / Qwen: a string array inside a JSON(C) file ---------------

fn copilot_config_file(ctx: &TrustContext<'_>) -> PathBuf {
    ctx.dir_override("COPILOT_HOME")
        .unwrap_or_else(|| ctx.home.join(".copilot"))
        .join("config.json")
}

fn qwen_config_dir(ctx: &TrustContext<'_>) -> PathBuf {
    if let Some(dir) = ctx.dir_override("QWEN_CONFIG_DIR") {
        return dir;
    }
    if let Some(dir) = ctx.dir_override("QWEN_CLI_HOME") {
        return dir.join(".qwen");
    }
    ctx.dir_override("QWEN_HOME")
        .unwrap_or_else(|| ctx.home.join(".qwen"))
}

fn grant_json_array(path: &Path, key_path: &[&str], folder: &Path) -> Result<Outcome, TrustError> {
    let entry = folder.to_string_lossy().into_owned();
    let text = read_text(path)?;
    let existed = text.is_some();
    let body = text.unwrap_or_default();
    if !body.trim().is_empty() {
        let Some(parsed) = jsonc::parse(&body) else {
            return Ok(Outcome::Skipped(SkipReason::Unparseable(
                path.to_path_buf(),
            )));
        };
        let mut cursor = &parsed;
        for key in key_path {
            match cursor.get(key) {
                Some(next) => cursor = next,
                None => break,
            }
        }
        if let Some(list) = cursor.as_array()
            && list
                .iter()
                .filter_map(Value::as_str)
                .any(|existing| canonical_folder(Path::new(existing)) == folder)
        {
            return Ok(Outcome::Unchanged);
        }
    }
    let edited = match jsonc::append_to_string_array(&body, key_path, &entry) {
        Ok(text) => text,
        Err(_) => {
            return Ok(Outcome::Skipped(SkipReason::Unparseable(
                path.to_path_buf(),
            )));
        }
    };
    write_file(path, &edited, existed)?;
    Ok(Outcome::Granted(path.to_path_buf()))
}

// ----- Kimi -------------------------------------------------------------------------------

fn kimi_trust_file(folder: &Path, ctx: &TrustContext<'_>) -> PathBuf {
    let home = ctx
        .dir_override("KIMI_CODE_HOME")
        .unwrap_or_else(|| ctx.home.join(".kimi-code"));
    home.join("workspace-trust")
        .join(kimi_trust_key(folder, ctx.platform))
}

/// Kimi's `wd_<slug>_<sha256(root)[..12]>`: the slug is the last path part, lowercased.
#[must_use]
pub fn kimi_trust_key(root: &Path, platform: Platform) -> String {
    let slashed = root.to_string_lossy().replace('\\', "/");
    let trimmed = slashed.trim_end_matches('/');
    let drive_or_unc = {
        let b = trimmed.as_bytes();
        (b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':') || trimmed.starts_with("//")
    };
    let normalized = if drive_or_unc {
        trimmed.to_lowercase()
    } else {
        trimmed.to_owned()
    };
    let last = normalized
        .rsplit('/')
        .next()
        .unwrap_or_default()
        .to_lowercase();
    let mut slug = String::new();
    let mut dash = false;
    for ch in last.chars() {
        if ch.is_ascii_alphanumeric() || ch == '.' || ch == '_' || ch == '-' {
            slug.push(ch);
            dash = false;
        } else if !dash {
            slug.push('-');
            dash = true;
        }
    }
    let slug: String = slug.trim_matches('-').chars().take(40).collect();
    let slug = slug.trim_matches('-');
    let name = if slug.is_empty() || slug == "." || slug == ".." {
        "workspace"
    } else {
        slug
    };
    let _ = platform;
    let digest = Sha256::digest(normalized.as_bytes());
    let hex: String = digest.iter().take(6).map(|b| format!("{b:02x}")).collect();
    format!("wd_{name}_{hex}")
}

fn grant_kimi(folder: &Path, ctx: &TrustContext<'_>) -> Result<Outcome, TrustError> {
    let path = kimi_trust_file(folder, ctx);
    if path.exists() {
        return Ok(Outcome::Unchanged);
    }
    let payload = serde_json::json!({
        "root": folder.to_string_lossy(),
        "trustedAt": ctx.now_secs.saturating_mul(1_000),
    });
    let text = serde_json::to_string(&payload).map_err(|e| err(&path, e))?;
    write_file(&path, &text, false)?;
    Ok(Outcome::Granted(path))
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_core::testutil::temp_dir;

    struct Fixture {
        _root: lumen_core::testutil::TestDir,
        home: PathBuf,
        project: PathBuf,
    }

    fn fixture() -> Fixture {
        let root = temp_dir("agent-trust");
        let home = root.join("home");
        let project = root.join("work").join("My Project");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(&project).unwrap();
        Fixture {
            home: canonical_folder(&home),
            project: canonical_folder(&project),
            _root: root,
        }
    }

    fn ctx<'a>(f: &'a Fixture, env: &'a [(String, String)]) -> TrustContext<'a> {
        TrustContext {
            home: &f.home,
            env,
            platform: Platform::Linux,
            now_secs: 1_700_000_000,
        }
    }

    fn granted(outcome: Result<Outcome, TrustError>) -> PathBuf {
        match outcome.unwrap() {
            Outcome::Granted(path) => path,
            other => panic!("expected a grant, got {other:?}"),
        }
    }

    #[test]
    fn claude_creates_then_merges_and_keeps_other_projects() {
        let f = fixture();
        let path = granted(grant(TrustKind::Claude, &f.project, &ctx(&f, &[])));
        assert_eq!(path, f.home.join(".claude.json"));
        let value: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let key = f.project.to_string_lossy().into_owned();
        assert_eq!(value["projects"][&key]["hasTrustDialogAccepted"], true);
        // Second call is a no-op.
        assert_eq!(
            grant(TrustKind::Claude, &f.project, &ctx(&f, &[])).unwrap(),
            Outcome::Unchanged
        );
        // Existing data and a second project survive; a backup of the first edit exists.
        let other = f.project.parent().unwrap().join("other");
        std::fs::create_dir_all(&other).unwrap();
        let other = canonical_folder(&other);
        std::fs::write(
            &path,
            r#"{"numStartups": 7, "projects": {"/x": {"allowedTools": ["a"], "hasTrustDialogAccepted": false}}}"#,
        )
        .unwrap();
        granted(grant(TrustKind::Claude, &other, &ctx(&f, &[])));
        let value: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(value["numStartups"], 7);
        assert_eq!(value["projects"]["/x"]["allowedTools"][0], "a");
        assert!(path.with_file_name(".claude.json.lumen-backup").exists());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }

    #[test]
    fn claude_honours_config_dir_and_refuses_damaged_files() {
        let f = fixture();
        let dir = f.home.join("alt-claude");
        let env = vec![(
            "CLAUDE_CONFIG_DIR".to_owned(),
            dir.to_string_lossy().into_owned(),
        )];
        let path = granted(grant(TrustKind::Claude, &f.project, &ctx(&f, &env)));
        assert_eq!(path, dir.join(".claude.json"));
        std::fs::write(&path, "{not json").unwrap();
        let outcome = grant(TrustKind::Claude, &f.project, &ctx(&f, &env)).unwrap();
        assert_eq!(
            outcome,
            Outcome::Skipped(SkipReason::Unparseable(path.clone()))
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{not json");
    }

    #[test]
    fn codex_adds_a_project_table_and_keeps_comments() {
        let f = fixture();
        let config = f.home.join(".codex").join("config.toml");
        std::fs::create_dir_all(config.parent().unwrap()).unwrap();
        std::fs::write(
            &config,
            "# my codex\nmodel = \"gpt-5\"\n\n[projects.\"/other\"]\ntrust_level = \"trusted\"\n",
        )
        .unwrap();
        granted(grant(TrustKind::Codex, &f.project, &ctx(&f, &[])));
        let text = std::fs::read_to_string(&config).unwrap();
        assert!(text.starts_with("# my codex\nmodel = \"gpt-5\""));
        let doc: DocumentMut = text.parse().unwrap();
        let key = f.project.to_string_lossy().into_owned();
        assert_eq!(
            doc["projects"][&key]["trust_level"].as_str(),
            Some("trusted")
        );
        assert_eq!(
            doc["projects"]["/other"]["trust_level"].as_str(),
            Some("trusted")
        );
        assert!(text.contains("[projects.\"/other\"]"));
        assert_eq!(
            grant(TrustKind::Codex, &f.project, &ctx(&f, &[])).unwrap(),
            Outcome::Unchanged
        );
    }

    #[test]
    fn codex_respects_an_explicit_untrusted_and_a_broken_file() {
        let f = fixture();
        let config = f.home.join(".codex").join("config.toml");
        std::fs::create_dir_all(config.parent().unwrap()).unwrap();
        let key = f.project.to_string_lossy().into_owned();
        std::fs::write(
            &config,
            format!("[projects.\"{key}\"]\ntrust_level = \"untrusted\"\n"),
        )
        .unwrap();
        assert_eq!(
            grant(TrustKind::Codex, &f.project, &ctx(&f, &[])).unwrap(),
            Outcome::Skipped(SkipReason::UserDeclined)
        );
        std::fs::write(&config, "model = ").unwrap();
        assert!(matches!(
            grant(TrustKind::Codex, &f.project, &ctx(&f, &[])).unwrap(),
            Outcome::Skipped(SkipReason::Unparseable(_))
        ));
        assert_eq!(std::fs::read_to_string(&config).unwrap(), "model = ");
    }

    #[test]
    fn codex_home_env_moves_the_config() {
        let f = fixture();
        let alt = f.home.join("codex-alt");
        let env = vec![("CODEX_HOME".to_owned(), alt.to_string_lossy().into_owned())];
        let path = granted(grant(TrustKind::Codex, &f.project, &ctx(&f, &env)));
        assert_eq!(path, alt.join("config.toml"));
    }

    #[test]
    fn cursor_writes_a_marker_named_after_the_folder() {
        let f = fixture();
        let path = granted(grant(TrustKind::Cursor, &f.project, &ctx(&f, &[])));
        let slug = cursor_workspace_slug(&f.project.to_string_lossy());
        assert_eq!(
            path,
            f.home
                .join(".cursor")
                .join("projects")
                .join(&slug)
                .join(".workspace-trusted")
        );
        let value: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(value["trustedAt"], "2023-11-14T22:13:20.000Z");
        assert_eq!(
            value["workspacePath"].as_str(),
            Some(f.project.to_string_lossy().as_ref())
        );
        assert_eq!(
            grant(TrustKind::Cursor, &f.project, &ctx(&f, &[])).unwrap(),
            Outcome::Unchanged
        );
    }

    #[test]
    fn cursor_slug_collapses_separators() {
        assert_eq!(
            cursor_workspace_slug("/Users/me/My Project (x)/"),
            "Users-me-My-Project-x"
        );
    }

    #[test]
    fn copilot_edits_jsonc_in_place() {
        let f = fixture();
        let config = f.home.join(".copilot").join("config.json");
        std::fs::create_dir_all(config.parent().unwrap()).unwrap();
        std::fs::write(
            &config,
            "// User settings belong in settings.json.\n{\n  \"model\": \"gpt-5\",\n  \"trustedFolders\": [\n    \"/old\"\n  ]\n}\n",
        )
        .unwrap();
        granted(grant(TrustKind::Copilot, &f.project, &ctx(&f, &[])));
        let text = std::fs::read_to_string(&config).unwrap();
        assert!(text.starts_with("// User settings belong in settings.json.\n"));
        let value = jsonc::parse(&text).unwrap();
        assert_eq!(value["trustedFolders"][0], "/old");
        assert_eq!(
            value["trustedFolders"][1].as_str(),
            Some(f.project.to_string_lossy().as_ref())
        );
        assert_eq!(value["model"], "gpt-5");
        assert_eq!(
            grant(TrustKind::Copilot, &f.project, &ctx(&f, &[])).unwrap(),
            Outcome::Unchanged
        );
    }

    #[test]
    fn copilot_home_env_moves_the_config() {
        let f = fixture();
        let alt = f.home.join("cp");
        let env = vec![(
            "COPILOT_HOME".to_owned(),
            alt.to_string_lossy().into_owned(),
        )];
        let path = granted(grant(TrustKind::Copilot, &f.project, &ctx(&f, &env)));
        assert_eq!(path, alt.join("config.json"));
    }

    #[test]
    fn antigravity_qoder_and_qwen_use_their_own_files_and_keys() {
        let f = fixture();
        let folder = f.project.to_string_lossy().into_owned();
        let path = granted(grant(TrustKind::Antigravity, &f.project, &ctx(&f, &[])));
        assert_eq!(path, f.home.join(".gemini/antigravity-cli/settings.json"));
        let value: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(value["trustedWorkspaces"][0], folder.as_str());

        for (kind, rel) in [
            (TrustKind::Qoder, ".qoder/settings.json"),
            (TrustKind::QoderCn, ".qoder-cn/settings.json"),
            (TrustKind::QwenCode, ".qwen/settings.json"),
        ] {
            let path = granted(grant(kind, &f.project, &ctx(&f, &[])));
            assert_eq!(path, f.home.join(rel));
            let value = jsonc::parse(&std::fs::read_to_string(&path).unwrap()).unwrap();
            assert_eq!(value["permissions"]["trustDirectories"][0], folder.as_str());
        }
        // QWEN_CONFIG_DIR beats QWEN_CLI_HOME beats QWEN_HOME.
        let cfg = f.home.join("qcfg");
        let env = vec![
            (
                "QWEN_HOME".to_owned(),
                f.home.join("qh").to_string_lossy().into_owned(),
            ),
            (
                "QWEN_CLI_HOME".to_owned(),
                f.home.join("qcli").to_string_lossy().into_owned(),
            ),
            (
                "QWEN_CONFIG_DIR".to_owned(),
                cfg.to_string_lossy().into_owned(),
            ),
        ];
        assert_eq!(qwen_config_dir(&ctx(&f, &env)), cfg);
        let env = &env[..2];
        assert_eq!(qwen_config_dir(&ctx(&f, env)), f.home.join("qcli/.qwen"));
    }

    #[test]
    fn json_trust_keeps_existing_settings_and_comments() {
        let f = fixture();
        let config = f.home.join(".qwen/settings.json");
        std::fs::create_dir_all(config.parent().unwrap()).unwrap();
        std::fs::write(
            &config,
            "{\n  // keep me\n  \"theme\": \"dark\",\n  \"permissions\": {\n    \"allow\": [\"Bash\"]\n  }\n}\n",
        )
        .unwrap();
        granted(grant(TrustKind::QwenCode, &f.project, &ctx(&f, &[])));
        let text = std::fs::read_to_string(&config).unwrap();
        assert!(text.contains("// keep me"));
        let value = jsonc::parse(&text).unwrap();
        assert_eq!(value["permissions"]["allow"][0], "Bash");
        assert_eq!(value["theme"], "dark");
        assert_eq!(
            value["permissions"]["trustDirectories"][0].as_str(),
            Some(f.project.to_string_lossy().as_ref())
        );
    }

    #[test]
    fn kimi_key_matches_the_documented_scheme() {
        // wd_<slug>_<first 12 hex of sha256(path)>
        let key = kimi_trust_key(Path::new("/work/My Project"), Platform::Linux);
        assert!(key.starts_with("wd_my-project_"));
        assert_eq!(key.len(), "wd_my-project_".len() + 12);
        // sha256("/work/My Project") is stable.
        let again = kimi_trust_key(Path::new("/work/My Project/"), Platform::Linux);
        assert_eq!(key, again);
        assert_eq!(
            kimi_trust_key(Path::new("/"), Platform::Linux)
                .strip_prefix("wd_workspace_")
                .map(str::len),
            Some(12)
        );
    }

    #[test]
    fn kimi_writes_one_record_per_folder() {
        let f = fixture();
        let path = granted(grant(TrustKind::Kimi, &f.project, &ctx(&f, &[])));
        assert!(path.starts_with(f.home.join(".kimi-code/workspace-trust")));
        let value: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(value["trustedAt"], 1_700_000_000_000_u64);
        assert_eq!(
            grant(TrustKind::Kimi, &f.project, &ctx(&f, &[])).unwrap(),
            Outcome::Unchanged
        );
    }

    #[test]
    fn homes_roots_and_their_ancestors_are_never_trusted() {
        let f = fixture();
        for folder in [&f.home, f.home.parent().unwrap(), Path::new("/")] {
            for kind in [TrustKind::Claude, TrustKind::Codex, TrustKind::Kimi] {
                assert_eq!(
                    grant(kind, folder, &ctx(&f, &[])).unwrap(),
                    Outcome::Skipped(SkipReason::TooBroad),
                    "{kind:?} {}",
                    folder.display()
                );
            }
        }
        assert!(!f.home.join(".claude.json").exists());
    }

    #[test]
    fn agents_without_a_prompt_skip_and_describe_names_the_files() {
        let f = fixture();
        let spec = crate::catalog::spec("aider").unwrap();
        assert_eq!(
            grant_for(spec, &f.project, &ctx(&f, &[])).unwrap(),
            Outcome::Skipped(SkipReason::NoTrustPrompt)
        );
        let text = describe(TrustKind::Codex, &f.project, &ctx(&f, &[]));
        assert!(text.contains("config.toml"));
        assert!(text.contains("My Project"));
    }

    #[test]
    fn iso_time_is_utc() {
        assert_eq!(iso_utc(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(iso_utc(1_700_000_000), "2023-11-14T22:13:20.000Z");
    }
}
