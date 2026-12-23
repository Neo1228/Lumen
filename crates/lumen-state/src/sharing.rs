//! Sharing actions on `State`: local-first bundles for sessions, artifacts and skills, the share
//! link registry, destination selection, and trusted skill import with provenance.

use std::fs;
use std::path::{Path, PathBuf};

use lumen_share::util::slug;
use lumen_share::{
    BundleFile, BundleMeta, DestinationKind, HttpFetcher, ImportPreview, ImportSource,
    ProvenanceStore, S3Config, ShareError, ShareSettings, ShareStore, SharedLink, SkillProvenance,
    SystemGit, TrustDecision, destination_from_settings, import_from, install_preview,
    publish_and_record, read_skill_folder,
};

use crate::status::StatusMessage;
use crate::{State, util};

/// How many links the Sharing pane lists.
pub const SHARE_LINKS_LISTED: usize = 20;

/// Short destination names for the settings select row.
pub const SHARE_DESTINATION_LABELS: [&str; 4] = [
    "File export (.lumenshare)",
    "This computer (unlisted link)",
    "GitHub secret gist",
    "S3-compatible bucket",
];

impl State {
    /// Destination chosen in Settings → Account & sharing.
    #[must_use]
    pub fn share_destination_kind(&self) -> DestinationKind {
        DestinationKind::ALL
            .get(usize::from(self.pane_prefs().share_destination.min(3)))
            .copied()
            .unwrap_or(DestinationKind::FileExport)
    }

    /// Settings from `<data dir>/sharing.json`, with the destination overridden by the pane picker.
    #[must_use]
    pub fn share_settings(&self) -> ShareSettings {
        let mut settings = ShareSettings::load(&self.data_dir).unwrap_or_default();
        settings.destination = self.share_destination_kind();
        settings
    }

    /// Save destination-specific settings (credentials, bucket) to `<data dir>/sharing.json` (0600).
    pub fn save_share_settings(&mut self, settings: &ShareSettings) -> bool {
        match settings.save(&self.data_dir) {
            Ok(()) => true,
            Err(err) => {
                self.share_error(&err);
                false
            }
        }
    }

    /// Store S3 bucket and credentials from the Settings UI or a test.
    pub fn sharing_set_s3(&mut self, config: S3Config) {
        let mut settings = self.share_settings();
        settings.s3 = Some(config);
        let _ = self.save_share_settings(&settings);
    }

    /// Store a gist token (empty clears it and falls back to `gh`).
    pub fn sharing_set_gist_token(&mut self, token: Option<String>) {
        let mut settings = self.share_settings();
        settings.gist.token = token.filter(|value| !value.trim().is_empty());
        let _ = self.save_share_settings(&settings);
    }

    /// Pick the destination row in Settings → Account & sharing.
    pub fn sharing_set_destination(&mut self, index: u8) {
        self.set_share_destination(index);
    }

    /// Published links, newest first (local index; no network).
    #[must_use]
    pub fn share_links(&self) -> Vec<SharedLink> {
        let mut links = ShareStore::new(&self.data_dir).load_or_empty();
        links.sort_by(|a, b| {
            b.created_at
                .cmp(&a.created_at)
                .then_with(|| a.id.cmp(&b.id))
        });
        links
    }

    /// Copy a published link or exported path to the clipboard.
    pub fn sharing_copy_link(&mut self, id: &str) -> bool {
        let Some(link) = ShareStore::new(&self.data_dir)
            .load_or_empty()
            .into_iter()
            .find(|link| link.id == id)
        else {
            return false;
        };
        let text = if link.destination == DestinationKind::FileExport {
            link.local_path.clone().unwrap_or_else(|| link.url.clone())
        } else {
            link.url.clone()
        };
        self.copy_text(&text, "share link");
        self.status = StatusMessage::success(crate::i18n::tr("state.msg.share_link_copied"));
        true
    }

    /// Revoke a link: removes local exports, deletes a companion copy, or calls the destination
    /// (gist/S3) with its configured credentials.
    pub fn sharing_revoke(&mut self, id: &str) -> bool {
        let store = ShareStore::new(&self.data_dir);
        let Some(link) = store.find(id).ok().flatten() else {
            return false;
        };
        let now = lumen_core::timeutil::now_secs();
        let result = match link.destination {
            DestinationKind::FileExport | DestinationKind::Companion => {
                store.revoke(id).map(|_| ())
            }
            DestinationKind::GitHubGist | DestinationKind::S3 => {
                let mut settings = self.share_settings();
                // Revoke through the destination that actually published this link, not whichever
                // destination happens to be selected in Settings right now.
                settings.destination = link.destination;
                let destination = destination_from_settings(
                    &self.data_dir,
                    &settings,
                    self.companion_base().as_deref(),
                );
                match destination {
                    Ok(destination) => destination
                        .revoke(&link, now)
                        .and_then(|()| store.revoke(id).map(|_| ())),
                    Err(err) => Err(err),
                }
            }
        };
        match result {
            Ok(()) => {
                self.status =
                    StatusMessage::success(crate::i18n::tr("state.msg.share_link_revoked"));
                true
            }
            Err(err) => {
                self.share_error(&err);
                false
            }
        }
    }

    fn companion_base(&self) -> Option<String> {
        self.settings_ui.mobile.share_base_url()
    }

    fn share_error(&mut self, err: &ShareError) {
        self.status = StatusMessage::error(crate::i18n::tr_args(
            "state.msg.share_failed_err",
            &[("err", crate::i18n::Arg::Str(&err.to_string()))],
        ));
    }

    fn share_ready(&mut self, link: &SharedLink) {
        let shown = if link.destination == DestinationKind::FileExport {
            link.local_path.clone().unwrap_or_else(|| link.url.clone())
        } else {
            link.url.clone()
        };
        self.copy_text(&shown, "share link");
        self.status = StatusMessage::success(crate::i18n::tr_args(
            "state.msg.share_ready_shown",
            &[("shown", crate::i18n::Arg::Str(&shown))],
        ));
    }

    fn publish_bundle(
        &mut self,
        pack: Result<(lumen_share::PackedBundle, lumen_share::RedactionReport), ShareError>,
    ) -> Option<SharedLink> {
        let (bundle, _report) = match pack {
            Ok(value) => value,
            Err(err) => {
                self.share_error(&err);
                return None;
            }
        };
        let now = lumen_core::timeutil::now_secs();
        let settings = self.share_settings();
        let destination = match destination_from_settings(
            &self.data_dir,
            &settings,
            self.companion_base().as_deref(),
        ) {
            Ok(destination) => destination,
            Err(err) => {
                self.share_error(&err);
                return None;
            }
        };
        let store = ShareStore::new(&self.data_dir);
        match publish_and_record(destination.as_ref(), &store, &bundle, now) {
            Ok(link) => {
                self.share_ready(&link);
                Some(link)
            }
            Err(err) => {
                self.share_error(&err);
                None
            }
        }
    }

    /// Share the active session transcript as a bundle (redacted, then destination).
    pub fn share_active_session(&mut self) -> Option<SharedLink> {
        let session = self.active_session()?;
        let title = session.title.clone();
        let mut out = format!("# {title}\n\n");
        for msg in &session.messages {
            let who = match msg.role {
                crate::model::RoleKind::User => "User",
                crate::model::RoleKind::Assistant => "Assistant",
                crate::model::RoleKind::System => "System",
            };
            out.push_str(&format!("## {who}\n\n{}\n\n", msg.text));
        }
        let name = bundle_name(&title, "session");
        let meta = BundleMeta {
            name: name.clone(),
            description: format!("Session transcript: {title}"),
            creator: "lumen".to_owned(),
            created_at: lumen_core::timeutil::now_secs(),
        };
        let home = util::home_dir();
        let packed = lumen_share::session_bundle(&name, &out, Vec::new(), meta, home.as_deref());
        self.publish_bundle(packed)
    }

    /// Share the selected artifact file as a bundle.
    pub fn share_active_artifact(&mut self) -> Option<SharedLink> {
        if !self.pane_prefs().share_publish_links {
            self.status = StatusMessage::error(crate::i18n::tr("settings_a.share.publish_off"));
            return None;
        }
        let artifacts = self.artifacts();
        let artifact = artifacts.get(self.artifacts_selected())?.clone();
        let path = artifact.abs_path;
        let meta = fs::metadata(&path).ok()?;
        if meta.len() > lumen_share::bundle::MAX_FILE_BYTES as u64 {
            self.share_error(&ShareError::TooLarge(crate::i18n::tr_with(
                "korean.msg.is_larger_than_the_artifact_share_limit",
                &[("path", &path.display())],
            )));
            return None;
        }
        let data = match fs::read(&path) {
            Ok(data) => data,
            Err(err) => {
                self.share_error(&ShareError::Io(err.to_string()));
                return None;
            }
        };
        let file_name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "artifact".to_owned());
        let name = bundle_name(&artifact.path, "artifact");
        let meta = BundleMeta {
            name: name.clone(),
            description: format!("{} artifact {}", artifact.action, artifact.path),
            creator: "lumen".to_owned(),
            created_at: lumen_core::timeutil::now_secs(),
        };
        let home = util::home_dir();
        let packed = lumen_share::artifact_bundle(&name, &file_name, data, meta, home.as_deref());
        self.publish_bundle(packed)
    }

    /// Publish a skill folder (called by the Skills page Share button).
    pub(crate) fn publish_skill_path(&mut self, skill_path: &str) -> Option<String> {
        let skill = Path::new(skill_path);
        let folder = skill.parent()?;
        if !folder.join("SKILL.md").is_file() {
            return None;
        }
        let folder = match read_skill_folder(folder) {
            Ok(folder) => folder,
            Err(err) => {
                self.share_error(&err);
                return None;
            }
        };
        let name = bundle_name(&folder.name, "skill");
        let now = lumen_core::timeutil::now_secs();
        let preview_name = format!("{name} skills");
        let description = folder.description.clone();
        let (bundle, _preview) = match lumen_share::prepare_skills_bundle(
            &preview_name,
            &description,
            vec![folder],
            now,
        ) {
            Ok(value) => value,
            Err(err) => {
                self.share_error(&err);
                return None;
            }
        };
        let settings = self.share_settings();
        let destination = match destination_from_settings(
            &self.data_dir,
            &settings,
            self.companion_base().as_deref(),
        ) {
            Ok(destination) => destination,
            Err(err) => {
                self.share_error(&err);
                return None;
            }
        };
        let store = ShareStore::new(&self.data_dir);
        let link = match publish_and_record(destination.as_ref(), &store, &bundle, now) {
            Ok(link) => link,
            Err(err) => {
                self.share_error(&err);
                return None;
            }
        };
        let shown = if link.destination == DestinationKind::FileExport {
            link.local_path.clone().unwrap_or_else(|| link.url.clone())
        } else {
            link.url.clone()
        };
        self.copy_text(&shown, "skill share link");
        self.pages.skills.share_path = Some(shown.clone());
        self.status = StatusMessage::success(crate::i18n::tr_args(
            "state.msg.skill_share_ready_path",
            &[("path", crate::i18n::Arg::Str(&shown))],
        ));
        Some(shown)
    }

    /// Share the workspace settings files (redacted) as a bundle.
    pub fn share_workspace_settings(&mut self) -> Option<SharedLink> {
        let files = workspace_settings_files(&self.cwd);
        if files.is_empty() {
            self.share_error(&ShareError::Bundle(
                "no workspace settings files found in .lumen".to_owned(),
            ));
            return None;
        }
        let name = bundle_name(
            &self
                .cwd
                .file_name()
                .map(|value| value.to_string_lossy().into_owned())
                .unwrap_or_default(),
            "workspace",
        );
        let meta = BundleMeta {
            name: name.clone(),
            description: crate::i18n::tr("korean.msg.workspace_settings"),
            creator: "lumen".to_owned(),
            created_at: lumen_core::timeutil::now_secs(),
        };
        let home = util::home_dir();
        let packed = lumen_share::workspace_bundle(&name, files, meta, home.as_deref());
        self.publish_bundle(packed)
    }

    /// Preview available for the import dialog.
    #[must_use]
    pub fn skills_import_preview(&self) -> Option<&ImportPreview> {
        self.pages.skills.import_preview.as_ref()
    }

    /// Error from the last import preview attempt.
    #[must_use]
    pub fn skills_import_error(&self) -> Option<&str> {
        self.pages.skills.import_error.as_deref()
    }

    /// Open the import dialog with a prefilled source (or empty).
    pub fn skills_import_open(&mut self, source: &str) {
        self.skills_install_open();
        if !source.trim().is_empty() {
            self.skills_install_set_source(source);
            self.skills_import_preview_task();
        }
    }

    /// Fetch/unpack the source and show the trust preview. Blocks on the network and `git`: the
    /// window uses [`State::skills_import_preview_task`].
    pub fn skills_import_preview_submit(&mut self) -> bool {
        let (source, staging, now) = self.skills_import_inputs();
        let result = import_from(&HttpFetcher, &SystemGit, &source, &staging, now);
        self.skills_import_preview_done(result)
    }

    /// [`State::skills_import_preview_submit`] with the fetch on a worker thread.
    pub fn skills_import_preview_task(&mut self) {
        let (source, staging, now) = self.skills_import_inputs();
        self.spawn_task(
            "skills",
            move || import_from(&HttpFetcher, &SystemGit, &source, &staging, now),
            |state, result| {
                state.skills_import_preview_done(result);
            },
        );
    }

    fn skills_import_inputs(&self) -> (ImportSource, PathBuf, u64) {
        let source = ImportSource::parse(&self.skills_install_source());
        let staging = self.data_dir.join("shares").join("staging");
        (source, staging, lumen_core::timeutil::now_secs())
    }

    fn skills_import_preview_done(&mut self, result: Result<ImportPreview, ShareError>) -> bool {
        match result {
            Ok(preview) => {
                self.pages.skills.import_preview = Some(preview);
                self.pages.skills.import_error = None;
                self.status = StatusMessage::info(crate::i18n::tr("state.msg.skill_import_review"));
                true
            }
            Err(err) => {
                self.pages.skills.import_preview = None;
                self.pages.skills.import_error =
                    Some(crate::error_text::localize(&err.to_string()));
                self.share_error(&err);
                false
            }
        }
    }

    /// Trust the preview and install its skills under `<workspace>/.lumen/skills`.
    pub fn skills_import_trust(&mut self) -> bool {
        let Some(preview) = self.pages.skills.import_preview.clone() else {
            return false;
        };
        let dest_root = self.cwd.join(lumen_core::paths::LUMEN_DIR).join("skills");
        let provenance = ProvenanceStore::new(&self.data_dir);
        let now = lumen_core::timeutil::now_secs();
        match install_preview(
            &preview,
            &preview.archive,
            TrustDecision::Trusted,
            &dest_root,
            &provenance,
            now,
        ) {
            Ok(records) => {
                let names = records
                    .iter()
                    .map(|record| record.name.clone())
                    .collect::<Vec<_>>()
                    .join(", ");
                self.pages.skills.install_open = false;
                self.pages.skills.import_preview = None;
                self.pages.skills.import_error = None;
                self.skills_refresh();
                self.status = StatusMessage::success(crate::i18n::tr_args(
                    "state.msg.skill_imported_names",
                    &[("names", crate::i18n::Arg::Str(&names))],
                ));
                true
            }
            Err(err) => {
                self.share_error(&err);
                false
            }
        }
    }

    /// Cancel the import dialog without trusting anything.
    pub fn skills_import_cancel(&mut self) {
        self.pages.skills.import_preview = None;
        self.pages.skills.import_error = None;
        self.pages.skills.install_open = false;
        self.status = StatusMessage::info(crate::i18n::tr("state.msg.skill_import_cancelled"));
    }

    /// Installed-skill provenance records, sorted by name.
    #[must_use]
    pub fn sharing_provenance(&self) -> Vec<SkillProvenance> {
        let mut records = ProvenanceStore::new(&self.data_dir).load_or_empty();
        records.sort_by(|a, b| a.name.cmp(&b.name));
        records
    }
}

/// A bundle name: keep the display name when valid, otherwise a safe ASCII slug.
fn bundle_name(source: &str, fallback: &str) -> String {
    let trimmed = source.trim();
    if lumen_share::bundle::validate_name(trimmed).is_ok() {
        return trimmed.to_owned();
    }
    let slug = slug(trimmed);
    if lumen_share::bundle::validate_name(&slug).is_ok() && slug != "share" {
        slug
    } else {
        fallback.to_owned()
    }
}

/// Bundle files for workspace settings, kept for callers that export them.
pub(crate) fn workspace_settings_files(workspace: &Path) -> Vec<BundleFile> {
    let mut files = Vec::new();
    for relative in [
        ".lumen/settings.json",
        ".lumen/repo.json",
        ".lumen/notes.json",
    ] {
        let path = workspace.join(relative);
        if let Ok(data) = fs::read(&path) {
            files.push(BundleFile::new(relative, data));
        }
    }
    files
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::State;
    use lumen_share::BundleKind;
    use std::fs;

    fn temp_state(label: &str) -> (State, lumen_core::testutil::TestDir) {
        let dir = lumen_core::testutil::TestDir::with_prefix("lumen-share-state", label);
        let ws = dir.join("ws");
        let _ = fs::create_dir_all(&ws);
        let mut state = State::new_with_data_dir(dir.join("data"));
        state.set_workspace(&ws);
        (state, dir)
    }

    #[test]
    fn import_preview_requires_trust_and_records_provenance() {
        let (mut state, dir) = temp_state("import-state");
        let source_root = dir.join("incoming");
        let skill_dir = source_root.join("alpha");
        fs::create_dir_all(skill_dir.join("scripts")).expect("dirs");
        fs::write(
            skill_dir.join("SKILL.md"),
            "---\nname: alpha\ndescription: imported tool\n---\nBody\n",
        )
        .expect("skill");
        fs::write(skill_dir.join("scripts/run.sh"), "echo hi\n").expect("script");
        let folder = read_skill_folder(&skill_dir).expect("read folder");
        let (packed, _) = lumen_share::prepare_skills_bundle(
            "Alpha Tools",
            "desc",
            vec![folder],
            lumen_core::timeutil::now_secs(),
        )
        .expect("pack");
        let bundle_path = dir.join("incoming.lumenshare");
        fs::write(&bundle_path, &packed.bytes).expect("bundle file");
        state.skills_import_open("");
        state.skills_install_set_source(&bundle_path.to_string_lossy());
        assert!(state.skills_import_preview_submit());
        let preview = state.skills_import_preview().expect("preview");
        assert!(preview.needs_attention());
        assert_eq!(preview.skills[0].name, "alpha");
        let cwd = state.cwd.clone();
        assert!(!cwd.join(".lumen/skills/alpha").exists());
        assert!(state.skills_import_trust());
        assert!(cwd.join(".lumen/skills/alpha/SKILL.md").is_file());
        assert!(cwd.join(".lumen/skills/alpha/scripts/run.sh").is_file());
        let provenance = state.sharing_provenance();
        assert_eq!(provenance.len(), 1);
        assert_eq!(provenance[0].source_kind, "bundle");
        assert!(provenance[0].trusted);
        assert!(!state.skills_install_is_open());
    }

    #[test]
    fn import_cancel_does_not_install() {
        let (mut state, dir) = temp_state("import-cancel");
        let bundle = lumen_share::pack(
            BundleKind::Skills,
            &BundleMeta {
                name: "Alpha".into(),
                ..BundleMeta::default()
            },
            vec![BundleFile::new("skills/alpha/SKILL.md", b"# A\n".to_vec())],
        )
        .expect("pack");
        let path = dir.join("c.lumenshare");
        fs::write(&path, &bundle.bytes).expect("write");
        state.skills_import_open("");
        state.skills_install_set_source(&path.to_string_lossy());
        assert!(state.skills_import_preview_submit());
        let cwd = state.cwd.clone();
        state.skills_import_cancel();
        assert!(!cwd.join(".lumen/skills/alpha").exists());
        assert!(state.skills_import_preview().is_none());
        assert!(state.sharing_provenance().is_empty());
    }
}
