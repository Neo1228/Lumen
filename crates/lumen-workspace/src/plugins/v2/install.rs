//! Installing, updating and removing plugins: from a local folder, a zip archive or a git URL.
//!
//! Everything is staged in a scratch folder next to the destination, validated as a format-2
//! manifest, and only then moved into `<data>/plugins/<id>` in one rename (the previous version is
//! kept aside until the move succeeds, so a failed update rolls back). Installing never grants
//! consent: the new content hash makes any earlier grant stale. Where the plugin came from is
//! recorded in `plugins.lock.json`.

use super::agent_package;
use super::consent;
use super::lock::{self, Provenance, SourceKind};
use super::manifest::{Format, ManifestV2, parse_text};
use super::semver::Version;
use super::store::PluginStore;
use super::zip;
use crate::plugins::PluginKey;
use crate::plugins::content::installed_content_hash;
use lumen_core::proc::{CaptureLimits, WaitOutcome, capture, spawn_group};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

type Res<T> = Result<T, String>;

const MAX_FILES: usize = 256;
const MAX_BYTES: u64 = 8 * 1024 * 1024;
const GIT_TIMEOUT: Duration = Duration::from_secs(120);
static STAGE_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    Path(PathBuf),
    Archive(PathBuf),
    Git {
        url: String,
        reference: Option<String>,
        commit: Option<String>,
    },
}

impl Source {
    /// Classify what the user typed: a git URL (`https://`, `ssh://`, `git@host:path`), an existing
    /// `.zip` / `.lumenplugin` file, or an existing folder.
    pub fn parse(text: &str) -> Res<Self> {
        let text = text.trim();
        if text.is_empty() {
            return Err("give a git URL, a folder or a .zip / .lumenplugin file".into());
        }
        let (url_part, reference) = match text.split_once('#') {
            Some((url, reference)) if is_git_url(url) => (url, Some(reference.to_owned())),
            _ => (text, None),
        };
        if is_git_url(url_part) {
            validate_git_url(url_part)?;
            if let Some(reference) = &reference {
                validate_ref(reference)?;
            }
            return Ok(Self::Git {
                url: url_part.to_owned(),
                reference,
                commit: None,
            });
        }
        let path = PathBuf::from(text);
        if path.is_dir() {
            return Ok(Self::Path(path));
        }
        if path.is_file() {
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or_default()
                .to_ascii_lowercase();
            if ext == "zip" || ext == "lumenplugin" {
                return Ok(Self::Archive(path));
            }
            return Err(format!(
                "{text} is a file but not a .zip or .lumenplugin archive"
            ));
        }
        Err(format!(
            "\"{text}\" is not a git URL, a folder or an archive that exists"
        ))
    }

    fn kind(&self) -> SourceKind {
        match self {
            Self::Path(_) => SourceKind::Local,
            Self::Archive(_) => SourceKind::Archive,
            Self::Git { .. } => SourceKind::Git,
        }
    }

    fn origin(&self) -> String {
        match self {
            Self::Path(path) | Self::Archive(path) => path.display().to_string(),
            Self::Git { url, .. } => url.clone(),
        }
    }
}

fn is_git_url(text: &str) -> bool {
    text.starts_with("https://")
        || text.starts_with("ssh://")
        || text.starts_with("http://")
        || is_scp_like(text)
}

fn is_scp_like(text: &str) -> bool {
    // user@host:path (and not a Windows drive such as C:\x or a path with a scheme).
    text.split_once('@').is_some_and(|(user, rest)| {
        !user.is_empty()
            && !user.contains(['/', ':'])
            && rest.split_once(':').is_some_and(|(host, path)| {
                !host.is_empty() && !host.contains('/') && !path.is_empty()
            })
    })
}

/// Allowed git remotes: https, ssh and scp-like. Never `ext::`, `file://`, `fd::` or an option
/// disguised as a URL, never plain http, never credentials embedded in the URL.
pub fn validate_git_url(url: &str) -> Res<()> {
    if url.starts_with('-')
        || url.contains("::")
        || url.chars().any(|ch| ch.is_control() || ch.is_whitespace())
        || url.len() > 512
    {
        return Err("that is not a usable git URL".into());
    }
    if url.starts_with("http://") {
        return Err("plain http:// git URLs are not allowed; use https://".into());
    }
    if let Some(rest) = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("ssh://"))
    {
        let authority = rest.split('/').next().unwrap_or_default();
        if authority.contains('@') && url.starts_with("https://") {
            return Err("do not put credentials in a git URL".into());
        }
        if authority.is_empty() {
            return Err("the git URL has no host".into());
        }
        return Ok(());
    }
    if is_scp_like(url) {
        return Ok(());
    }
    Err("use an https:// or ssh:// git URL".into())
}

fn validate_ref(reference: &str) -> Res<()> {
    let ok = !reference.is_empty()
        && reference.len() <= 128
        && !reference.starts_with('-')
        && !reference.contains("..")
        && reference
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-/+".contains(&b));
    if ok {
        Ok(())
    } else {
        Err(format!(
            "\"{reference}\" is not a usable branch, tag or commit"
        ))
    }
}

/// Runs git for [`install`] and the update check.
pub trait GitRunner {
    /// Clone `url` (optionally at `reference`) into the empty directory `dest`; returns the commit.
    fn clone_shallow(&self, url: &str, reference: Option<&str>, dest: &Path) -> Res<String>;
    /// Clone `url` into `dest` at exactly `commit`, which the branch may have moved past.
    fn clone_commit(
        &self,
        url: &str,
        reference: Option<&str>,
        _commit: &str,
        dest: &Path,
    ) -> Res<String> {
        self.clone_shallow(url, reference, dest)
    }
    /// The commit `reference` (or `HEAD`) points to on the remote.
    fn remote_commit(&self, url: &str, reference: Option<&str>) -> Res<String>;
}

/// The real thing: the `git` program, argument vector only, protocols limited to https and ssh.
#[derive(Debug, Default)]
pub struct SystemGit;

/// Arguments of the shallow clone. Public so tests can pin the safety flags.
pub fn clone_args(url: &str, reference: Option<&str>, dest: &Path) -> Vec<String> {
    let mut args: Vec<String> = [
        "-c",
        "protocol.allow=never",
        "-c",
        "protocol.https.allow=always",
        "-c",
        "protocol.ssh.allow=always",
        "-c",
        "core.symlinks=false",
        "-c",
        "advice.detachedHead=false",
        "clone",
        "--depth",
        "1",
        "--no-tags",
        "--single-branch",
        "--no-recurse-submodules",
    ]
    .map(str::to_owned)
    .to_vec();
    if let Some(reference) = reference {
        args.extend(["--branch".to_owned(), reference.to_owned()]);
    }
    args.extend(["--".to_owned(), url.to_owned(), dest.display().to_string()]);
    args
}

fn git(args: &[String], cwd: Option<&Path>) -> Res<String> {
    let mut command = lumen_common::proc::git_command();
    command
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_ALLOW_PROTOCOL", "https:ssh")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(cwd) = cwd {
        command.current_dir(cwd);
    }
    let mut child = spawn_group(&mut command).map_err(|err| format!("could not run git: {err}"))?;
    let captured = capture(
        &mut child,
        CaptureLimits {
            timeout: GIT_TIMEOUT,
            max_bytes: 256 * 1024,
            grace: Duration::from_millis(500),
            timeout_grace: Duration::from_millis(200),
        },
    );
    match captured.outcome {
        WaitOutcome::Exited(status) if status.success() => {
            Ok(String::from_utf8_lossy(&captured.stdout).into_owned())
        }
        WaitOutcome::Exited(_) => Err(format!(
            "git failed: {}",
            String::from_utf8_lossy(&captured.stderr)
                .lines()
                .last()
                .unwrap_or("unknown error")
                .trim()
        )),
        WaitOutcome::TimedOut => Err("git timed out after 120 s".into()),
        WaitOutcome::Failed(err) => Err(format!("git failed: {err}")),
    }
}

impl GitRunner for SystemGit {
    fn clone_shallow(&self, url: &str, reference: Option<&str>, dest: &Path) -> Res<String> {
        git(&clone_args(url, reference, dest), None)?;
        let head = git(&["rev-parse".to_owned(), "HEAD".to_owned()], Some(dest))?;
        Ok(head.trim().to_owned())
    }

    fn clone_commit(
        &self,
        url: &str,
        reference: Option<&str>,
        commit: &str,
        dest: &Path,
    ) -> Res<String> {
        // A full history of the branch holds any commit it has moved past; a commit on no
        // branch or tag cannot be installed.
        let mut args = clone_args(url, reference, dest);
        if let Some(depth) = args.iter().position(|arg| arg == "--depth") {
            args.drain(depth..=depth + 1);
        }
        git(&args, None)?;
        validate_ref(commit)?;
        git(
            &[
                "-c".to_owned(),
                "core.symlinks=false".to_owned(),
                "checkout".to_owned(),
                "--detach".to_owned(),
                commit.to_owned(),
            ],
            Some(dest),
        )?;
        let head = git(&["rev-parse".to_owned(), "HEAD".to_owned()], Some(dest))?;
        Ok(head.trim().to_owned())
    }

    fn remote_commit(&self, url: &str, reference: Option<&str>) -> Res<String> {
        let reference = reference.unwrap_or("HEAD");
        let args = vec![
            "ls-remote".to_owned(),
            "--".to_owned(),
            url.to_owned(),
            reference.to_owned(),
            format!("{reference}^{{}}"),
        ];
        peeled_commit(&git(&args, None)?)
            .ok_or_else(|| "the remote has no such branch or tag".to_owned())
    }
}

/// The commit in `ls-remote` output: the `^{}` line of an annotated tag names the commit, the
/// other line only the tag object.
pub(super) fn peeled_commit(listing: &str) -> Option<String> {
    listing
        .lines()
        .find(|line| line.ends_with("^{}"))
        .or_else(|| listing.lines().next())
        .and_then(|line| line.split_whitespace().next())
        .map(str::to_owned)
}

/// What an install did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installed {
    pub id: String,
    pub name: String,
    pub version: String,
    pub dir: PathBuf,
    pub content_hash: String,
    /// The version that was replaced, for an update.
    pub replaced: Option<String>,
    /// The plugin runs code or asks for permissions, so consent is needed before it does anything.
    pub needs_consent: bool,
}

fn unique_stage(plugins: &Path) -> Res<PathBuf> {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos());
    let stage = plugins.join(format!(
        ".staging-{}-{}-{nanos}",
        std::process::id(),
        STAGE_COUNTER.fetch_add(1, Ordering::SeqCst)
    ));
    fs::create_dir_all(&stage).map_err(|err| format!("cannot create a staging folder: {err}"))?;
    Ok(stage)
}

fn copy_tree(from: &Path, to: &Path, files: &mut usize, bytes: &mut u64) -> Res<()> {
    fs::create_dir_all(to).map_err(|err| format!("cannot create {}: {err}", to.display()))?;
    for entry in fs::read_dir(from)
        .map_err(|err| format!("cannot read {}: {err}", from.display()))?
        .filter_map(Result::ok)
    {
        let name = entry.file_name();
        if name == ".git" {
            continue;
        }
        let kind = entry.file_type().map_err(|err| err.to_string())?;
        let (src, dst) = (entry.path(), to.join(&name));
        if kind.is_symlink() {
            return Err(format!(
                "{} is a symbolic link; plugins cannot contain links",
                src.display()
            ));
        }
        if kind.is_dir() {
            copy_tree(&src, &dst, files, bytes)?;
        } else {
            *files += 1;
            *bytes += entry.metadata().map_or(0, |meta| meta.len());
            if *files > MAX_FILES || *bytes > MAX_BYTES {
                return Err(format!(
                    "the plugin is larger than {MAX_FILES} files or {} MiB",
                    MAX_BYTES / (1024 * 1024)
                ));
            }
            fs::copy(&src, &dst).map_err(|err| format!("cannot copy {}: {err}", src.display()))?;
        }
    }
    Ok(())
}

/// The folder holding the manifest: the staging root, or its only subfolder (archives from forges
/// wrap everything in one).
fn manifest_root(stage: &Path) -> Res<(PathBuf, Format)> {
    let at = |dir: &Path| -> Option<Format> {
        match (
            dir.join("lumen-plugin.json").is_file(),
            dir.join("lumen-plugin.toml").is_file(),
        ) {
            (true, false) => Some(Format::Json),
            (false, true) => Some(Format::Toml),
            _ => None,
        }
    };
    if let Some(format) = at(stage) {
        return Ok((stage.to_path_buf(), format));
    }
    let subs: Vec<PathBuf> = fs::read_dir(stage)
        .map_err(|err| err.to_string())?
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.path())
        .collect();
    if let [only] = subs.as_slice()
        && let Some(format) = at(only)
    {
        return Ok((only.clone(), format));
    }
    Err("no lumen-plugin.json (or .toml) at the top of the plugin".into())
}

fn read_manifest(root: &Path, format: Format) -> Res<ManifestV2> {
    let name = if format == Format::Json {
        "lumen-plugin.json"
    } else {
        "lumen-plugin.toml"
    };
    let (text, _) = crate::plugins::manifest::read_manifest_file(
        &root.join(name),
        super::manifest::MAX_MANIFEST_BYTES,
    )?;
    if format == Format::Json
        && !serde_json::from_str::<serde_json::Value>(&text)
            .is_ok_and(|v| super::manifest::is_v2(&v))
    {
        return Err("this is a format-1 plugin (no manifestVersion); copy its folder into the plugins folder instead of installing it".into());
    }
    parse_text(&text, format)
}

/// What an install must also satisfy, and what it records.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InstallOptions {
    /// The plugin id the manifest must declare (a catalog entry names the plugin it promises).
    pub expect_id: Option<String>,
    /// The version the manifest must declare.
    pub expect_version: Option<String>,
    /// The catalog the plugin comes from, recorded in the lock file.
    pub catalog: Option<String>,
    /// Refuse, with [`JUDGES`], to replace a plugin the user lets judge tool calls: the new one has
    /// no say until the user allows it.
    pub keep_judges: bool,
}

/// Install `source` into `<data_dir>/plugins/<id>`. `lumen` is this build's version.
pub fn install(
    data_dir: &Path,
    source: &Source,
    git: &dyn GitRunner,
    lumen: &Version,
) -> Res<Installed> {
    install_with(data_dir, source, git, lumen, &InstallOptions::default())
}

/// Why [`InstallOptions::keep_judges`] refused.
pub const JUDGES: &str = "the installed plugin judges the tool calls of agents";

/// [`install`] with expectations and a catalog label.
pub fn install_with(
    data_dir: &Path,
    source: &Source,
    git: &dyn GitRunner,
    lumen: &Version,
    options: &InstallOptions,
) -> Res<Installed> {
    let plugins = data_dir.join("plugins");
    fs::create_dir_all(&plugins)
        .map_err(|err| format!("cannot create the plugins folder: {err}"))?;
    let stage = unique_stage(&plugins)?;
    let result = install_staged(data_dir, &plugins, &stage, source, git, lumen, options);
    let _ = fs::remove_dir_all(&stage);
    result
}

fn install_staged(
    data_dir: &Path,
    plugins: &Path,
    stage: &Path,
    source: &Source,
    git: &dyn GitRunner,
    lumen: &Version,
    options: &InstallOptions,
) -> Res<Installed> {
    let unpacked = stage.join("unpacked");
    let mut commit = None;
    match source {
        Source::Path(path) => {
            let root = lumen_common::paths::canonicalize(path)
                .map_err(|err| format!("cannot read {}: {err}", path.display()))?;
            if root.starts_with(
                lumen_common::paths::canonicalize(plugins)
                    .unwrap_or_else(|_| plugins.to_path_buf()),
            ) {
                return Err("that folder is already inside the plugins folder".into());
            }
            copy_tree(&root, &unpacked, &mut 0, &mut 0)?;
        }
        Source::Archive(path) => {
            zip::extract(path, &unpacked)?;
        }
        Source::Git {
            url,
            reference,
            commit: pinned,
        } => {
            validate_git_url(url)?;
            let reference = reference.as_deref();
            let head = match pinned {
                Some(pinned) => git.clone_commit(url, reference, pinned, &unpacked)?,
                None => git.clone_shallow(url, reference, &unpacked)?,
            };
            if let Some(pinned) = pinned
                && !head.starts_with(pinned.as_str())
            {
                return Err(format!(
                    "the repository is at {head}, not the pinned commit {pinned}"
                ));
            }
            let _ = fs::remove_dir_all(unpacked.join(".git"));
            commit = Some(head);
        }
    }
    if let Some(root) = agent_package::find(&unpacked) {
        agent_package::convert(&root, data_dir)?;
    }
    let (root, format) = manifest_root(&unpacked)?;
    let manifest = read_manifest(&root, format)?;
    manifest.check_host(lumen)?;
    if let Some(expected) = &options.expect_id
        && *expected != manifest.id
    {
        return Err(format!(
            "the download is plugin \"{}\", not \"{expected}\"",
            manifest.id
        ));
    }
    if let Some(expected) = &options.expect_version
        && *expected != manifest.version.to_string()
    {
        return Err(format!(
            "the download is version {}, not {expected}",
            manifest.version
        ));
    }
    let files = zip::list_files(&root)?;
    if files.len() > MAX_FILES {
        return Err(format!("the plugin has more than {MAX_FILES} files"));
    }
    let id = manifest.id.clone();
    // Hash what will be installed, then move it into place; the hash is what consent binds to.
    let content_hash = installed_content_hash(&root)?;
    let dest = plugins.join(&id);
    if options.keep_judges && consent::may_judge(data_dir, &PluginKey::data(&id)) {
        return Err(JUDGES.into());
    }
    let backup = stage.join("previous");
    let replaced = installed_version(&dest);
    lumen_common::guarded::replaced(&dest);
    if dest.exists() {
        fs::rename(&dest, &backup)
            .map_err(|err| format!("cannot move the old version aside: {err}"))?;
    }
    if let Err(err) = fs::rename(&root, &dest) {
        if backup.exists() {
            let _ = fs::rename(&backup, &dest);
        }
        return Err(format!("cannot move the plugin into place: {err}"));
    }
    let recorded = lock::record(
        data_dir,
        &id,
        Provenance {
            kind: source.kind(),
            origin: source.origin(),
            reference: match source {
                Source::Git { reference, .. } => reference.clone(),
                _ => None,
            },
            commit,
            content_hash: content_hash.clone(),
            version: manifest.version.to_string(),
            installed_at: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_secs()),
            catalog: options.catalog.clone(),
        },
    );
    if let Err(err) = recorded {
        // Without provenance the install is not trustworthy: undo it.
        let _ = fs::remove_dir_all(&dest);
        if backup.exists() {
            let _ = fs::rename(&backup, &dest);
        }
        return Err(err);
    }
    Ok(Installed {
        name: manifest.name.clone(),
        version: manifest.version.to_string(),
        dir: dest,
        content_hash,
        replaced,
        needs_consent: manifest.profile != super::profile::Profile::Data,
        id,
    })
}

fn installed_version(dir: &Path) -> Option<String> {
    let (root, format) = manifest_root(dir).ok()?;
    read_manifest(&root, format)
        .ok()
        .map(|m| m.version.to_string())
}

/// Remove an installed plugin: its folder, its data, its consent and its lock entry. A plugin that
/// is not under `<data>/plugins` (a repository plugin) is never touched.
pub fn uninstall(data_dir: &Path, id: &str, keep_data: bool) -> Res<()> {
    if id.is_empty() || id.contains(['/', '\\']) || id.contains("..") || id.starts_with('.') {
        return Err(format!("invalid plugin id: {id}"));
    }
    let dir = data_dir.join("plugins").join(id);
    if !dir.is_dir() {
        return Err(format!(
            "plugin \"{id}\" is not installed in the data folder"
        ));
    }
    if fs::symlink_metadata(&dir).is_ok_and(|meta| meta.file_type().is_symlink()) {
        return Err("the plugin folder is a symbolic link; remove it by hand".into());
    }
    lumen_common::guarded::replaced(&dir);
    fs::remove_dir_all(&dir).map_err(|err| format!("cannot remove the plugin: {err}"))?;
    consent::revoke(data_dir, &PluginKey::data(id))?;
    lock::forget(data_dir, id)?;
    if !keep_data {
        PluginStore::new(data_dir, id).wipe()?;
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateStatus {
    UpToDate,
    Available {
        installed: String,
        latest: String,
    },
    /// The origin cannot say (an archive, or a folder that moved).
    Unknown(String),
}

/// Compare the installed plugin with where it came from.
pub fn check_update(data_dir: &Path, id: &str, git: &dyn GitRunner) -> Res<UpdateStatus> {
    let lock = lock::load(data_dir);
    let provenance = lock.get(id).ok_or_else(|| {
        format!("plugin \"{id}\" has no install record (it was not installed by Lumen)")
    })?;
    match provenance.kind {
        SourceKind::Git => {
            let latest = git.remote_commit(&provenance.origin, provenance.reference.as_deref())?;
            let installed = provenance.commit.clone().unwrap_or_default();
            Ok(if latest == installed {
                UpdateStatus::UpToDate
            } else {
                UpdateStatus::Available { installed, latest }
            })
        }
        SourceKind::Local => {
            let origin = Path::new(&provenance.origin);
            if !origin.is_dir() {
                return Ok(UpdateStatus::Unknown(format!(
                    "{} no longer exists",
                    provenance.origin
                )));
            }
            let stage = unique_stage(&data_dir.join("plugins"))?;
            let outcome = (|| {
                copy_tree(origin, &stage.join("copy"), &mut 0, &mut 0)?;
                let (root, _) = manifest_root(&stage.join("copy"))?;
                installed_content_hash(&root)
            })();
            let _ = fs::remove_dir_all(&stage);
            let latest = outcome?;
            Ok(if latest == provenance.content_hash {
                UpdateStatus::UpToDate
            } else {
                UpdateStatus::Available {
                    installed: provenance.content_hash.clone(),
                    latest,
                }
            })
        }
        SourceKind::Archive => Ok(UpdateStatus::Unknown(
            "installed from an archive; install the new archive to update".into(),
        )),
    }
}

/// Reinstall from the recorded origin. The content changes, so consent must be given again.
pub fn update(data_dir: &Path, id: &str, git: &dyn GitRunner, lumen: &Version) -> Res<Installed> {
    let lock = lock::load(data_dir);
    let provenance = lock
        .get(id)
        .ok_or_else(|| format!("plugin \"{id}\" has no install record"))?;
    let source = match provenance.kind {
        SourceKind::Git => Source::Git {
            url: provenance.origin.clone(),
            reference: provenance.reference.clone(),
            commit: None,
        },
        SourceKind::Local => Source::Path(PathBuf::from(&provenance.origin)),
        SourceKind::Archive => Source::Archive(PathBuf::from(&provenance.origin)),
    };
    // Checked before anything is moved: a source that renamed itself must not replace another
    // installed plugin.
    let options = InstallOptions {
        expect_id: Some(id.to_owned()),
        catalog: provenance.catalog.clone(),
        ..InstallOptions::default()
    };
    install_with(data_dir, &source, git, lumen, &options)
}
