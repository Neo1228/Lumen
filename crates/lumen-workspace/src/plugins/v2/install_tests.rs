//! Install, update, uninstall and provenance with a fake git and real folders and archives.

use super::install::{
    GitRunner, Source, UpdateStatus, check_update, clone_args, install, update, validate_git_url,
};
use super::lock;
use super::semver::Version;
use super::zip;
#[cfg(unix)]
use crate::plugins::discover;
use lumen_common::testutil::TestDir;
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

/// A source whose branch moved past the pinned commit, and which renames its plugin on request.
struct MovedGit {
    id: RefCell<String>,
}

impl GitRunner for MovedGit {
    fn clone_shallow(&self, _: &str, _: Option<&str>, dest: &Path) -> Result<String, String> {
        write_plugin(dest, &self.id.borrow(), "1.0.0", "declarative");
        Ok("tip222".into())
    }

    fn clone_commit(
        &self,
        url: &str,
        reference: Option<&str>,
        commit: &str,
        dest: &Path,
    ) -> Result<String, String> {
        self.clone_shallow(url, reference, dest)?;
        Ok(commit.to_owned())
    }

    fn remote_commit(&self, _: &str, _: Option<&str>) -> Result<String, String> {
        Ok("tip222".into())
    }
}

#[test]
fn a_pinned_commit_installs_after_the_branch_moved_and_update_keeps_other_plugins() {
    let root = TestDir::new("inst-moved");
    let data = root.join("data");
    let git = MovedGit {
        id: RefCell::new("alpha".into()),
    };
    let pinned = Source::Git {
        url: "https://git.acme.dev/acme/alpha".into(),
        reference: None,
        commit: Some("abc111".into()),
    };
    assert!(install(&data, &pinned, &git, &lumen()).is_ok());
    let other = root.join("beta-src");
    write_plugin(&other, "beta", "1.0.0", "declarative");
    assert!(install(&data, &Source::Path(other), &git, &lumen()).is_ok());
    let before = lock::load(&data).get("beta").cloned();
    *git.id.borrow_mut() = "beta".into();
    assert!(update(&data, "alpha", &git, &lumen()).is_err());
    assert_eq!(lock::load(&data).get("beta").cloned(), before);
}

#[test]
fn an_annotated_tag_is_compared_by_its_commit() {
    let listing = "aaa\trefs/tags/v1\nccc\trefs/tags/v1^{}\n";
    assert_eq!(
        super::install::peeled_commit(listing).as_deref(),
        Some("ccc")
    );
    assert_eq!(
        super::install::peeled_commit("bbb\trefs/heads/main\n").as_deref(),
        Some("bbb")
    );
}
