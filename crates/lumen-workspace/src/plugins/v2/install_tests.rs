//! Install, update, uninstall and provenance with a fake git and real folders and archives.

use super::consent;
use super::install::{
    GitRunner, Source, UpdateStatus, check_update, clone_args, install, uninstall, update,
    validate_git_url,
};
use super::lock;
use super::semver::Version;
use super::zip;
use crate::plugins::discover;
use crate::test_dir::TestDir;
use serde_json::json;
use std::cell::RefCell;
use std::fs;
use std::path::Path;

fn lumen() -> Version {
    Version::new(0, 1, 0)
}

fn manifest(id: &str, version: &str, profile: &str) -> String {
    json!({"manifestVersion": 2, "id": id, "name": "Pack", "version": version, "execution": profile, "engines": {"lumen": ">=0.1.0"}}).to_string()
}

fn write_plugin(dir: &Path, id: &str, version: &str, profile: &str) {
    assert!(fs::create_dir_all(dir).is_ok());
    assert!(
        fs::write(
            dir.join("lumen-plugin.json"),
            manifest(id, version, profile)
        )
        .is_ok()
    );
    assert!(fs::write(dir.join("README.md"), "hello").is_ok());
}

/// A git that "clones" by writing a prepared plugin, and answers `ls-remote` from a variable.
struct FakeGit {
    commit: RefCell<String>,
    version: RefCell<String>,
    calls: RefCell<Vec<String>>,
}

impl FakeGit {
    fn new(commit: &str, version: &str) -> Self {
        Self {
            commit: RefCell::new(commit.into()),
            version: RefCell::new(version.into()),
            calls: RefCell::default(),
        }
    }
}

impl GitRunner for FakeGit {
    fn clone_shallow(
        &self,
        url: &str,
        reference: Option<&str>,
        dest: &Path,
    ) -> Result<String, String> {
        self.calls
            .borrow_mut()
            .push(format!("clone {url} {reference:?}"));
        // Forge-style layout: everything inside one top-level folder, plus a .git directory.
        let inner = dest.join("repo-main");
        write_plugin(&inner, "git-pack", &self.version.borrow(), "declarative");
        assert!(fs::create_dir_all(dest.join(".git")).is_ok());
        assert!(fs::write(dest.join(".git").join("HEAD"), "ref").is_ok());
        Ok(self.commit.borrow().clone())
    }

    fn remote_commit(&self, url: &str, _reference: Option<&str>) -> Result<String, String> {
        self.calls.borrow_mut().push(format!("ls-remote {url}"));
        Ok(self.commit.borrow().clone())
    }
}

#[test]
fn installs_from_a_folder_and_records_provenance() {
    let root = TestDir::new("inst-path");
    let (data, src) = (root.join("data"), root.join("src"));
    write_plugin(&src, "folder-pack", "1.0.0", "declarative");
    assert!(fs::create_dir_all(src.join(".git")).is_ok());
    assert!(fs::write(src.join(".git").join("config"), "x").is_ok());
    let git = FakeGit::new("c", "1");
    let done = install(&data, &Source::Path(src.clone()), &git, &lumen());
    let Ok(done) = done else { panic!("{done:?}") };
    assert_eq!(
        (done.id.as_str(), done.version.as_str(), done.needs_consent),
        ("folder-pack", "1.0.0", true)
    );
    assert!(done.dir.join("README.md").is_file());
    assert!(!done.dir.join(".git").exists(), ".git is never copied");
    let record = lock::load(&data).get("folder-pack").cloned();
    assert_eq!(record.as_ref().map(|r| r.kind.name()), Some("local"));
    assert_eq!(
        record.map(|r| r.content_hash),
        Some(done.content_hash.clone())
    );
    // Discovery computes the same content hash the install recorded: that is what consent binds to.
    let found = discover(&root.join("repo"), &data);
    assert_eq!(found[0].manifest_hash, done.content_hash);
    assert!(!found[0].trusted, "installing never grants consent");
    assert!(
        fs::read_dir(data.join("plugins"))
            .map(|d| d
                .filter_map(Result::ok)
                .all(|e| !e.file_name().to_string_lossy().starts_with(".staging")))
            .unwrap_or(false)
    );
}

#[test]
fn installs_from_a_zip_with_a_wrapping_folder() {
    let root = TestDir::new("inst-zip");
    let (data, src) = (root.join("data"), root.join("src"));
    write_plugin(&src.join("wrapper"), "zip-pack", "2.0.0", "data");
    let files = zip::list_files(&src).unwrap_or_default();
    assert!(files.iter().all(|f| f.starts_with("wrapper/")));
    let archive = root.join("zip-pack.lumenplugin");
    assert!(zip::create(&src, &files, &archive).is_ok());
    let source = Source::parse(&archive.display().to_string());
    assert_eq!(source, Ok(Source::Archive(archive)));
    let done = install(
        &data,
        &source.unwrap_or(Source::Path(root.join("none"))),
        &FakeGit::new("c", "1"),
        &lumen(),
    );
    let Ok(done) = done else { panic!("{done:?}") };
    assert_eq!(done.id, "zip-pack");
    assert!(!done.needs_consent, "data plugins run nothing");
    assert_eq!(
        lock::load(&data).get("zip-pack").map(|r| r.kind.name()),
        Some("archive")
    );
}

#[test]
fn git_install_pins_the_commit_and_update_check_compares_remote() {
    let root = TestDir::new("inst-git");
    let data = root.join("data");
    let git = FakeGit::new("abc123def", "1.0.0");
    let source = Source::parse("https://git.acme.dev/acme/pack#v1");
    assert_eq!(
        source,
        Ok(Source::Git {
            url: "https://git.acme.dev/acme/pack".into(),
            reference: Some("v1".into()),
            commit: None
        })
    );
    let Ok(source) = source else { return };
    let done = install(&data, &source, &git, &lumen());
    let Ok(done) = done else { panic!("{done:?}") };
    assert_eq!(done.id, "git-pack");
    let record = lock::load(&data).get("git-pack").cloned();
    assert_eq!(
        record.as_ref().and_then(|r| r.commit.clone()).as_deref(),
        Some("abc123def")
    );
    assert_eq!(record.and_then(|r| r.reference).as_deref(), Some("v1"));
    assert!(!done.dir.join(".git").exists());
    assert_eq!(
        check_update(&data, "git-pack", &git),
        Ok(UpdateStatus::UpToDate)
    );
    *git.commit.borrow_mut() = "fff000".into();
    *git.version.borrow_mut() = "1.1.0".into();
    assert_eq!(
        check_update(&data, "git-pack", &git),
        Ok(UpdateStatus::Available {
            installed: "abc123def".into(),
            latest: "fff000".into()
        })
    );
    // A pinned commit that does not match is refused and nothing is installed.
    let pinned = Source::Git {
        url: "https://git.acme.dev/acme/other".into(),
        reference: None,
        commit: Some("deadbeef".into()),
    };
    assert!(
        install(&root.join("data2"), &pinned, &git, &lumen())
            .err()
            .is_some_and(|e| e.contains("pinned commit"))
    );
    assert!(!root.join("data2").join("plugins").join("git-pack").exists());
}

#[test]
fn update_reinstalls_and_invalidates_consent() {
    let root = TestDir::new("inst-update");
    let data = root.join("data");
    let git = FakeGit::new("c1", "1.0.0");
    let source = Source::Git {
        url: "https://git.acme.dev/acme/pack".into(),
        reference: None,
        commit: None,
    };
    assert!(install(&data, &source, &git, &lumen()).is_ok());
    let found = discover(&root.join("repo"), &data);
    let Some(v2) = found[0].v2.clone() else {
        panic!("v2")
    };
    assert!(consent::grant(&data, &v2.manifest, &found[0].manifest_hash, None).is_ok());
    assert!(discover(&root.join("repo"), &data)[0].trusted);
    *git.commit.borrow_mut() = "c2".into();
    *git.version.borrow_mut() = "1.1.0".into();
    let updated = update(&data, "git-pack", &git, &lumen());
    let Ok(updated) = updated else {
        panic!("{updated:?}")
    };
    assert_eq!(updated.replaced.as_deref(), Some("1.0.0"));
    assert_eq!(updated.version, "1.1.0");
    let found = discover(&root.join("repo"), &data);
    assert!(
        !found[0].trusted && found[0].changed,
        "an update must be consented to again"
    );
    assert_eq!(
        lock::load(&data)
            .get("git-pack")
            .and_then(|r| r.commit.clone())
            .as_deref(),
        Some("c2")
    );
}

#[test]
fn a_failed_update_keeps_the_old_version() {
    let root = TestDir::new("inst-rollback");
    let data = root.join("data");
    let src = root.join("src");
    write_plugin(&src, "keep-me", "1.0.0", "declarative");
    assert!(
        install(
            &data,
            &Source::Path(src.clone()),
            &FakeGit::new("c", "1"),
            &lumen()
        )
        .is_ok()
    );
    // The source becomes invalid (a link inside): the update is refused and v1 stays.
    write_plugin(&src, "keep-me", "2.0.0", "declarative");
    #[cfg(unix)]
    {
        assert!(std::os::unix::fs::symlink("/etc/passwd", src.join("evil")).is_ok());
        let result = update(&data, "keep-me", &FakeGit::new("c", "1"), &lumen());
        assert!(result.err().is_some_and(|e| e.contains("symbolic link")));
        let found = discover(&root.join("repo"), &data);
        assert_eq!(found[0].manifest.version, "1.0.0");
    }
}

#[test]
fn bad_plugins_are_refused_before_anything_lands() {
    let root = TestDir::new("inst-bad");
    let data = root.join("data");
    let git = FakeGit::new("c", "1");
    let src = root.join("v1");
    assert!(fs::create_dir_all(&src).is_ok());
    assert!(
        fs::write(
            src.join("lumen-plugin.json"),
            r#"{"name": "Old", "version": "1"}"#
        )
        .is_ok()
    );
    assert!(
        install(&data, &Source::Path(src), &git, &lumen())
            .err()
            .is_some_and(|e| e.contains("format-1"))
    );
    let src = root.join("future");
    assert!(fs::create_dir_all(&src).is_ok());
    assert!(
        fs::write(
            src.join("lumen-plugin.json"),
            manifest("future-pack", "1.0.0", "data").replace(">=0.1.0", ">=9.0.0")
        )
        .is_ok()
    );
    assert!(
        install(&data, &Source::Path(src), &git, &lumen())
            .err()
            .is_some_and(|e| e.contains("needs Lumen"))
    );
    let src = root.join("invalid");
    assert!(fs::create_dir_all(&src).is_ok());
    assert!(
        fs::write(
            src.join("lumen-plugin.json"),
            manifest("INVALID", "1.0.0", "data")
        )
        .is_ok()
    );
    assert!(install(&data, &Source::Path(src), &git, &lumen()).is_err());
    assert!(install(&data, &Source::Path(root.join("missing")), &git, &lumen()).is_err());
    let inside = data.join("plugins").join("x");
    write_plugin(&inside, "x", "1.0.0", "data");
    assert!(
        install(&data, &Source::Path(inside), &git, &lumen())
            .err()
            .is_some_and(|e| e.contains("already inside"))
    );
    let leftovers: Vec<_> = fs::read_dir(data.join("plugins"))
        .map(|d| {
            d.filter_map(Result::ok)
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        leftovers,
        ["x"],
        "failed installs leave no staging folders or half installs"
    );
}

#[test]
fn uninstall_removes_folder_data_consent_and_lock() {
    let root = TestDir::new("inst-remove");
    let data = root.join("data");
    let src = root.join("src");
    write_plugin(&src, "gone-pack", "1.0.0", "declarative");
    assert!(install(&data, &Source::Path(src), &FakeGit::new("c", "1"), &lumen()).is_ok());
    let found = discover(&root.join("repo"), &data);
    let Some(v2) = found[0].v2.clone() else {
        panic!("v2")
    };
    assert!(consent::grant(&data, &v2.manifest, &found[0].manifest_hash, None).is_ok());
    let store = super::store::PluginStore::new(&data, "gone-pack");
    assert!(store.storage_set("k", json!(1)).is_ok());
    assert!(uninstall(&data, "gone-pack", false).is_ok());
    assert!(!data.join("plugins").join("gone-pack").exists());
    assert!(!store.dir().exists());
    assert!(consent::load(&data).is_empty() && lock::load(&data).is_empty());
    assert!(uninstall(&data, "gone-pack", false).is_err());
    for bad in ["", "../x", "a/b", ".hidden"] {
        assert!(uninstall(&data, bad, false).is_err(), "{bad:?}");
    }
}

#[test]
fn git_urls_are_validated_and_clone_flags_are_pinned() {
    for ok in [
        "https://git.acme.dev/a/b",
        "https://git.acme.dev/a/b.git",
        "ssh://git@git.acme.dev/a/b",
        "git@git.acme.dev:a/b.git",
    ] {
        assert!(validate_git_url(ok).is_ok(), "{ok}");
    }
    for bad in [
        "http://git.acme.dev/a",
        "ext::sh -c id",
        "file:///etc",
        "https://user:pw@git.acme.dev/a",
        "--upload-pack=id",
        "https://",
        "ftp://a/b",
        "https://a b/c",
        "fd::3",
    ] {
        assert!(validate_git_url(bad).is_err(), "{bad}");
    }
    assert!(Source::parse("https://git.acme.dev/a/b#--evil").is_err());
    let args = clone_args(
        "https://git.acme.dev/a/b",
        Some("v1"),
        Path::new("/tmp/dest"),
    );
    let joined = args.join(" ");
    assert!(
        joined.contains("protocol.allow=never") && joined.contains("protocol.https.allow=always")
    );
    assert!(
        joined.contains("--depth 1")
            && joined.contains("--no-recurse-submodules")
            && joined.contains("core.symlinks=false")
    );
    let dashes = args.iter().position(|a| a == "--");
    let url = args.iter().position(|a| a == "https://git.acme.dev/a/b");
    assert!(
        dashes.zip(url).is_some_and(|(d, u)| d < u),
        "the URL comes after `--`: {args:?}"
    );
}
