//! Skill folders as bundles, publishing, and trusted import with freshness metadata.
//!
//! Publishing reads a skill folder (regular files only, no symlinks), redacts text content, packs
//! a `.lumenshare` bundle and sends it to a configured destination. A git repository is also
//! supported through a small command backend (argv only, never a shell).
//!
//! Import accepts a bundle file, a URL, or a git repository. Every import produces a preview
//! listing files, scripts, executable bits and secret findings; extraction happens only after an
//! explicit [`TrustDecision::Trusted`] and is staged and renamed into place. Provenance is kept in
//! `<data dir>/skills-provenance.json`.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::bundle::{
    self, BundleFile, BundleKind, BundleMeta, PackedBundle, UnpackedBundle, safe_segment,
    validate_path,
};
use crate::error::ShareError;
use crate::redact::redact_bytes;
use crate::store::{ProvenanceStore, SkillProvenance};

mod fetch;
mod import;
mod prepare;
mod source;
pub use fetch::{Fetched, Fetcher, GitBackend, HttpFetcher, SystemGit};
pub use import::{
    ImportPreview, TrustDecision, backup_root, import_bundle, import_from, install_preview,
    replaced_by,
};
use prepare::*;
pub use prepare::{prepare_skills_bundle, read_skill_folder, review_flags};
pub use source::{
    Freshness, ImportSource, ImportedSkill, PreviewFile, PublishPreview, SkillFolder,
};

/// Maximum skill folder files accepted while reading.
pub const MAX_SKILL_FILES: usize = 256;
const MAX_DEPTH: usize = 8;

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(label: &str) -> lumen_common::testutil::TestDir {
        lumen_common::testutil::TestDir::with_prefix("lumen-share", label)
    }

    #[cfg(windows)]
    #[test]
    fn a_rename_waits_for_an_open_file_inside() {
        let dir = temp_dir("rename");
        let from = dir.join("from");
        fs::create_dir_all(&from).expect("dir");
        fs::write(from.join("held"), "x").expect("file");
        let held = fs::File::open(from.join("held")).expect("open");
        let release = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            drop(held);
        });
        rename_settled(&from, &dir.join("to")).expect("rename after release");
        release.join().expect("release");
        assert!(dir.join("to/held").is_file());
    }

    fn write_skill(root: &Path, name: &str, description: &str, extra: &[(&str, &str)]) -> PathBuf {
        let dir = root.join(name);
        fs::create_dir_all(dir.join("scripts")).expect("dirs");
        fs::write(
            dir.join("SKILL.md"),
            format!("---\nname: {name}\ndescription: {description}\n---\n# {name}\n"),
        )
        .expect("skill");
        for (path, content) in extra {
            let target = dir.join(path);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).expect("parent");
            }
            fs::write(target, content).expect("extra");
        }
        dir
    }

    #[cfg(unix)]
    #[test]
    fn symlink_in_skill_folder_is_rejected() {
        use std::os::unix::fs::symlink;
        let dir = temp_dir("symlink");
        let path = write_skill(&dir, "alpha", "Alpha", &[]);
        symlink(path.join("SKILL.md"), path.join("link.md")).expect("symlink");
        assert!(read_skill_folder(&path).is_err());
    }

    #[test]
    fn prepared_bundle_redacts_and_previews() {
        let dir = temp_dir("prepare");
        let path = write_skill(
            &dir,
            "alpha",
            "Alpha tools",
            &[
                (
                    "scripts/run.sh",
                    "#!/bin/sh\nexport KEY=ghp_abcdefghijklmnopqrstuvwxyz0123456789\n",
                ),
                ("notes.txt", "home /Users/alice/work\n"),
            ],
        );
        let folder = read_skill_folder(&path).expect("read");
        let (packed, preview) =
            prepare_skills_bundle("Alpha Tools", "tools", vec![folder], 1_700_000_000)
                .expect("prepare");
        assert_eq!(preview.skill_count, 1);
        assert_eq!(preview.file_count, 3);
        assert!(
            preview
                .script_paths
                .iter()
                .any(|p| p.ends_with("scripts/run.sh"))
        );
        assert_eq!(packed.manifest.kind, BundleKind::Skills);
        let unpacked = bundle::unpack(&packed.bytes).expect("unpack");
        let script = unpacked
            .files
            .iter()
            .find(|f| f.path.ends_with("scripts/run.sh"))
            .expect("script");
        assert!(!String::from_utf8_lossy(&script.data).contains("ghp_"));
    }

    #[test]
    fn bundle_import_preview_trust_gate_and_provenance() {
        let dir = temp_dir("import");
        let skill_dir = write_skill(
            &dir,
            "alpha",
            "Alpha tools",
            &[("scripts/run.sh", "echo hi\n")],
        );
        let folder = read_skill_folder(&skill_dir).expect("read");
        let (packed, _) =
            prepare_skills_bundle("Alpha Tools", "tools", vec![folder], 100).expect("prepare");
        let preview = import_bundle(
            &packed.bytes,
            "bundle",
            "file:///b.lumenshare",
            Freshness::default(),
        )
        .expect("preview");
        assert_eq!(preview.skills.len(), 1);
        assert_eq!(preview.skills[0].name, "alpha");
        assert!(preview.needs_attention());
        assert_eq!(preview.scripts.len(), 1);

        let dest = dir.join("installed");
        let provenance = ProvenanceStore::new(&*dir);
        assert!(
            install_preview(
                &preview,
                &packed.bytes,
                TrustDecision::Untrusted,
                &dest,
                &provenance,
                200
            )
            .is_err()
        );
        assert!(!dest.join("alpha").exists());
        // Base64 gist text also imports.
        let b64 = crate::util::base64_encode(&packed.bytes);
        let decoded_preview = import_bundle(
            b64.as_bytes(),
            "url",
            "https://gist.test/x",
            Freshness::default(),
        )
        .expect("b64");
        assert_eq!(decoded_preview.digest, preview.digest);
        let records = install_preview(
            &preview,
            &packed.bytes,
            TrustDecision::Trusted,
            &dest,
            &provenance,
            200,
        )
        .expect("install");
        assert_eq!(records.len(), 1);
        assert!(dest.join("alpha/SKILL.md").is_file());
        assert!(dest.join("alpha/scripts/run.sh").is_file());
    }

    #[test]
    fn install_replaces_existing_skill_atomically() {
        let dir = temp_dir("replace");
        let skill_dir = write_skill(&dir, "alpha", "Alpha one", &[]);
        let folder = read_skill_folder(&skill_dir).expect("read");
        let (packed, _) =
            prepare_skills_bundle("Alpha", "", vec![folder.clone()], 100).expect("prepare");
        let preview = import_bundle(&packed.bytes, "bundle", "bundle", Freshness::default())
            .expect("preview");
        let dest = dir.join("installed");
        let provenance = ProvenanceStore::new(&*dir);
        install_preview(
            &preview,
            &packed.bytes,
            TrustDecision::Trusted,
            &dest,
            &provenance,
            10,
        )
        .expect("install one");
        fs::write(dest.join("alpha/marker.txt"), "old").expect("marker");
        let (packed2, _) =
            prepare_skills_bundle("Alpha", "", vec![folder], 200).expect("prepare two");
        let preview2 = import_bundle(&packed2.bytes, "bundle", "bundle", Freshness::default())
            .expect("preview two");
        install_preview(
            &preview2,
            &packed2.bytes,
            TrustDecision::Trusted,
            &dest,
            &provenance,
            20,
        )
        .expect("install two");
        assert!(!dest.join("alpha/marker.txt").exists());
    }

    struct FakeFetcher {
        bytes: Vec<u8>,
        etag: String,
    }

    impl Fetcher for FakeFetcher {
        fn fetch(&self, _source: &ImportSource) -> Result<Fetched, ShareError> {
            Ok(Fetched {
                bytes: self.bytes.clone(),
                freshness: Freshness {
                    fetched_at: 50,
                    etag: self.etag.clone(),
                    last_modified: "Wed, 21 Oct 2015 07:28:00 GMT".into(),
                    commit: String::new(),
                    bundle_created_at: 0,
                },
            })
        }
    }

    #[test]
    fn url_import_carries_freshness_metadata() {
        let dir = temp_dir("url");
        let skill_dir = write_skill(&dir, "alpha", "Alpha", &[]);
        let folder = read_skill_folder(&skill_dir).expect("read");
        let (packed, _) = prepare_skills_bundle("Alpha", "", vec![folder], 100).expect("prepare");
        let fetcher = FakeFetcher {
            bytes: packed.bytes.clone(),
            etag: "\"abc\"".into(),
        };
        let staging = dir.join("staging");
        fs::create_dir_all(&staging).expect("staging");
        let preview = import_from(
            &fetcher,
            &SystemGit,
            &ImportSource::Url("https://skills.test/alpha.lumenshare".into()),
            &staging,
            999,
        )
        .expect("import");
        assert_eq!(preview.freshness.etag, "\"abc\"");
        assert_eq!(preview.freshness.fetched_at, 999);
        assert!(preview.freshness_label().contains("ETag"));
        let provenance = ProvenanceStore::new(&*dir);
        let records = install_preview(
            &preview,
            &packed.bytes,
            TrustDecision::Trusted,
            &dir.join("installed"),
            &provenance,
            1000,
        )
        .expect("install");
        assert_eq!(records[0].source_kind, "url");
        assert_eq!(records[0].etag, "\"abc\"");
    }
}
