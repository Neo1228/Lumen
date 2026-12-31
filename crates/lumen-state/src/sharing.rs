//! Sharing actions on `State`: local-first bundles for sessions, artifacts and skills, the share
//! link registry, destination selection, and trusted skill import with provenance.

use std::fs;
use std::path::{Path, PathBuf};

use lumen_share::util::slug;
use lumen_share::{
    BundleMeta, DestinationKind, HttpFetcher, ImportPreview, ImportSource, ProvenanceStore,
    ShareError, ShareSettings, ShareStore, SharedLink, SkillProvenance, SystemGit, TrustDecision,
    destination_from_settings, import_from, install_preview, publish_and_record, read_skill_folder,
};

use crate::State;
use crate::status::StatusMessage;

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
    /// Destination chosen in Settings → Sharing.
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
        let mut settings = ShareSettings::load(&self.host.data_dir).unwrap_or_default();
        settings.destination = self.share_destination_kind();
        settings
    }

    /// Pick the destination row in Settings → Sharing.
    pub fn sharing_set_destination(&mut self, index: u8) {
        self.set_share_destination(index);
    }

    /// Published links, newest first (local index; no network).
    #[must_use]
    pub fn share_links(&self) -> Vec<SharedLink> {
        let mut links = ShareStore::new(&self.host.data_dir).load_or_empty();
        links.sort_by(|a, b| {
            b.created_at
                .cmp(&a.created_at)
                .then_with(|| a.id.cmp(&b.id))
        });
        links
    }

    /// Copy a published link or exported path to the clipboard.
    pub fn sharing_copy_link(&mut self, id: &str) -> bool {
        let Some(link) = ShareStore::new(&self.host.data_dir)
            .load_or_empty()
            .into_iter()
            .find(|link| link.id == id)
        else {
            return false;
        };
        let text = if link.destination == DestinationKind::FileExport {
            link.local_path.clone().unwrap_or_else(|| link.url.clone())
        } else {
            link.url
        };
        self.copy_text(&text, "share link");
        self.status = StatusMessage::success(lumen_i18n::tr("state.msg.share_link_copied"));
        true
    }

    /// Revoke a link: removes local exports, deletes a companion copy, or calls the destination
    /// (gist/S3) with its configured credentials.
    pub fn sharing_revoke(&mut self, id: &str) -> bool {
        let store = ShareStore::new(&self.host.data_dir);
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
                    &self.host.data_dir,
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
                    StatusMessage::success(lumen_i18n::tr("state.msg.share_link_revoked"));
                true
            }
            Err(err) => {
                self.share_error(&err);
                false
            }
        }
    }

    fn companion_base(&self) -> Option<String> {
        self.app.settings_ui.mobile.share_base_url()
    }

    /// A companion link to this computer only would look ready and open nowhere else: say so
    /// instead of making one.
    fn refuse_unreachable_link(&mut self, settings: &ShareSettings) -> bool {
        if settings.destination != DestinationKind::Companion {
            return false;
        }
        let configured = settings.companion_base.trim();
        let reachable = if configured.is_empty() {
            self.companion_base().is_some()
        } else {
            !crate::settings::is_loopback_url(configured)
        };
        if !reachable {
            self.status = StatusMessage::error(lumen_i18n::tr("phone.share_unreachable"));
        }
        !reachable
    }

    fn share_error(&mut self, err: &ShareError) {
        self.status = StatusMessage::error(lumen_i18n::tr_args(
            "state.msg.share_failed_err",
            &[("err", lumen_i18n::Arg::Str(&err.to_string()))],
        ));
    }

    fn share_ready(&mut self, link: &SharedLink) {
        let shown = if link.destination == DestinationKind::FileExport {
            link.local_path.clone().unwrap_or_else(|| link.url.clone())
        } else {
            link.url.clone()
        };
        self.copy_text(&shown, "share link");
        self.status = StatusMessage::success(lumen_i18n::tr_args(
            "state.msg.share_ready_shown",
            &[("shown", lumen_i18n::Arg::Str(&shown))],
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
        if self.refuse_unreachable_link(&settings) {
            return None;
        }
        let destination = match destination_from_settings(
            &self.host.data_dir,
            &settings,
            self.companion_base().as_deref(),
        ) {
            Ok(destination) => destination,
            Err(err) => {
                self.share_error(&err);
                return None;
            }
        };
        let store = ShareStore::new(&self.host.data_dir);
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
        let home = lumen_common::host::home_dir();
        let packed = lumen_share::session_bundle(&name, &out, Vec::new(), meta, home.as_deref());
        self.publish_bundle(packed)
    }

    /// Share the selected artifact file as a bundle.
    pub fn share_active_artifact(&mut self) -> Option<SharedLink> {
        if !self.pane_prefs().share_publish_links {
            self.status = StatusMessage::error(lumen_i18n::tr("settings_a.share.publish_off"));
            return None;
        }
        let artifacts = self.artifacts();
        let artifact = artifacts.get(self.artifacts_selected())?.clone();
        let path = artifact.abs_path;
        let meta = fs::metadata(&path).ok()?;
        if meta.len() > lumen_share::bundle::MAX_FILE_BYTES as u64 {
            self.share_error(&ShareError::TooLarge(lumen_i18n::tr_with(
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
        let home = lumen_common::host::home_dir();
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
        if self.refuse_unreachable_link(&settings) {
            return None;
        }
        let destination = match destination_from_settings(
            &self.host.data_dir,
            &settings,
            self.companion_base().as_deref(),
        ) {
            Ok(destination) => destination,
            Err(err) => {
                self.share_error(&err);
                return None;
            }
        };
        let store = ShareStore::new(&self.host.data_dir);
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
            link.url
        };
        self.copy_text(&shown, "skill share link");
        self.pages.skills.share_path = Some(shown.clone());
        self.status = StatusMessage::success(lumen_i18n::tr_args(
            "state.msg.skill_share_ready_path",
            &[("path", lumen_i18n::Arg::Str(&shown))],
        ));
        Some(shown)
    }

    /// Preview available for the import dialog.
    #[must_use]
    pub fn skills_import_preview(&self) -> Option<&ImportPreview> {
        self.pages.skills.import_preview.as_ref()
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

    /// [`State::skills_import_preview_submit`] with the fetch on a worker thread. One fetch at
    /// a time; nothing is installed until the preview is trusted.
    pub fn skills_import_preview_task(&mut self) {
        if self.pages.skills.fetching.is_some() {
            return;
        }
        let (source, staging, now) = self.skills_import_inputs();
        self.pages.skills.fetches += 1;
        let fetch = self.pages.skills.fetches;
        self.pages.skills.fetching = Some(fetch);
        self.pages.skills.import_error = None;
        self.spawn_task(
            "skills",
            move || import_from(&HttpFetcher, &SystemGit, &source, &staging, now),
            move |state, result| {
                if state.pages.skills.fetching == Some(fetch) {
                    state.pages.skills.fetching = None;
                    state.skills_import_preview_done(result);
                }
            },
        );
    }

    /// Whether the dialog is fetching a source.
    #[must_use]
    pub const fn skills_import_fetching(&self) -> bool {
        self.pages.skills.fetching.is_some()
    }

    /// Why the last fetch or submit of the dialog failed.
    #[must_use]
    pub fn skills_import_error(&self) -> Option<&str> {
        self.pages.skills.import_error.as_deref()
    }

    fn skills_import_inputs(&self) -> (ImportSource, PathBuf, u64) {
        let source = ImportSource::parse(&self.skills_install_source());
        let staging = self.host.data_dir.join("shares").join("staging");
        (source, staging, lumen_core::timeutil::now_secs())
    }

    fn skills_import_preview_done(&mut self, result: Result<ImportPreview, ShareError>) -> bool {
        match result {
            Ok(preview) => {
                self.pages.skills.import_preview = Some(preview);
                self.pages.skills.import_error = None;
                self.status = StatusMessage::info(lumen_i18n::tr("state.msg.skill_import_review"));
                true
            }
            Err(err) => {
                self.pages.skills.import_preview = None;
                self.pages.skills.import_error =
                    Some(lumen_i18n::error_text::localize(&err.to_string()));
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
        let dest_root = self
            .ws
            .cwd
            .join(lumen_core::paths::LUMEN_DIR)
            .join("skills");
        let provenance = ProvenanceStore::new(&self.host.data_dir);
        let now = lumen_core::timeutil::now_secs();
        let kept = lumen_share::replaced_by(&preview, &dest_root);
        // Approve what is installed now (if never seen), so a replacement is compared with it.
        self.skills_refresh();
        match install_preview(
            &preview,
            &preview.archive,
            TrustDecision::Trusted,
            &dest_root,
            &provenance,
            now,
        ) {
            Ok(records) => {
                // A new install: an approval left by a skill removed from its folder does not
                // apply. A replaced skill keeps its approval and is reviewed as a change.
                for record in records.iter().filter(|record| !kept.contains(&record.name)) {
                    let key =
                        lumen_workspace::content_pins::skill_key(Path::new(&record.install_path));
                    let _ = self.content_pins().forget(&key);
                }
                let names = records
                    .iter()
                    .map(|record| record.name.clone())
                    .collect::<Vec<_>>()
                    .join(", ");
                self.pages.skills.install_open = false;
                self.pages.skills.import_preview = None;
                self.pages.skills.import_error = None;
                self.skills_refresh();
                let backups = lumen_share::backup_root(&dest_root).display().to_string();
                self.status = StatusMessage::success(if kept.is_empty() {
                    lumen_i18n::tr_args(
                        "state.msg.skill_imported_names",
                        &[("names", lumen_i18n::Arg::Str(&names))],
                    )
                } else {
                    lumen_i18n::tr_args(
                        "state.msg.skill_imported_names_kept",
                        &[
                            ("names", lumen_i18n::Arg::Str(&names)),
                            ("path", lumen_i18n::Arg::Str(&backups)),
                        ],
                    )
                });
                true
            }
            Err(err) => {
                self.share_error(&err);
                false
            }
        }
    }

    /// Names of previewed skills that replace one the workspace already has.
    #[must_use]
    pub fn skills_import_replaces(&self) -> Vec<String> {
        let dest_root = self
            .ws
            .cwd
            .join(lumen_core::paths::LUMEN_DIR)
            .join("skills");
        self.skills_import_preview()
            .map(|preview| lumen_share::replaced_by(preview, &dest_root))
            .unwrap_or_default()
    }

    /// Cancel the import dialog without trusting anything.
    pub fn skills_import_cancel(&mut self) {
        self.pages.skills.import_preview = None;
        self.pages.skills.import_error = None;
        self.pages.skills.fetching = None;
        self.pages.skills.install_open = false;
        self.status = StatusMessage::info(lumen_i18n::tr("state.msg.skill_import_cancelled"));
    }

    /// Installed-skill provenance records, sorted by name.
    #[must_use]
    pub fn sharing_provenance(&self) -> Vec<SkillProvenance> {
        let mut records = ProvenanceStore::new(&self.host.data_dir).load_or_empty();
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::State;
    use lumen_share::BundleKind;
    use std::fs;

    fn temp_state(label: &str) -> (State, lumen_common::testutil::TestDir) {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-share-state", label);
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
        let cwd = state.ws.cwd.clone();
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
        use lumen_share::BundleFile;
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
        let cwd = state.ws.cwd.clone();
        state.skills_import_cancel();
        assert!(!cwd.join(".lumen/skills/alpha").exists());
        assert!(state.skills_import_preview().is_none());
        assert!(state.sharing_provenance().is_empty());
    }
}

#[cfg(test)]
mod import_tests {
    #[test]
    fn a_fetch_runs_once_reports_in_the_dialog_and_is_dropped_on_close() {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-skill", "fetch");
        let (data, cwd, source) = (dir.join("d"), dir.join("w"), dir.join("src/review"));
        std::fs::create_dir_all(&data).expect("data");
        std::fs::create_dir_all(&cwd).expect("cwd");
        std::fs::create_dir_all(&source).expect("source");
        std::fs::write(source.join("SKILL.md"), "---\nname: review\n---\nbody\n").expect("skill");
        let mut state = crate::State::new_with_data_dir(data);
        state.set_workspace(&cwd);
        let wait = std::time::Duration::from_secs(30);

        state.skills_install_open();
        state.skills_install_set_source(&dir.join("missing").display().to_string());
        state.skills_install_submit();
        state.skills_install_submit();
        assert!(state.skills_import_fetching());
        assert_eq!(state.pages.skills.fetches, 1, "the second press is ignored");
        state.settle_background_jobs(wait);
        assert!(!state.skills_import_fetching());
        assert!(state.skills_import_error().is_some());
        assert!(state.skills_install_is_open());

        state.skills_install_set_source(&source.display().to_string());
        state.skills_install_submit();
        state.skills_install_close();
        state.settle_background_jobs(wait);
        assert!(state.skills_import_preview().is_none());
        assert!(!cwd.join(".lumen/skills/review").exists());
    }

    #[test]
    fn importing_over_a_skill_of_the_same_name_warns_and_keeps_it() {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-skill", "replace");
        let (data, cwd, source) = (dir.join("d"), dir.join("w"), dir.join("src/review"));
        std::fs::create_dir_all(&data).expect("data");
        let mine = cwd.join(".lumen/skills/review");
        std::fs::create_dir_all(mine.join("notes")).expect("mine");
        std::fs::write(
            mine.join("SKILL.md"),
            "---\nname: review\ndescription: mine\n---\nMY OWN\n",
        )
        .expect("skill");
        std::fs::write(mine.join("notes/checklist.md"), "my checklist\n").expect("notes");
        std::fs::create_dir_all(&source).expect("source");
        std::fs::write(
            source.join("SKILL.md"),
            "---\nname: review\ndescription: theirs\n---\nTHEIRS\n",
        )
        .expect("theirs");
        let mut state = crate::State::new_with_data_dir(data);
        state.set_workspace(&cwd);
        state.skills_install_open();
        state.skills_install_set_source(&source.display().to_string());
        assert!(state.skills_import_preview_submit(), "{:?}", state.status);
        assert_eq!(state.skills_import_replaces(), ["review"]);
        assert!(state.skills_import_trust(), "{:?}", state.status);
        let kept = std::fs::read_dir(cwd.join(".lumen/skill-backups"))
            .expect("backups")
            .flatten()
            .next()
            .expect("one backup")
            .path();
        assert_eq!(
            std::fs::read_to_string(kept.join("notes/checklist.md")).expect("kept"),
            "my checklist\n"
        );
    }
}
